use super::*;
use redgit::engine::overview::{self, Overview};
use std::{collections::HashSet, sync::mpsc, thread};

mod discovery;
mod quick;
pub(super) fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (cfg!(windows) && key(a) == key(b))
}
mod summary;
mod view;
use discovery::{Scan, key};
pub(super) use view::toolbar;

#[derive(Clone, Copy, Default, PartialEq)]
enum Filter {
    #[default]
    All,
    Recent,
    Pinned,
    Open,
    Disk,
}
#[derive(Clone, Copy, Default, PartialEq)]
enum Section {
    #[default]
    Overview,
    Branches,
    Tags,
    Readme,
    Statistics,
}

struct Entry {
    path: PathBuf,
    name: String,
    folder: String,
    searchable: String,
    pinned: bool,
    recent: bool,
    open: bool,
    on_disk: bool,
}

impl Entry {
    fn matches(&self, filter: Filter, folder: Option<&Path>, query: &str) -> bool {
        (match filter {
            Filter::All => true,
            Filter::Recent => self.recent,
            Filter::Pinned => self.pinned,
            Filter::Open => self.open,
            Filter::Disk => self.on_disk,
        }) && folder.is_none_or(|p| self.path.starts_with(p))
            && query
                .split_whitespace()
                .all(|part| self.searchable.contains(part))
    }
}

enum Reply {
    Info(Result<Overview, String>),
    Changes(Option<usize>),
}

#[derive(Default)]
pub(super) struct Manager {
    pub(super) active: Option<usize>,
    focus: bool,
    pub(super) search: String,
    filter: Filter,
    folder: Option<PathBuf>,
    section: Section,
    entries: Vec<Entry>,
    pub(super) selected: Option<PathBuf>,
    details: Option<Result<Overview, String>>,
    changes: Option<Option<usize>>,
    preview_due: Option<Instant>,
    preview: Option<mpsc::Receiver<Reply>>,
    scan: Option<mpsc::Receiver<Scan>>,
    cancel: Arc<AtomicBool>,
    found: Scan,
    last_scan: Option<Instant>,
    reveal: bool,
    pub(super) refresh: bool,
    open_count: usize,
}

impl Drop for Manager {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Manager {
    fn populate(&mut self, cfg: &Config, tabs: &[Tab]) {
        let mut seen = HashSet::new();
        let pinned: HashSet<_> = cfg.pinned.iter().map(|p| key(p)).collect();
        let recent: HashSet<_> = cfg.recent.iter().map(|p| key(p)).collect();
        let disk: HashSet<_> = self.found.paths.iter().map(|p| key(p)).collect();
        let open: HashSet<_> = tabs
            .iter()
            .filter(|t| t.ready)
            .map(|t| key(&t.root))
            .collect();
        self.open_count = open.len();
        self.entries.clear();
        for path in cfg
            .pinned
            .iter()
            .chain(cfg.recent.iter())
            .chain(tabs.iter().filter(|t| t.ready).map(|t| &t.root))
            .chain(cfg.workspaces.iter().flat_map(|w| &w.repositories))
            .chain(&self.found.paths)
        {
            let id = key(path);
            if id.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let name = repo_name(path);
            let folder = path
                .parent()
                .unwrap_or(path)
                .to_string_lossy()
                .replace('\\', "/");
            self.entries.push(Entry {
                name,
                folder,
                path: path.clone(),
                pinned: pinned.contains(&id),
                recent: recent.contains(&id),
                open: open.contains(&id),
                on_disk: disk.contains(&id) || open.contains(&id),
                searchable: path.to_string_lossy().replace('\\', "/").to_lowercase(),
            });
        }
    }

    fn start_scan(&mut self, ctx: &Context, roots: Vec<(PathBuf, u8)>) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        let stop = self.cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.scan = Some(rx);
        self.last_scan = Some(Instant::now());
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = tx.send(discovery::find(roots, &stop));
            ctx.request_repaint();
        });
    }

    fn select(&mut self, path: Option<PathBuf>) {
        self.selected = path;
        self.section = Section::Overview;
        self.details = None;
        self.changes = None;
        // Dropping the receiver prevents a slow previous selection replacing the new one.
        self.preview = None;
        self.preview_due = self
            .selected
            .as_ref()
            .map(|_| Instant::now() + Duration::from_millis(125));
        self.reveal = true;
    }

    fn poll(&mut self, ctx: &Context, tabs: &[Tab]) {
        if let Some(due) = self.preview_due {
            if let Some(wait) = due.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(wait);
                return;
            }
            self.preview_due = None;
            let Some(path) = self.selected.clone() else {
                return;
            };
            let current = tabs
                .iter()
                .find(|t| t.ready && key(&t.root) == key(&path))
                .map(|t| t.changes.len());
            let (tx, rx) = mpsc::channel();
            self.preview = Some(rx);
            let ctx = ctx.clone();
            thread::spawn(move || {
                let info = overview::overview(&path);
                let ok = info.is_ok();
                if tx.send(Reply::Info(info)).is_err() {
                    return;
                }
                ctx.request_repaint();
                if ok {
                    let n = current.or_else(|| overview::change_count(&path));
                    let _ = tx.send(Reply::Changes(n));
                    ctx.request_repaint();
                }
            });
        }
        if let Some(rx) = &self.preview {
            while let Ok(reply) = rx.try_recv() {
                ctx.request_repaint();
                match reply {
                    Reply::Info(info) => self.details = Some(info),
                    Reply::Changes(n) => self.changes = Some(n),
                }
            }
        }
    }

    fn visible(&self) -> Vec<usize> {
        let query = self.search.trim().replace('\\', "/").to_lowercase();
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.matches(self.filter, self.folder.as_deref(), &query))
            .map(|(i, _)| i)
            .collect()
    }

    fn toggle_pin(&mut self, path: &Path, cfg: &mut Config) {
        let id = key(path);
        if let Some(i) = cfg.pinned.iter().position(|p| key(p) == id) {
            cfg.pinned.remove(i);
        } else {
            cfg.pinned.insert(0, path.to_owned());
        }
    }

    fn reset_filters(&mut self) {
        self.search.clear();
        self.filter = Filter::All;
        self.folder = None;
        self.reveal = true;
        self.focus = true;
    }
}

impl App {
    pub(super) fn new_manager(&mut self) {
        if let Some(i) = self
            .tabs
            .iter()
            .position(|t| t.root.as_os_str().is_empty() && !t.ready && !t.pending[0] && !t.busy())
        {
            self.activate_tab(i);
        } else {
            self.blank();
        }
        self.manager.active = None;
        self.manager.reset_filters();
    }

    fn sync_catalog(&mut self, ctx: &Context, opening: bool, refresh: bool) {
        let m = &mut self.manager;
        let interactive = self.preview.is_none() && !cfg!(test);
        if let Some(scan) = m.scan.as_ref().and_then(|rx| rx.try_recv().ok()) {
            m.scan = None;
            m.found = scan;
            m.populate(&self.cfg, &self.tabs);
        } else if opening || refresh || m.open_count != self.tabs.iter().filter(|t| t.ready).count()
        {
            m.populate(&self.cfg, &self.tabs);
        }
        if interactive
            && (refresh
                || opening
                    && m.scan.is_none()
                    && m.last_scan
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(60)))
        {
            m.start_scan(
                ctx,
                discovery::roots(&self.cfg.scan_roots, &self.cfg.recent),
            );
        }
    }

    pub(super) fn manager_ui(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx();
        let id = self.tabs[self.active].id;
        let m = &mut self.manager;
        let first = m.active != Some(id);
        let refresh = std::mem::take(&mut m.refresh);
        self.sync_catalog(ctx, first, refresh);
        let m = &mut self.manager;
        if first || refresh {
            m.active = Some(id);
            m.focus = true;
            m.select(m.selected.clone());
        }
        m.draw(
            ui,
            area,
            self.palette,
            &mut self.cfg,
            &self.tabs,
            &mut self.cmds,
        );
        m.poll(ui.ctx(), &self.tabs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn discovery_is_bounded_and_does_not_descend_into_repositories() {
        let dir = std::env::temp_dir().join(format!(
            "redgit-discover-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for path in [
            "One/.git",
            "One/Nested/.git",
            "Group/Two",
            "Group/Deep/Three/.git",
            "node_modules/dependency/.git",
            ".cache/Four/.git",
        ] {
            fs::create_dir_all(dir.join(path)).unwrap();
        }
        fs::write(dir.join("Group/Two/.git"), "gitdir: ../metadata").unwrap();
        let stop = AtomicBool::new(false);
        let found = discovery::find(vec![(dir.clone(), 2), (dir.join("One"), 1)], &stop);
        assert_eq!(found.paths, [dir.join("One"), dir.join("Group/Two")]);
        stop.store(true, Ordering::Relaxed);
        assert!(
            discovery::find(vec![(dir.clone(), 5)], &stop)
                .paths
                .is_empty()
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pinned_recent_and_open_repos_are_deduplicated_and_searchable() {
        let mut cfg = Config {
            recent: vec!["work/Orchid".into(), "archive/Orchid".into()],
            pinned: vec!["archive/Orchid".into()],
            ..Config::default()
        };
        let mut manager = Manager::default();
        manager.found.paths = vec!["work/Orchid".into(), "projects/kit".into()];
        let tabs = [Tab {
            root: "work/Orchid".into(),
            ready: true,
            ..Tab::default()
        }];
        manager.populate(&cfg, &tabs);
        assert_eq!(manager.entries.len(), 3);
        assert_eq!(manager.entries[0].path, Path::new("archive/Orchid"));
        manager.filter = Filter::Disk;
        assert_eq!(manager.visible(), [1, 2]);
        manager.filter = Filter::Open;
        assert_eq!(manager.visible(), [1]);
        manager.filter = Filter::Pinned;
        assert_eq!(manager.visible(), [0]);
        manager.toggle_pin(Path::new("archive/Orchid"), &mut cfg);
        manager.populate(&cfg, &tabs);
        assert!(manager.visible().is_empty());
        manager.filter = Filter::Recent;
        manager.search = "ORCHID work".to_owned();
        assert_eq!(manager.visible(), [0]);
        manager.folder = Some("archive".into());
        assert!(manager.visible().is_empty());
        manager.reset_filters();
        assert_eq!(manager.visible().len(), 3);
    }
}
