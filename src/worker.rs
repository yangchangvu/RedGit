//! A bounded set of readers. Each tab has at most one queued read of each kind.
//! Superseded selections are dropped both before execution and at delivery.
use crate::config;
use eframe::egui::Context;
use notify::Watcher;
use redgit::{
    actions::Job,
    engine::{self as git, Change, Commit, Detail, Refs},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct File {
    pub mode: String,
    pub sha: String,
    pub path: String,
    pub old: String,
}
impl File {
    pub fn new(mode: &str, sha: &str, c: &Change) -> Self {
        Self {
            mode: mode.into(),
            sha: sha.into(),
            path: c.path.clone(),
            old: c.old.clone(),
        }
    }
}

pub enum Read {
    Open,
    Status,
    Refs,
    History(usize, String, String, String, Option<String>),
    Detail(String, bool),
    Tree(String),
    File(File),
    Recover,
    Warm(String, bool),
}
impl Read {
    pub fn lane(&self) -> usize {
        match self {
            Self::Open => 0,
            Self::Status => 1,
            Self::Refs => 2,
            Self::History(..) => 3,
            Self::Detail(..) => 4,
            Self::Tree(_) => 5,
            Self::File(_) => 6,
            Self::Recover => 7,
            Self::Warm(..) => 8,
        }
    }
}
pub struct TextPreview {
    pub lines: Vec<String>,
    pub columns: usize,
}

impl TextPreview {
    // Measure once on the file worker so scrolling past a long line doesn't
    // collapse the horizontal range of the virtualized source view.
    fn new(raw: &str) -> Self {
        let mut columns = 0;
        let lines = raw
            .lines()
            .map(|line| {
                let shown = &line[..line.floor_char_boundary(Self::LIMIT)];
                let tabs = shown.as_bytes().iter().filter(|&&b| b == b'\t').count();
                let suffix = if shown.len() < line.len() { 2 } else { 0 };
                columns = columns.max(shown.chars().count() + 3 * tabs + suffix);
                line.to_owned()
            })
            .collect();
        Self { lines, columns }
    }

    const LIMIT: usize = 16384;

    pub fn display(line: &str) -> String {
        let mut text = line[..line.floor_char_boundary(Self::LIMIT)].replace('\t', "    ");
        if line.len() > Self::LIMIT {
            text.push_str(" …");
        }
        text
    }
}

pub enum Preview {
    Diff(Box<redgit::diff::DiffView>, usize),
    Text(TextPreview),
    Image(Box<redgit::images::Images>),
}
pub enum Data {
    Open(PathBuf, PathBuf, std::collections::BTreeSet<String>),
    Status(Vec<Change>, String),
    Refs(Box<Refs>),
    History(Vec<Commit>),
    Detail(String, Detail),
    Tree(Vec<String>),
    File(File, Preview),
    Profiles(Vec<config::Profile>),
    Warm(String, Detail, Option<(File, Preview)>),
}
pub enum Msg {
    Read(usize, usize, u64, Result<Box<Data>, String>),
    Progress(usize, String),
    Done(usize, String, Option<PathBuf>, Result<String, String>),
}
struct Task {
    tab: usize,
    seq: u64,
    root: PathBuf,
    read: Read,
}
impl Task {
    fn execute(self) -> Result<Box<Data>, String> {
        let r = &self.root;
        Ok(Box::new(match self.read {
            Read::Open => {
                let root = git::root(r)?;
                let dir = config::git_dir(&root);
                let hidden = config::legacy_hidden(&dir);
                Data::Open(root, dir, hidden)
            }
            Read::Status => {
                let d = config::git_dir(r);
                let state = [
                    ("rebase-merge", "rebase"),
                    ("rebase-apply/applying", "am"),
                    ("rebase-apply", "rebase"),
                    ("MERGE_HEAD", "merge"),
                    ("CHERRY_PICK_HEAD", "cherry-pick"),
                    ("REVERT_HEAD", "revert"),
                ]
                .into_iter()
                .find(|(file, _)| d.join(file).exists())
                .map(|(_, s)| s)
                .unwrap_or("");
                Data::Status(git::status(r)?, state.into())
            }
            Read::Refs => Data::Refs(Box::new(git::refs(r)?)),
            Read::History(n, q, b, p, scope) => Data::History(if let Some(upstream) = scope {
                git::current_history(r, n, &q, &upstream)?
            } else if p.is_empty() {
                git::history(r, n, &q, &b)?
            } else {
                git::file_history(r, &p, n)?
            }),
            Read::Detail(sha, stash) => {
                let d = git::read_detail(r, &sha, stash)?;
                Data::Detail(sha, d)
            }
            Read::Tree(sha) => Data::Tree(git::tree(r, &sha)?),
            Read::File(f) => {
                if matches!(
                    f.path
                        .rsplit('.')
                        .next()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str(),
                    "png" | "jpg" | "jpeg" | "ico"
                ) && f.mode != "blame"
                    && let Ok(pic) = redgit::images::load(r, &f.mode, &f.sha, &f.path, &f.old)
                {
                    return Ok(Box::new(Data::File(f, Preview::Image(Box::new(pic)))));
                }
                let raw = if f.mode == "blame" {
                    git::blame(r, &f.sha, &f.path)?
                } else {
                    git::diff(r, &f.mode, &f.sha, &f.path, &f.old)?
                };
                let view = if matches!(f.mode.as_str(), "tree" | "blame") {
                    Preview::Text(TextPreview::new(&raw))
                } else {
                    let mut view = redgit::diff::DiffView::default();
                    view.set(&f.path, &raw, &f.mode);
                    Preview::Diff(Box::new(view), raw.len())
                };
                Data::File(f, view)
            }
            // Only immutable history can be prefetched. Keep speculation cheap.
            Read::Warm(sha, include_diff) => {
                let d = git::detail(r, &sha)?;
                let mut preview = None;
                if include_diff
                    && let Some(c) = d.changes.first()
                    && !matches!(
                        c.path
                            .rsplit('.')
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .as_str(),
                        "png" | "jpg" | "jpeg" | "ico"
                    )
                    && let Ok(raw) = git::diff(r, "history", &sha, &c.path, &c.old)
                    && raw.len() < 256 * 1024
                {
                    let mut view = redgit::diff::DiffView::default();
                    view.set(&c.path, &raw, "history");
                    preview = Some((
                        File::new("history", &sha, c),
                        Preview::Diff(Box::new(view), raw.len()),
                    ));
                }
                Data::Warm(sha, d, preview)
            }
            Read::Recover => Data::Profiles(
                redgit::identity::recover(r)?
                    .into_iter()
                    .map(|(name, email)| config::Profile {
                        name,
                        email,
                        ..Default::default()
                    })
                    .collect(),
            ),
        }))
    }
}
#[derive(Default)]
struct Queue {
    items: VecDeque<Task>,
    closed: bool,
}
pub struct Pool {
    q: Arc<(Mutex<Queue>, Condvar)>,
    tx: Sender<Msg>,
    pub rx: Receiver<Msg>,
    ctx: Context,
}
impl Pool {
    pub fn new(ctx: Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let this = Self {
            q: Default::default(),
            tx,
            rx,
            ctx,
        };
        for _ in 0..5 {
            let q = this.q.clone();
            let tx = this.tx.clone();
            let ctx = this.ctx.clone();
            thread::spawn(move || {
                loop {
                    let t = {
                        let mut lock = q.0.lock().unwrap();
                        while !lock.closed && lock.items.is_empty() {
                            lock = q.1.wait(lock).unwrap()
                        }
                        if lock.closed {
                            return;
                        }
                        lock.items.pop_front().unwrap()
                    };
                    let key = (t.tab, t.read.lane(), t.seq);
                    let value =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| t.execute()))
                            .unwrap_or_else(|_| {
                                Err("Repository read failed. Press F5 to retry.".to_owned())
                            });
                    if tx.send(Msg::Read(key.0, key.1, key.2, value)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        this
    }
    pub fn read(&self, tab: usize, seq: u64, root: PathBuf, read: Read) {
        let lane = read.lane();
        let mut q = self.q.0.lock().unwrap();
        q.items.retain(|x| x.tab != tab || x.read.lane() != lane);
        let t = Task {
            tab,
            seq,
            root,
            read,
        };
        if (3..8).contains(&lane) {
            q.items.push_front(t)
        } else {
            q.items.push_back(t)
        }
        self.q.1.notify_one();
    }
    pub fn forget(&self, tab: usize) {
        self.q.0.lock().unwrap().items.retain(|x| x.tab != tab)
    }
    pub fn run(
        &self,
        tab: usize,
        root: PathBuf,
        job: Job,
        env: Vec<(String, String)>,
    ) -> Arc<AtomicBool> {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        thread::spawn(move || {
            let res = job.run(
                &root,
                &flag,
                |s| {
                    let _ = tx.send(Msg::Progress(tab, s));
                    ctx.request_repaint()
                },
                &env,
            );
            let _ = tx.send(Msg::Done(tab, job.title, job.open, res));
            ctx.request_repaint();
        });
        cancel
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.q.0.lock().unwrap().closed = true;
        self.q.1.notify_all()
    }
}

pub struct Monitor {
    _watcher: notify::RecommendedWatcher,
    pub dirty: Arc<AtomicU8>,
}

const STATUS: u8 = 1;
const RELOAD: u8 = 3;

fn metadata_flags(rel: &std::path::Path, local: bool) -> u8 {
    use std::path::Path;
    if rel.extension().is_some_and(|s| s == "lock") {
        return 0;
    }
    if local
        && [
            "index",
            "rebase-merge",
            "rebase-apply",
            "MERGE_HEAD",
            "CHERRY_PICK_HEAD",
            "REVERT_HEAD",
        ]
        .iter()
        .any(|file| rel.starts_with(file))
    {
        return STATUS;
    }
    // Windows reports directory timestamp changes as well as the actual ref.
    // Reading a freshly created repository may generate one of these events.
    if ["refs", "refs/heads", "refs/remotes", "refs/tags"]
        .iter()
        .any(|s| rel == Path::new(s))
    {
        return 0;
    }
    if ["refs", "packed-refs", "config", "gitvu.account", "reftable"]
        .iter()
        .any(|file| rel.starts_with(file))
        || (local && (rel.starts_with("HEAD") || rel.starts_with("config.worktree")))
        || (rel.starts_with("worktrees") && rel.file_name().is_some_and(|f| f == "HEAD"))
    {
        return RELOAD;
    }
    0
}

impl Monitor {
    pub fn new(root: &std::path::Path, dir: &std::path::Path, ctx: Context) -> Option<Self> {
        use notify::RecursiveMode::{NonRecursive, Recursive};
        let dirty = Arc::new(AtomicU8::new(0));
        let flags = dirty.clone();
        // A linked worktree keeps HEAD and index locally. Config, branch refs,
        // stash and account links live in the shared repository.
        let common = std::fs::read_to_string(dir.join("commondir"))
            .ok()
            .and_then(|s| {
                dir.join(s.trim_end_matches(['\r', '\n']))
                    .canonicalize()
                    .ok()
            })
            .filter(|p| p != dir && p.join("objects").is_dir());
        let shared = common.clone();
        let meta = dir.to_owned();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let mut kind = 0;
            if let Ok(event) = res {
                if event.kind.is_access() {
                    return;
                }
                if event.need_rescan() {
                    kind = RELOAD;
                }
                for p in event.paths {
                    if let Ok(rel) = p.strip_prefix(&meta) {
                        kind |= metadata_flags(rel, true);
                    } else if let Some(dir) = &shared
                        && let Ok(rel) = p.strip_prefix(dir)
                    {
                        kind |= metadata_flags(rel, false);
                    } else {
                        kind |= STATUS;
                    }
                }
            } else {
                kind = RELOAD;
            }
            if kind != 0 && flags.fetch_or(kind, Ordering::Relaxed) == 0 {
                ctx.request_repaint()
            }
        })
        .ok()?;
        watcher.watch(root, Recursive).ok()?;
        if !dir.starts_with(root) {
            let _ = watcher.watch(dir, Recursive);
        }
        if let Some(dir) = common {
            // Watch direct children and ref storage only. Do not subscribe each
            // linked tab to the common directory's entire object database.
            let _ = watcher.watch(&dir, NonRecursive);
            for sub in ["refs", "reftable"] {
                let path = dir.join(sub);
                if path.is_dir() {
                    let _ = watcher.watch(&path, Recursive);
                }
            }
        }
        Some(Self {
            _watcher: watcher,
            dirty,
        })
    }
}

impl Pool {
    pub fn sender(&self) -> Sender<Msg> {
        self.tx.clone()
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn metadata_notifications_target_only_the_required_views() {
        for path in [
            "objects/ab/tmp",
            "index.lock",
            "config.lock",
            "refs/heads/main.lock",
            "refs/heads",
            "logs/HEAD",
        ] {
            assert_eq!(metadata_flags(Path::new(path), true), 0, "{path}");
        }
        assert_eq!(metadata_flags(Path::new("index"), true), STATUS);
        assert_eq!(metadata_flags(Path::new("index"), false), 0);
        assert_eq!(metadata_flags(Path::new("HEAD"), true), RELOAD);
        for path in [
            "config",
            "packed-refs",
            "gitvu.account",
            "refs/heads/topic",
            "refs/stash",
        ] {
            assert_eq!(metadata_flags(Path::new(path), false), RELOAD, "{path}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn linked_worktree_receives_shared_refs_and_config_without_watching_other_indexes() {
        use std::{
            fs,
            time::{Duration, Instant},
        };
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!("redgit-monitor-{}", std::process::id()));
        fs::create_dir(&path).unwrap();
        let temp = Temp(path);
        let main = temp.0.join("main");
        let common = main.join(".git");
        let linked = temp.0.join("linked");
        let dir = common.join("worktrees/linked");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir_all(common.join("refs/heads")).unwrap();
        fs::create_dir_all(common.join("objects")).unwrap();
        fs::create_dir(&linked).unwrap();
        fs::write(
            linked.join(".git"),
            "gitdir: ../main/.git/worktrees/linked\n",
        )
        .unwrap();
        fs::write(dir.join("commondir"), "../..\n").unwrap();
        let a = Monitor::new(&main, &common, Context::default()).unwrap();
        let b = Monitor::new(&linked, &config::git_dir(&linked), Context::default()).unwrap();
        let wait = |m: &Monitor, expected: u8| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(3)
                && m.dirty.load(Ordering::Relaxed) != expected
            {
                thread::sleep(Duration::from_millis(15));
            }
            assert_eq!(m.dirty.load(Ordering::Relaxed), expected);
        };
        fs::write(dir.join("index"), "changed").unwrap();
        wait(&b, STATUS);
        assert_eq!(a.dirty.load(Ordering::Relaxed), 0);
        for path in ["config", "refs/heads/topic"] {
            a.dirty.swap(0, Ordering::Relaxed);
            b.dirty.swap(0, Ordering::Relaxed);
            fs::write(common.join(path), "new").unwrap();
            wait(&a, RELOAD);
            wait(&b, RELOAD);
        }
    }
}
