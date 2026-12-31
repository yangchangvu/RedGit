//! Interactive Git operations. A dialog only builds a job; the per-tab worker runs it.
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

mod branch_picker;
mod cleanup;
mod clone;
pub use cleanup::Cleanup;
mod commands;
mod dialog;
#[cfg(test)]
mod network_tests;
mod options;
mod rebase;
pub use rebase::{RebaseEditor, rebase_helper};
mod remote;
mod resolution;
pub use resolution::read_resolution_file;
mod runner;
mod stash;
mod sync;
pub use sync::background_fetch;

macro_rules! actions {
    ($($kind:ident => $text:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Action { $($kind),+ }

        impl Action {
            pub fn label(self) -> &'static str {
                match self { $(Self::$kind => $text),+ }
            }
        }
    }
}

actions! {
    Fetch => "Fetch", Pull => "Pull", Push => "Push", Stash => "Stash",
    Branch => "Create branch", GetBranch => "Get remote branch", Tag => "Create tag", Checkout => "Checkout",
    Merge => "Merge", Rebase => "Rebase", CherryPick => "Cherry-pick",
    Revert => "Revert commit", Reset => "Reset branch", Discard => "Discard changes",
    DeleteFile => "Delete untracked file", Ours => "Use ours", Theirs => "Use theirs",
    StashRename => "Rename stash", StashPatch => "Save as Patch",
    StashPop => "Pop stash", StashApply => "Apply stash", StashDrop => "Delete stash",
    StashBranch => "Branch from stash", Clone => "Clone repository", Init => "Initialize repository",
    RenameBranch => "Rename branch", DeleteBranch => "Delete branch", DeleteTag => "Delete tag",
    AddRemote => "Add remote", EditRemote => "Edit remote", RemoveRemote => "Remove remote",
    AddWorktree => "Add worktree", RemoveWorktree => "Remove worktree",
    UpdateSubmodules => "Update submodules", AddSubmodule => "Add submodule",
    Bisect => "Bisect", ApplyPatch => "Apply patch", FormatPatch => "Create patch",
    Archive => "Export archive", Lfs => "Git LFS", GarbageCollect => "Optimize repository",
    Continue => "Continue", Abort => "Abort", Skip => "Skip",
    Identity => "Repository identity",
}

pub struct Dialog {
    pub closed: bool,
    owner: Option<usize>,
    destination: clone::Destination,
    refs: options::Choices,
    discovery: remote::RemoteList,
    pub request_remote_branch: Option<String>,
    entered: Option<f64>,
    action: Action,
    branch: String,
    remotes: Vec<String>,
    remote: String,
    target: String,
    name: String,
    note: String,
    choice: usize,
    flags: [bool; 4],
    stash: Option<stash::Target>,
    cleanup: Option<Cleanup>,
    dirty_changes: usize,
    focus: bool,
    error: String,
}

impl Dialog {
    pub fn preview_match(&mut self) {
        if self.action == Action::Pull {
            self.choice = 3;
            self.flags[1] = false;
        }
    }
    pub fn bind_owner(&mut self, tab_id: usize) {
        self.owner = Some(tab_id);
    }

    pub fn with_dirty_changes(mut self, count: usize) -> Self {
        self.dirty_changes = count;
        if self.action == Action::Checkout && count > 0 {
            self.flags[1] = true;
        }
        self
    }

    pub fn set_upstream(&mut self, remote: &str, branch: &str) {
        if matches!(self.action, Action::Fetch | Action::Pull | Action::Push)
            && self.remotes.iter().any(|r| r == remote)
        {
            self.remote = remote.to_owned();
            if self.action != Action::Fetch && !branch.is_empty() {
                self.target = branch.to_owned();
            }
        }
    }

    pub fn new(action: Action, target: &str, branch: &str, remotes: &[String]) -> Self {
        use Action::*;
        let remote = remotes
            .iter()
            .find(|s| *s == "origin")
            .or_else(|| remotes.first())
            .cloned()
            .unwrap_or_else(|| "origin".to_owned());
        let target = match action {
            Pull | Push if target.is_empty() => branch,
            Branch | Tag | Reset | CherryPick | Revert | Archive | FormatPatch | AddWorktree
            | Bisect
                if target.is_empty() =>
            {
                "HEAD"
            }
            _ => target,
        };
        let name = match action {
            RenameBranch => target,
            Init => "main",
            AddRemote if remotes.is_empty() => "origin",
            _ => "",
        };
        let mut flags = [false; 4];
        flags[0] = matches!(action, Pull | Fetch | Branch | UpdateSubmodules)
            || (action == Checkout
                && (target.starts_with("refs/tags/")
                    || (matches!(target.len(), 40 | 64)
                        && target.bytes().all(|b| b.is_ascii_hexdigit()))));
        Self {
            closed: false,
            owner: None,
            destination: clone::Destination::new(target),
            refs: options::Choices::default(),
            discovery: Default::default(),
            request_remote_branch: None,
            entered: None,
            action,
            branch: branch.to_owned(),
            remotes: remotes.to_vec(),
            remote,
            target: target.to_owned(),
            name: name.to_owned(),
            note: String::new(),
            choice: 0,
            flags,
            stash: None,
            cleanup: match action {
                Discard => Some(Cleanup {
                    tracked: vec![target.into()],
                    ..Default::default()
                }),
                DeleteFile => Some(Cleanup {
                    untracked: vec![target.into()],
                    ..Default::default()
                }),
                _ => None,
            },
            dirty_changes: 0,
            focus: true,
            error: String::new(),
        }
    }
}

#[derive(Default)]
struct Step {
    args: Vec<String>,
    stdin: Vec<u8>,
    plan: Option<rebase::Plan>,
    stash_guard: Option<stash::Target>,
    patch: Option<PathBuf>,
}

impl Step {
    fn cmd(args: &[&str]) -> Self {
        Self {
            args: args.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }

    fn push(&mut self, value: &str) {
        self.args.push(value.to_owned());
    }

    fn option(&mut self, enabled: bool, value: &str) {
        if enabled {
            self.push(value);
        }
    }
}

#[derive(Default)]
pub struct Job {
    pub title: String,
    pub open: Option<PathBuf>,
    steps: Vec<Step>,
    cleanup: Option<Cleanup>,
    resolution: Option<Box<resolution::Resolution>>,
    restore_stash: bool,
    expected_branch: Option<String>,
    match_target: Option<(String, String)>,
    invalid: Option<String>,
}

impl Job {
    fn from_step(title: &str, step: Step) -> Self {
        Self {
            title: title.to_owned(),
            steps: vec![step],
            ..Self::default()
        }
    }

    fn invalid(title: &str, message: &str) -> Self {
        Self {
            title: title.to_owned(),
            invalid: Some(message.to_owned()),
            ..Self::default()
        }
    }

    fn paths(paths: Vec<String>, title: &str, command: &[&str]) -> Self {
        if paths.is_empty() || paths.iter().any(|path| !valid_path(path)) {
            return Self::invalid(title, "Choose one or more files inside this repository.");
        }
        // NUL-delimited stdin avoids shell quoting and Windows command-length limits.
        let mut step = Step::cmd(command);
        step.push("--pathspec-from-file=-");
        step.push("--pathspec-file-nul");
        for path in paths {
            step.stdin.extend_from_slice(path.as_bytes());
            step.stdin.push(0);
        }
        Self::from_step(title, step)
    }

    pub fn stage(paths: Vec<String>, stage: bool) -> Self {
        if stage {
            Self::paths(paths, "Stage", &["add", "--all"])
        } else {
            Self::paths(paths, "Unstage", &["reset", "-q"])
        }
    }

    pub fn discard(paths: Vec<String>) -> Self {
        Self::paths(paths, "Discard changes", &["restore", "--worktree"])
    }

    pub fn quick_checkout(target: &str, detach: bool) -> Self {
        let target = target.trim();
        if target.is_empty() || target.starts_with('-') || target.contains(['\n', '\r', '\0']) {
            return Self::invalid("Checkout", "Enter a valid branch or commit.");
        }
        let step = if detach {
            Step::cmd(&["switch", "--detach", target])
        } else {
            Step::cmd(&["switch", target])
        };
        Self::from_step("Checkout", step)
    }

    /// Stage only the caller's explicit visible paths before committing the index.
    /// The caller must still confirm any hidden entries already present in the index.
    pub fn commit_visible(message: String, amend: bool, paths: Vec<String>) -> Self {
        let mut commit = Self::commit(message, amend);
        if !paths.is_empty() && commit.invalid.is_none() {
            let mut stage = Self::stage(paths, true);
            if stage.invalid.is_some() {
                return stage;
            }
            commit.steps.insert(0, stage.steps.remove(0));
        }
        commit
    }

    pub fn commit(message: String, amend: bool) -> Self {
        let mut step = Step::cmd(&["commit"]);
        step.option(amend, "--amend");
        if message.trim().is_empty() {
            if !amend {
                return Self::invalid("Commit", "Enter a commit message.");
            }
            step.push("--no-edit");
        } else {
            step.push("-F");
            step.push("-");
            step.stdin = message.into_bytes();
        }
        Self::from_step("Commit", step)
    }

    pub fn patch(patch: String, mode: &str) -> Self {
        let mut step = Step::cmd(&["apply", "--whitespace=nowarn"]);
        let title = match mode {
            "stage" => {
                step.push("--cached");
                "Stage hunk"
            }
            "unstage" => {
                step.push("--cached");
                step.push("--reverse");
                "Unstage hunk"
            }
            "discard" => {
                step.push("--reverse");
                "Discard hunk"
            }
            _ => return Self::invalid("Apply hunk", "Unknown patch operation."),
        };
        step.push("-");
        step.stdin = patch.into_bytes();
        Self::from_step(title, step)
    }
}

fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains('\0')
        && Path::new(path)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

#[cfg(test)]
mod tests;
