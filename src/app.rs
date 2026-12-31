use crate::{
    config::{Config, Profile, Workspace},
    style::*,
    worker::{Data, File, Monitor, Msg, Pool, Preview, Read},
};
use eframe::egui::{self, *};
use redgit::{
    actions::{Action, Cleanup, Dialog, Job},
    engine::{Change, Commit, Detail, Refs},
};
use std::{
    collections::{BTreeSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
mod chrome;
mod compose;
mod conflict_review;
#[cfg(windows)]
mod console;
mod files;
mod graph;
mod history;
mod input;
mod local;
mod manager;
mod progress;
mod resolve;
mod sidebar;
mod stashes;
mod update;
mod upstream;
mod windows;
#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Page {
    #[default]
    History,
    Local,
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Panel {
    #[default]
    Commit,
    Changes,
    Tree,
}
#[derive(Default)]
struct Tab {
    checked: Option<(Instant, String)>,
    remote_result: Option<(Instant, upstream::Outcome)>,
    opened: Option<Instant>,
    first_page: bool,
    history_due: bool,
    network_settle: Option<Instant>,
    check_tips: bool,
    id: usize,
    root: PathBuf,
    dir: PathBuf,
    name: String,
    ready: bool,
    failed: bool,
    seq: [u64; 9],
    pending: [bool; 9],
    hover: Option<(usize, Instant)>,
    refs: Refs,
    commits: Vec<Commit>,
    commit_count: usize,
    changes: Vec<Change>,
    detail: Option<Arc<Detail>>,
    tree: Vec<String>,
    page: Page,
    panel: Panel,
    go_head: bool,
    sha: String,
    collapsed_remotes: BTreeSet<String>,
    reveal_stash: bool,
    history_filter: String,
    branch_filter: String,
    all_refs: bool,
    path_filter: String,
    sidebar_filter: String,
    changes_filter: String,
    detail_filter: String,
    search: bool,
    focus_search: bool,
    expanded: [bool; 6],
    detail_cache: VecDeque<(String, Arc<Detail>)>,
    cache: VecDeque<(File, Preview)>,
    file: Option<File>,
    view: Option<Preview>,
    preview_started: Option<Instant>,
    preview_dirty: bool,
    failed_diff: String,
    local_file: Option<File>,
    message: String,
    description: String,
    staged_count: usize,
    conflict_count: usize,
    amend: bool,
    focus_message: bool,
    profile: Option<Profile>,
    progress: String,
    tree_pick: local::TreePick,
    activity: progress::Activity,
    cancel: Option<Arc<AtomicBool>>,
    monitor: Option<Monitor>,
    changed: Option<Instant>,
    refresh_flags: u8,
    op: String,
    selected: BTreeSet<String>,
    staged: bool,
    hidden: BTreeSet<String>,
    collapsed: BTreeSet<String>,
    detail_list: files::List,
    flat: [Vec<local::Row>; 2],
    hidden_open: bool,
    hidden_staged: bool,
    scroll_to: Option<usize>,
    log: VecDeque<String>,
    errors: String,
    limit: usize,
    debounce: Option<Instant>,
    after_push: bool,
    hidden_count: usize,
}
impl Tab {
    fn read(&mut self, pool: &Pool, task: Read) {
        let i = task.lane();
        self.seq[i] += 1;
        self.pending[i] = true;
        pool.read(self.id, self.seq[i], self.root.clone(), task);
    }
    fn invalidate(&mut self, i: usize) {
        self.seq[i] += 1;
        self.pending[i] = false;
    }
    fn conflict_path(&self) -> Option<String> {
        let current = self.local_file.as_ref().map(|f| f.path.as_str());
        self.changes
            .iter()
            .filter(|c| c.conflict)
            .min_by_key(|c| Some(c.path.as_str()) != current)
            .map(|c| c.path.clone())
    }
    fn busy(&self) -> bool {
        self.cancel.is_some()
    }
    fn refresh(&mut self, pool: &Pool) {
        if !self.ready {
            return;
        }
        self.network_settle = None;
        self.check_tips = false;
        if !self.pending[1] {
            self.read(pool, Read::Status);
        }
        self.read(pool, Read::Refs);
        if self.pending[3] {
            self.history_due = true;
        } else {
            self.history(pool);
        }
    }
    fn history_scope(&self) -> Option<String> {
        if self.all_refs || !self.branch_filter.is_empty() || !self.path_filter.is_empty() {
            return None;
        }
        let target = if self.refs.branch == "HEAD" {
            let b = self.return_branch();
            if b.is_empty() {
                String::new()
            } else {
                format!("refs/heads/{b}")
            }
        } else if !self.refs.upstream_ref.is_empty() {
            self.refs.upstream_ref.clone()
        } else if self.refs.upstream.is_empty() {
            String::new()
        } else {
            format!("refs/remotes/{}", self.refs.upstream)
        };
        Some(target)
    }
    fn history(&mut self, pool: &Pool) {
        self.debounce = None;
        self.first_page = self.limit > 128
            && self.commits.is_empty()
            && self.history_filter.is_empty()
            && self.path_filter.is_empty();
        self.read(
            pool,
            Read::History(
                if self.first_page { 128 } else { self.limit },
                self.history_filter.clone(),
                self.branch_filter.clone(),
                self.path_filter.clone(),
                self.history_scope(),
            ),
        )
    }
    fn clear_file(&mut self) {
        self.preview_started = None;
        self.preview_dirty = false;
        self.invalidate(6);
        self.failed_diff.clear();
        if let (Some(f), Some(v)) = (self.file.take(), self.view.take())
            && f.mode == "history"
            && matches!(v,Preview::Diff(_,n) if n<256*1024)
        {
            self.cache.push_front((f, v));
            self.cache.truncate(16)
        }
    }
    fn show_file(&mut self, pool: &Pool, mut file: File) {
        if matches!(file.mode.as_str(), "blame" | "tree")
            && let Some((base, tip)) = file.sha.split_once("..")
        {
            file.sha = if tip.ends_with("^1") {
                base.into()
            } else {
                tip.into()
            };
        }
        if self.file.as_ref() == Some(&file) && (self.pending[6] || self.view.is_some()) {
            return;
        }
        self.clear_file();
        if self.page == Page::Local {
            self.local_file = Some(file.clone());
        }
        if let Some(i) = self.cache.iter().position(|(f, _)| f == &file) {
            self.view = self.cache.remove(i).map(|(_, v)| v);
        } else {
            self.preview_started = Some(Instant::now());
            self.read(pool, Read::File(file.clone()));
        }
        self.file = Some(file);
    }
    fn select(&mut self, pool: &Pool, sha: String) {
        self.invalidate(4);
        self.invalidate(5);
        self.clear_file();
        self.tree.clear();
        self.sha = sha.clone();
        self.detail = self
            .detail_cache
            .iter()
            .find(|(s, _)| s == &sha)
            .map(|(_, d)| d.clone());
        if sha.is_empty() {
            return;
        }
        if self.detail.is_none() {
            self.read(pool, Read::Detail(sha, self.selected_stash().is_some()));
        }
        self.load_panel(pool);
    }
    fn revision(&self) -> &str {
        &self.sha
    }
    fn load_panel(&mut self, pool: &Pool) {
        if self.page == Page::Local {
            if let Some(file) = self.local_file.clone() {
                if self.file.as_ref() == Some(&file) {
                    if self.pending[6] {
                        self.preview_dirty = true;
                        return;
                    }
                    // Revalidate in place without resetting the scroll position.
                    self.failed_diff.clear();
                    self.preview_started = Some(Instant::now());
                    self.read(pool, Read::File(file));
                } else {
                    self.show_file(pool, file);
                }
            } else {
                self.clear_file()
            }
            return;
        }
        self.clear_file();
        if self.panel == Panel::Tree {
            if !self.revision().is_empty() && !self.pending[5] && self.tree.is_empty() {
                self.read(pool, Read::Tree(self.revision().into()))
            }
        } else if self.panel == Panel::Changes
            && let Some(c) = self.detail.as_ref().and_then(|d| d.changes.first())
        {
            self.show_file(pool, File::new(self.diff_mode(), self.revision(), c));
        }
    }
    // Carry only the navigation state across tabs. Drafts, revisions, filters and
    // files belong to the destination repository. Avoid reloading an identical view.
    fn follow_view(&mut self, pool: &Pool, page: Page, panel: Panel) {
        let panel_changed = self.panel != panel;
        self.panel = panel;
        if !self.ready {
            self.page = page;
        } else if self.page != page {
            self.switch(pool, page);
        } else if page == Page::History && panel_changed {
            self.load_panel(pool);
        }
    }
    fn switch(&mut self, pool: &Pool, page: Page) {
        if self.page == page {
            return;
        }
        self.page = page;
        match page {
            Page::Local => {
                self.invalidate(4);
                self.load_panel(pool)
            }
            Page::History => self.select(pool, self.sha.clone()),
        }
    }
    fn apply(&mut self, data: Data, pool: &Pool, config: &mut Config, ctx: &Context) {
        match data {
            Data::Open(p, dir, old_hidden) => {
                self.root = p;
                self.dir = dir;
                self.name = repo_name(&self.root);
                self.ready = true;
                self.hidden = config.hidden.get(&self.root).cloned().unwrap_or(old_hidden);
                config.remember(&self.root);
                if config.watch {
                    self.monitor = Monitor::new(&self.root, &self.dir, ctx.clone())
                }
                self.refresh(pool)
            }
            Data::Refs(refs) => {
                let previous = self.history_scope();
                let first = self.refs.branch.is_empty();
                let check = std::mem::take(&mut self.check_tips);
                let tips_changed = check && self.refs.snapshot != refs.snapshot;
                let update_stash = self.refs.stashes != refs.stashes;
                let was_stash = self.selected_stash().is_some();
                self.refs = *refs;
                if tips_changed
                    || self.history_scope() != previous
                        && (!first || self.refs.behind > 0 || self.refs.branch == "HEAD")
                {
                    if self.pending[3] {
                        self.history_due = true
                    } else {
                        self.history(pool)
                    }
                }
                if update_stash {
                    self.merge_stashes();
                    if was_stash && self.selected_stash().is_none() {
                        self.sha.clear();
                        if self.page == Page::History {
                            self.select(pool, String::new());
                            self.jump_head(pool);
                        }
                    }
                }
            }
            Data::Status(changes, state) => {
                self.op = state;
                if self.changes == changes && !self.changes.is_empty() {
                    if self.page == Page::Local && self.local_file.is_some() {
                        self.load_panel(pool)
                    }
                    return;
                }
                self.conflict_count = changes.iter().filter(|c| c.conflict).count();
                self.staged_count = changes.iter().filter(|c| c.index != ' ').count();
                self.changes = changes;
                self.rebuild(config.tree);
                let valid = |c: &Change| {
                    if self.staged {
                        c.index != ' '
                    } else {
                        c.worktree != ' '
                    }
                };
                if self.selected.is_empty() && self.local_file.is_none() {
                    return;
                }
                let shown: BTreeSet<_> = self
                    .changes
                    .iter()
                    .filter(|c| valid(c))
                    .map(|c| c.path.as_str())
                    .collect();
                self.selected.retain(|s| shown.contains(s.as_str()));
                if let Some(f) = &self.local_file
                    && !shown.contains(f.path.as_str())
                {
                    self.local_file = None
                }
                if self.page == Page::Local {
                    self.load_panel(pool)
                }
            }
            Data::History(commits) => {
                let expand = self.first_page && commits.len() == 128;
                self.commit_count = commits.len();
                self.commits = commits;
                self.merge_stashes();
                let refresh = std::mem::take(&mut self.history_due);
                if self.go_head && self.page == Page::History && !expand && !refresh {
                    self.go_head = false;
                    self.jump_head(pool);
                }
                if self.sha.is_empty()
                    || !self
                        .sha
                        .split("..")
                        .all(|s| self.commits.iter().any(|c| c.sha == s))
                {
                    let selected = self
                        .commits
                        .iter()
                        .position(|c| {
                            c.refs
                                .split(", ")
                                .any(|v| v == "HEAD" || v.starts_with("HEAD -> "))
                        })
                        .unwrap_or(0);
                    self.sha = self
                        .commits
                        .get(selected)
                        .map(|c| c.sha.clone())
                        .unwrap_or_default();
                    if self.page == Page::History {
                        self.select(pool, self.sha.clone());
                        self.scroll_to = Some(selected);
                    }
                }
                if expand || refresh {
                    self.history(pool)
                }
            }
            Data::Detail(s, d) => {
                let d = Arc::new(d);
                if d.changes.len() < 3000 {
                    self.detail_cache.push_front((s, d.clone()));
                    self.detail_cache.truncate(64);
                }
                self.detail = Some(d);
                if self.panel == Panel::Changes {
                    self.load_panel(pool)
                }
            }
            Data::Warm(sha, d, preview) => {
                if !self.detail_cache.iter().any(|(key, _)| key == &sha) && d.changes.len() < 3000 {
                    self.detail_cache.push_front((sha, Arc::new(d)));
                    self.detail_cache.truncate(64)
                }
                if let Some((file, view)) = preview
                    && self.file.as_ref() != Some(&file)
                    && !self.cache.iter().any(|(key, _)| key == &file)
                {
                    self.cache.push_front((file, view));
                    self.cache.truncate(16);
                }
            }
            Data::Tree(files) => self.tree = files,
            Data::File(f, v) => {
                if self.file.as_ref() == Some(&f) {
                    self.preview_started = None;
                    let same = matches!((&self.view,&v),(Some(Preview::Diff(a,_)),Preview::Diff(b,_)) if a.same_content(b));
                    let same = same
                        || matches!((&self.view,&v),(Some(Preview::Media(a)),Preview::Media(b)) if a.unchanged(b));
                    if !same {
                        self.view = Some(v);
                    }
                    if std::mem::take(&mut self.preview_dirty) && self.page == Page::Local {
                        self.load_panel(pool);
                    }
                }
            }
            Data::Profiles(_) => {}
        }
    }
    fn poll(&mut self, pool: &Pool, ctx: &Context) {
        // A wakeup racing the first native frame can be coalesced by winit.
        // Poll only while there is unfinished work; idle windows stay asleep.
        if self.pending.iter().any(|&b| b) || self.busy() {
            ctx.request_repaint_after(Duration::from_millis(65));
        }
        if let Some(m) = &self.monitor {
            let flags = m.dirty.swap(0, Ordering::Relaxed);
            if flags != 0 {
                self.refresh_flags |= flags;
                self.changed.get_or_insert_with(Instant::now);
            }
        }
        // Merge watcher bursts with the completion event. Leave the current
        // view usable while the status pill is expanding. A no-op Pull only
        // rechecks refs and status and never touches the current selection.
        if let Some(end) = self.network_settle
            && !self.busy()
        {
            let wait = end.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                self.network_settle = None;
                self.changed = None;
                self.refresh_flags = 0;
                self.check_tips = true;
                self.read(pool, Read::Refs);
                self.read(pool, Read::Status);
            } else {
                ctx.request_repaint_after(wait)
            }
        }
        if let Some(t) = self.changed
            && self.network_settle.is_none()
            && !self.busy()
        {
            if t.elapsed() >= Duration::from_millis(240) && !self.pending[1] {
                self.changed = None;
                if self.refresh_flags & 2 != 0 {
                    self.refresh(pool)
                } else {
                    self.read(pool, Read::Status)
                }
                self.refresh_flags = 0;
            } else {
                ctx.request_repaint_after(Duration::from_millis(100))
            }
        }
        if let Some(t) = self.debounce {
            if t.elapsed() > Duration::from_millis(170) {
                self.history(pool)
            } else {
                ctx.request_repaint_after(Duration::from_millis(90))
            }
        }
    }
    fn run(&mut self, pool: &Pool, job: Job) {
        if self.busy() {
            self.errors = "Wait for the current Git operation to finish.".into();
            return;
        }
        if job.open.is_some() {
            self.errors.clear();
        }
        self.progress = job.title.clone();
        let target = job.context();
        self.activity.start(
            &job.title,
            if target.is_empty() {
                &self.refs.branch
            } else {
                &target
            },
        );
        let path = if self.ready {
            self.root.clone()
        } else {
            std::env::current_dir().unwrap_or_default()
        };
        let env = if job.open.is_some() {
            vec![]
        } else {
            self.profile.as_ref().map(Profile::env).unwrap_or_default()
        };
        self.cancel = Some(pool.run(self.id, path, job, env));
    }
}
fn repo_name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

enum Cmd {
    Update,
    InteractiveRebase,
    Resolve(String),
    ImportFork,
    New,
    Open,
    Path(PathBuf),
    Close(usize),
    Activate(usize),
    Restore,
    Page(Page),
    Stashes,
    Action(Action, String),
    Run(Job),
    Confirm(String, Job),
    Cleanup(Cleanup),
    Preferences,
    Accounts,
    Quick,
    Help,
    Log,
    ShowHidden,
    Workspace,
    Switch(usize),
    Folder,
    Console,
    Editor,
    FileHistory(String),
    Blame(String, String),
    Commit(bool),
    Refresh,
    Stats,
}
#[derive(Clone, Copy, PartialEq)]
enum Popup {
    Update,
    Rebase,
    Preferences,
    Accounts,
    Quick,
    Help,
    Log,
    Workspace,
    Stats,
}
pub(crate) struct App {
    manager: manager::Manager,
    check: Option<upstream::Check>,
    updater: update::Updater,
    resolver: Option<resolve::Resolver>,
    pool: Pool,
    cfg: Config,
    tabs: Vec<Tab>,
    active: usize,
    serial: usize,
    closed: Vec<PathBuf>,
    popup: Option<Popup>,
    dialog: Option<Dialog>,
    dialog_anchor: Rect,
    toolbar_buttons: [Rect; 5],
    progress_rect: Rect,
    confirm: Option<(String, Job)>,
    cmds: Vec<Cmd>,
    query: String,
    focus_query: bool,
    account: Profile,
    recovered: Vec<Profile>,
    workspace: usize,
    new_workspace: String,
    palette: Palette,
    theme: (bool, bool),
    preview: Option<(PathBuf, String, Instant)>,
    captured: bool,
    notice: String,
    notice_at: Instant,
    focused: bool,
    initial: Instant,
    workspace_queue: VecDeque<PathBuf>,
}
impl App {
    pub fn new(ctx: &Context) -> Self {
        crate::style::fonts(ctx);
        let mut paths = Vec::new();
        let mut preview = None;
        let mut args = std::env::args_os().skip(1);
        while let Some(arg) = args.next() {
            if arg == "--preview" {
                if let Some(p) = args.next() {
                    preview = Some((
                        PathBuf::from(p),
                        args.next()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        Instant::now(),
                    ));
                }
            } else {
                paths.push(PathBuf::from(arg))
            }
        }
        Self::start(ctx, paths, preview)
    }
    fn start(
        ctx: &Context,
        paths: Vec<PathBuf>,
        mut preview: Option<(PathBuf, String, Instant)>,
    ) -> Self {
        let mut cfg = if preview.is_some() || cfg!(test) {
            Config::default()
        } else {
            Config::load()
        };
        // Exercise the real theme initialization in --preview quick-dark, pull-dark, etc.
        if let Some((_, mode, _)) = &mut preview
            && let Some(base) = mode.strip_suffix("-dark")
        {
            cfg.system = false;
            cfg.dark = true;
            *mode = base.to_owned();
        }
        let workspace = cfg.workspaces.iter().position(|w| w.is_active).unwrap_or(0);
        let dark = if cfg.system {
            ctx.system_theme() == Some(Theme::Dark)
        } else {
            cfg.dark
        };
        crate::style::setup(ctx, dark, cfg.motion);
        let mut app = Self {
            check: None,
            updater: update::Updater::default(),
            resolver: None,
            manager: manager::Manager::default(),
            pool: Pool::new(ctx.clone()),
            workspace,
            tabs: vec![],
            active: 0,
            serial: 0,
            closed: vec![],
            popup: None,
            dialog: None,
            dialog_anchor: Rect::NOTHING,
            toolbar_buttons: [Rect::NOTHING; 5],
            progress_rect: Rect::NOTHING,
            confirm: None,
            cmds: vec![],
            query: String::new(),
            focus_query: false,
            account: Profile::default(),
            recovered: vec![],
            new_workspace: String::new(),
            palette: Palette::new(dark),
            theme: (dark, cfg.motion),
            preview,
            captured: false,
            notice: String::new(),
            notice_at: Instant::now(),
            focused: true,
            initial: Instant::now(),
            workspace_queue: VecDeque::new(),
            cfg,
        };
        if app
            .preview
            .as_ref()
            .is_some_and(|(_, mode, _)| mode == "clone")
        {
            app.blank();
            let parent = paths.first().cloned().unwrap_or_default();
            app.dialog = Some(Dialog::clone_in_folder(
                &parent,
                "https://github.com/yangchangvu/RedGit.git",
            ));
        } else if app
            .preview
            .as_ref()
            .is_some_and(|(_, mode, _)| mode == "welcome")
        {
            app.cfg.recent = paths;
            app.blank();
        } else if app
            .preview
            .as_ref()
            .is_some_and(|(_, mode, _)| mode == "quick")
            && !paths.is_empty()
        {
            app.open(paths[0].clone());
            app.cfg.recent = paths;
        } else if paths.is_empty() && app.cfg.restore {
            app.restore_workspace()
        } else {
            for p in paths {
                app.open(p)
            }
        }
        if app.tabs.is_empty() {
            app.blank()
        }
        if let Some((_, mode, _)) = &app.preview {
            let t = &mut app.tabs[app.active];
            if matches!(mode.as_str(), "changes" | "image" | "resolve") {
                t.page = Page::Local
            }
            if mode == "preferences" {
                app.popup = Some(Popup::Preferences);
            }
            if mode == "updates" {
                app.popup = Some(Popup::Update);
                app.updater.check(ctx);
            }
            if mode == "diff" || mode == "dark" {
                t.panel = Panel::Changes
            }
            if mode == "dark" {
                app.cfg.dark = true;
                app.cfg.split = true;
            }
        }
        app
    }
    fn activate_tab(&mut self, index: usize) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        if self.cfg.keep_repo_view
            && let Some(source) = self.tabs.get(self.active)
        {
            let (page, panel) = (source.page, source.panel);
            self.tabs[index].follow_view(&self.pool, page, panel);
        }
        self.active = index;
    }
    fn blank(&mut self) {
        self.serial += 1;
        self.tabs.push(Tab {
            id: self.serial,
            name: "Repositories".into(),
            limit: self.cfg.limit.clamp(100, 100000),
            expanded: [true, false, false, true, false, false],
            ..Default::default()
        });
        self.activate_tab(self.tabs.len() - 1);
    }
    fn open(&mut self, p: PathBuf) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| manager::same_path(&t.root, &p) && !t.failed)
        {
            self.activate_tab(i);
            return;
        }
        if self
            .tabs
            .get(self.active)
            .is_none_or(|t| t.ready || t.pending[0] || t.busy())
        {
            self.blank()
        }
        let t = &mut self.tabs[self.active];
        t.name = repo_name(&p);
        t.root = p;
        t.failed = false;
        t.errors.clear();
        t.read(&self.pool, Read::Open);
    }
    fn save_workspace(&mut self) {
        let w = &mut self.cfg.workspaces[self.workspace];
        w.repositories = self
            .tabs
            .iter()
            .filter(|t| !t.root.as_os_str().is_empty())
            .map(|t| t.root.clone())
            .chain(self.workspace_queue.iter().cloned())
            .collect();
        w.active_idx = w
            .repositories
            .iter()
            .position(|p| *p == self.tabs[self.active].root)
            .unwrap_or(0)
    }
    fn restore_workspace(&mut self) {
        let w = &self.cfg.workspaces[self.workspace];
        let mut paths: Vec<_> = w
            .repositories
            .iter()
            .filter(|p| p.is_absolute())
            .cloned()
            .collect();
        if w.active_idx < paths.len() {
            let first = paths.remove(w.active_idx);
            paths.insert(0, first)
        }
        self.workspace_queue = paths.into();
        if let Some(p) = self.workspace_queue.pop_front() {
            self.open(p)
        }
    }
    fn toast(&mut self, s: impl Into<String>) {
        self.notice = s.into();
        self.notice_at = Instant::now()
    }
    fn receive(&mut self, ctx: &Context) {
        while let Ok(msg) = self.pool.rx.try_recv() {
            match msg {
                Msg::Read(id, i, seq, res) => {
                    let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id && t.seq[i] == seq)
                    else {
                        continue;
                    };
                    tab.pending[i] = false;
                    if let Ok(value) = res.as_ref()
                        && let Data::Refs(refs) = value.as_ref()
                        && let Some(d) = &mut self.dialog
                    {
                        d.supply_pending_refs(id, refs);
                    }
                    match res {
                        Ok(boxed) => match *boxed {
                            Data::Profiles(v) => self.recovered = v,
                            data => tab.apply(data, &self.pool, &mut self.cfg, ctx),
                        },
                        Err(_) if i == 8 => {}
                        Err(e) => {
                            if i == 6 {
                                tab.view = None;
                                tab.preview_started = None;
                                tab.failed_diff = e
                            } else {
                                tab.failed = i == 0;
                                if tab.errors.is_empty() {
                                    tab.errors = e;
                                }
                            }
                        }
                    }
                }
                Msg::Progress(id, s) => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == id) {
                        tab.activity.update(&s);
                        tab.progress = s.lines().last().unwrap_or_default().to_owned()
                    }
                }
                Msg::Done(id, title, path, res) => {
                    let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
                        continue;
                    };
                    let t = &mut self.tabs[i];
                    t.cancel = None;
                    t.progress.clear();
                    t.changed = None;
                    t.refresh_flags = 0;
                    let ok = res.is_ok();
                    if ok
                        && matches!(
                            title.as_str(),
                            "Checkout"
                                | "Get remote branch"
                                | "Match remote"
                                | "Commit"
                                | "Reset branch"
                        )
                    {
                        t.go_head = true;
                        t.all_refs = false;
                        t.branch_filter.clear();
                        t.path_filter.clear();
                        t.history_filter.clear();
                        t.sha.clear();
                        t.invalidate(4);
                        if t.page != Page::Local {
                            t.page = Page::History;
                            t.detail = None;
                            t.clear_file();
                        }
                    }
                    let push = title == "Commit" && ok && t.after_push;
                    t.after_push = false;
                    let output = match res {
                        Ok(s) => s,
                        Err(e) => {
                            t.errors = format!("{title} · {e}");
                            ctx.request_repaint();
                            e
                        }
                    };
                    if !ok {
                        t.activity.update(&output);
                    }
                    t.activity.finish(ok);
                    let summary = t.activity.summary();
                    t.log.push_front(format!(
                        "{title}  ·  {}\n{summary}\n{}",
                        if ok { "Done" } else { "Failed" },
                        output
                    ));
                    t.log.truncate(50);
                    if ok && matches!(title.as_str(), "Link account" | "Unlink account") {
                        t.profile = None;
                    }
                    if ok && title == "Commit" {
                        t.message.clear();
                        t.description.clear();
                        t.amend = false
                    }
                    if ok && matches!(title.as_str(), "Pull" | "Push" | "Fetch") {
                        let delay = if self.cfg.motion { 420 } else { 90 };
                        t.network_settle = Some(Instant::now() + Duration::from_millis(delay));
                        ctx.request_repaint();
                    } else if matches!(
                        title.as_str(),
                        "Stage"
                            | "Mark resolved"
                            | "Unstage"
                            | "Stage hunk"
                            | "Unstage hunk"
                            | "Discard hunk"
                            | "Discard changes"
                            | "Delete untracked file"
                            | "Delete untracked files"
                            | "Discard changes and delete files"
                            | "Use ours"
                            | "Use theirs"
                    ) {
                        if let Some(m) = &t.monitor
                            && m.dirty.fetch_and(2, Ordering::Relaxed) & 2 != 0
                        {
                            t.refresh(&self.pool)
                        } else {
                            t.read(&self.pool, Read::Status)
                        }
                    } else {
                        t.refresh(&self.pool);
                    }
                    let network = t.activity.network();
                    if ok && let Some(p) = path {
                        let old = self.active;
                        self.active = i;
                        self.open(p);
                        if old != i {
                            self.active = old
                        }
                    }
                    if ok && title == "Mark resolved" {
                        self.toast("File marked resolved and staged.");
                    } else if ok && title == "Match remote" {
                        self.toast(
                            "Matched remote. See Tools → Git operations for recovery details.",
                        )
                    } else if ok && (!network || self.active != i) {
                        self.toast(format!("{title} completed"))
                    }
                    if push && self.active == i {
                        self.cmds.push(Cmd::Action(Action::Push, String::new()))
                    }
                }
            }
        }
        for (index, t) in self.tabs.iter_mut().enumerate() {
            if index != self.active
                && let Some(Preview::Media(media)) = &mut t.view
            {
                media.stop();
            }
            t.poll(&self.pool, ctx)
        }
        if !self.workspace_queue.is_empty()
            && self.dialog.is_none()
            && self.popup.is_none()
            && self.confirm.is_none()
        {
            if self
                .tabs
                .iter()
                .all(|t| !t.pending[0] && !t.pending[2] && (!t.pending[3] || !t.commits.is_empty()))
                && let Some(path) = self.workspace_queue.pop_front()
            {
                let old = self.active;
                // A background restore must not consume the manager while a user is searching.
                if !self.tabs.iter().any(|t| manager::same_path(&path, &t.root)) {
                    if !self.tabs[old].ready {
                        self.blank();
                    }
                    self.open(path);
                }
                self.active = old.min(self.tabs.len() - 1);
            }
            ctx.request_repaint_after(Duration::from_millis(180));
        }
    }
}

mod account;
#[cfg(test)]
mod smoke;

impl App {
    fn resize(&self, ctx: &Context, r: Rect) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(point) = ctx.pointer_hover_pos() else {
            return;
        };
        let buttons = chrome::caption_buttons(r);
        if buttons.iter().any(|rect| rect.contains(point)) {
            return;
        }
        use egui::ResizeDirection as D;
        let x = if point.x <= r.left() + 4. {
            -1
        } else if point.x >= r.right() - 4. {
            1
        } else {
            0
        };
        // The top-right resize grip starts just below the Close button.
        let y = if point.y <= r.top() + 4. || (x == 1 && point.y < buttons[2].bottom() + 8.) {
            -1
        } else if point.y >= r.bottom() - 4. {
            1
        } else {
            0
        };
        let (dir, cursor) = match (x, y) {
            (-1, -1) => (D::NorthWest, CursorIcon::ResizeNwSe),
            (1, 1) => (D::SouthEast, CursorIcon::ResizeNwSe),
            (-1, 1) => (D::SouthWest, CursorIcon::ResizeNeSw),
            (1, -1) => (D::NorthEast, CursorIcon::ResizeNeSw),
            (-1, 0) => (D::West, CursorIcon::ResizeHorizontal),
            (1, 0) => (D::East, CursorIcon::ResizeHorizontal),
            (0, -1) => (D::North, CursorIcon::ResizeVertical),
            (0, 1) => (D::South, CursorIcon::ResizeVertical),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir))
        }
    }
    fn content(&mut self, ui: &mut Ui, r: Rect) {
        let p = self.palette;
        self.chrome(ui, r);
        let mut area = box_at(
            r.left() + 6.,
            r.top() + 113.,
            r.width() - 12.,
            r.height() - 119.,
        );
        if !self.tabs[self.active].ready {
            if self.tabs[self.active].pending[0] {
                surface(ui, area, p.bg, "start", |ui| {
                    text(
                        ui,
                        area.center(),
                        Align2::CENTER_CENTER,
                        "Opening repository…",
                        14.,
                        p.muted,
                    );
                });
            } else {
                self.manager_ui(ui, area);
            }
            return;
        }
        self.manager.active = None;
        let tab = &mut self.tabs[self.active];
        if tab.refs.branch == "HEAD" && tab.op.is_empty() {
            let row = box_at(area.left(), area.top(), area.width(), 34.);
            surface(ui, row, p.soft, "detached", |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(10.);
                    ui.colored_label(p.gold, "Detached HEAD");
                    ui.label("Viewing a commit. Switch to a local branch before pulling.");
                    let b = tab.return_branch();
                    let label = if b.is_empty() {
                        "Checkout…".into()
                    } else {
                        format!("Switch to {b}…")
                    };
                    if ui.button(label).clicked() {
                        self.cmds.push(Cmd::Action(Action::Checkout, b.into()));
                    }
                });
            });
            area.min.y += 40.;
        }
        if !tab.op.is_empty() || tab.conflict_count > 0 {
            let bar = box_at(area.left(), area.top(), area.width(), 33.);
            surface(ui, bar, p.select, "operation", |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(8.);
                    if tab.conflict_count > 0 {
                        ui.strong(if tab.conflict_count == 1 {
                            "1 unresolved file".into()
                        } else {
                            format!("{} unresolved files", tab.conflict_count)
                        });
                        if ui
                            .add_enabled(!tab.busy(), Button::new("Resolve…"))
                            .clicked()
                            && let Some(path) = tab.conflict_path()
                        {
                            self.cmds.push(Cmd::Resolve(path));
                        }
                        if tab.op.is_empty() {
                            ui.weak("Resolve before pulling.");
                            return;
                        }
                    }
                    ui.strong(format!("{} in progress", tab.op));
                    for action in [Action::Continue, Action::Skip, Action::Abort] {
                        if action == Action::Continue && tab.conflict_count > 0 {
                            continue;
                        }
                        if action == Action::Skip && tab.op == "merge" {
                            continue;
                        }
                        if ui.button(action.label()).clicked() {
                            self.cmds.push(Cmd::Action(action, tab.op.clone()))
                        }
                    }
                });
            });
            area.min.y += 39.;
        }
        let w = self
            .cfg
            .sidebar
            .clamp(160., (area.width() - 565.).max(160.));
        let left = box_at(area.left(), area.top(), w, area.height());
        let grip = box_at(left.right(), area.top(), 6., area.height());
        let right = box_at(
            grip.right(),
            area.top(),
            area.right() - grip.right(),
            area.height(),
        );
        split(
            ui,
            grip,
            "sidebar",
            true,
            &mut self.cfg.sidebar,
            160.,
            area.width() - 565.,
            1.,
            p,
        );
        ui.push_id(tab.id, |ui| {
            surface(ui, left, p.soft, "sidebar", |ui| {
                tab.sidebar(ui, left, p, &self.cfg, &self.pool, &mut self.cmds)
            });
            if tab.page == Page::Local {
                tab.local(ui, right, &mut self.cfg, p, &self.pool, &mut self.cmds)
            } else {
                tab.histories(ui, right, &mut self.cfg, p, &self.pool, &mut self.cmds)
            }
        });
    }
    fn snapshot(&mut self, ctx: &Context) {
        let Some((path, mode, start)) = &self.preview else {
            return;
        };
        let tab = &self.tabs[self.active];
        let ready = (tab.ready || matches!(mode.as_str(), "updates" | "clone" | "welcome"))
            && !self.updater.pending()
            && !tab.pending.iter().any(|b| *b);
        if !self.captured
            && ready
            && self.dialog.is_none()
            && self.popup.is_none()
            && self.resolver.is_none()
            && matches!(
                mode.as_str(),
                "quick"
                    | "resolve"
                    | "accounts"
                    | "pull"
                    | "match"
                    | "push"
                    | "fetch"
                    | "branch"
                    | "get-branch"
                    | "checkout"
                    | "merge"
            )
            && start.elapsed() < Duration::from_secs(10)
        {
            if mode == "resolve" {
                if let Some(path) = tab.conflict_path() {
                    self.cmds.push(Cmd::Resolve(path));
                }
            } else if mode == "quick" {
                self.cmds.push(Cmd::Quick)
            } else if mode == "accounts" {
                self.cmds.push(Cmd::Accounts)
            } else {
                self.cmds.push(Cmd::Action(
                    match mode.as_str() {
                        "pull" | "match" => Action::Pull,
                        "fetch" => Action::Fetch,
                        "get-branch" => Action::GetBranch,
                        "checkout" => Action::Checkout,
                        "branch" => Action::Branch,
                        "merge" => Action::Merge,
                        _ => Action::Push,
                    },
                    String::new(),
                ));
            }
            let demo_match = mode == "match";
            self.dispatch(ctx);
            if demo_match && let Some(d) = &mut self.dialog {
                d.preview_match();
            }
            self.preview.as_mut().unwrap().2 = Instant::now();
            ctx.request_repaint();
            return;
        }
        if !self.captured
            && (ready && (mode == "startup" || start.elapsed() > Duration::from_millis(780))
                || start.elapsed() > Duration::from_secs(12))
        {
            if mode == "stashes" && tab.selected_stash().is_none() && !tab.refs.stashes.is_empty() {
                self.cmds.push(Cmd::Stashes);
                self.preview.as_mut().unwrap().2 = Instant::now();
                ctx.request_repaint();
                return;
            }
            if matches!(mode.as_str(), "changes" | "image")
                && tab.local_file.is_none()
                && let Some(c) = tab.changes.iter().find(|c| {
                    c.worktree != ' '
                        && (mode != "image" || c.path.to_ascii_lowercase().ends_with(".png"))
                })
            {
                let f = File::new(
                    if c.worktree == '?' {
                        "untracked"
                    } else {
                        "unstaged"
                    },
                    "",
                    c,
                );
                let t = &mut self.tabs[self.active];
                t.selected.insert(f.path.clone());
                t.show_file(&self.pool, f);
                // Capture the loaded diff after its scrollbars have settled.
                self.preview.as_mut().unwrap().2 = Instant::now();
                ctx.request_repaint();
                return;
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                self.captured = true;
            }
        }
        if let Some(image) = ctx.input(|i| {
            i.events.iter().find_map(|e| {
                if let Event::Screenshot { image, .. } = e {
                    Some(image.clone())
                } else {
                    None
                }
            })
        }) {
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            if image::save_buffer(
                path,
                &bytes,
                image.width() as u32,
                image.height() as u32,
                image::ColorType::Rgba8,
            )
            .is_ok()
            {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
        }
        if start.elapsed() > Duration::from_secs(18) {
            ctx.send_viewport_cmd(ViewportCommand::Close)
        }
        if mode != "startup" || self.captured {
            ctx.request_repaint_after(Duration::from_millis(60))
        } else {
            ctx.request_repaint_after(Duration::from_secs(12));
        }
    }
}
impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.palette.gap.to_normalized_gamma_f32()
    }
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if !cfg!(test) {
            self.background(ctx);
        }
        let dark = if self.cfg.system {
            ctx.system_theme() == Some(Theme::Dark)
        } else {
            self.cfg.dark
        };
        if (dark, self.cfg.motion) != self.theme {
            self.theme = (dark, self.cfg.motion);
            self.palette = Palette::new(dark);
            crate::style::setup(ctx, dark, self.cfg.motion);
        }
        if self.updater.installing() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.tabs.iter().any(Tab::busy) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.resolver.is_none()
                && self.dialog.is_none()
                && self.popup.is_none()
                && self.confirm.is_none()
            {
                self.active = self.tabs.iter().position(Tab::busy).unwrap_or(self.active);
            }
            self.toast("Wait for Git to finish or use Stop before closing.");
        }
        let focused = ctx.input(|i| i.focused);
        if focused
            && !self.focused
            && self.initial.elapsed() > Duration::from_secs(2)
            && !self.tabs[self.active].pending[3]
        {
            self.tabs[self.active].refresh(&self.pool)
        }
        self.focused = focused;
        let modal = self.resolver.is_some()
            || self.popup.is_some()
            || self.dialog.is_some()
            || self.confirm.is_some()
            || !self.tabs[self.active].errors.is_empty();
        if !modal {
            self.shortcuts(ctx);
            ctx.input(|i| {
                for file in &i.raw.dropped_files {
                    if let Some(p) = &file.path {
                        self.cmds.push(Cmd::Path(p.clone()))
                    }
                }
            });
        }
        let p = self.palette;
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.gap))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                if modal {
                    ui.disable();
                    ui.set_opacity(1.0);
                }
                self.content(ui, r);
                if !modal {
                    self.resize(ctx, r)
                }
                if !self.notice.is_empty() && self.notice_at.elapsed() < Duration::from_secs(4) {
                    let label = self.notice.chars().take(105).collect::<String>();
                    let galley = ui.painter().layout_no_wrap(
                        label,
                        FontId::proportional(13.),
                        Color32::WHITE,
                    );
                    let rect = Rect::from_min_size(
                        r.right_bottom() - galley.size() - vec2(41., 35.),
                        galley.size() + vec2(24., 16.),
                    );
                    ui.painter().rect_filled(rect, 5, rgb(0x273951));
                    ui.painter()
                        .galley(rect.min + vec2(12., 8.), galley, Color32::WHITE);
                    ctx.request_repaint_after(
                        Duration::from_secs(4).saturating_sub(self.notice_at.elapsed()),
                    );
                }
            });
        if let Some(r) = &mut self.resolver {
            if r.show(ctx) {
                let tab = &mut self.tabs[self.active];
                let job = r.take_resolution(&tab.root);
                self.resolver = None;
                if let Some(job) = job
                    && self.preview.is_none()
                {
                    tab.run(&self.pool, job);
                } else {
                    tab.read(&self.pool, Read::Status)
                }
            }
        } else if self.popup == Some(Popup::Accounts) {
            self.account_window(ctx)
        } else {
            self.windows(ctx)
        }
        if self
            .preview
            .as_ref()
            .is_some_and(|(_, mode, _)| matches!(mode.as_str(), "clone" | "welcome"))
        {
            self.cmds.clear();
        } else {
            self.dispatch(ctx);
        }
        self.snapshot(ctx);
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.preview.is_none() {
            self.save_workspace();
            if let Err(e) = self.cfg.save() {
                eprintln!("Could not save workspace: {e}")
            }
        }
    }
}
