//! Git owns the rebase and conflict state. The helper only accepts the exact
//! list reviewed in RedGit, and writes two fixed Git editor targets.
use super::*;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    process::Command,
    sync::{Arc, Mutex},
    thread,
};

const MARKER: &str = "redgit-reword.json";
const SEQ: &str = "--redgit-sequence-editor";
const MSG: &str = "--redgit-message-editor";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Move {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}
impl Move {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pick => "pick",
            Self::Reword => "reword",
            Self::Squash => "squash",
            Self::Fixup => "fixup",
            Self::Drop => "drop",
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Line {
    sha: String,
    op: Move,
    body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Plan {
    branch: String,
    base: String,
    head: String,
    lines: Vec<Line>,
}

fn read(dir: &Path, env: &[(String, String)], args: &[&str]) -> Result<String, String> {
    let output = runner::git(dir, env)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    String::from_utf8(output.stdout).map_err(|_| "Commit metadata is not UTF-8.".into())
}

fn oid(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Plan {
    fn validate(&self) -> Result<(), String> {
        let mut kept = false;
        if self.lines.is_empty() || self.lines.len() > 50 || !oid(&self.head) || !oid(&self.base) {
            return Err("Invalid rebase range.".into());
        }
        let mut seen = std::collections::HashSet::new();
        for l in &self.lines {
            if !oid(&l.sha) || !seen.insert(&l.sha) {
                return Err("Invalid or duplicate commit.".into());
            }
            match l.op {
                Move::Fixup | Move::Squash if !kept => {
                    return Err("Pick a commit before using squash or fixup.".into());
                }
                Move::Reword if l.body.trim().is_empty() || l.body.contains('\0') => {
                    return Err("Enter a message for each reworded commit.".into());
                }
                Move::Drop => (),
                _ => kept = true,
            }
        }
        if !kept {
            return Err("Keep at least one commit.".into());
        }
        Ok(())
    }
    fn job(self) -> Result<Job, String> {
        self.validate()?;
        let mut step = Step::cmd(&[
            "-c",
            "rebase.abbreviateCommands=false",
            "-c",
            "core.commentChar=#",
            "rebase",
            "--interactive",
            "--no-autosquash",
            "--no-autostash",
            "--no-update-refs",
            "--no-rebase-merges",
            "--empty=keep",
            "--no-fork-point",
            &self.base,
        ]);
        step.plan = Some(self);
        Ok(Job::from_step("Interactive rebase", step))
    }
    pub(super) fn prepare(
        &self,
        dir: &Path,
        env: &[(String, String)],
        cmd: &mut Command,
    ) -> Result<(), String> {
        self.validate()?;
        let branch = read(dir, env, &["symbolic-ref", "--short", "HEAD"])?;
        let head = read(dir, env, &["rev-parse", "HEAD"])?;
        if branch.trim() != self.branch || head.trim() != self.head {
            return Err("The branch changed. Reopen Interactive rebase.".into());
        }
        let data = serde_json::to_string(self).map_err(|e| e.to_string())?;
        if data.encode_utf16().count() > 24000 {
            return Err("The reworded messages are too long. Split this operation.".into());
        }
        cmd.env("REDGIT_REBASE_PLAN", data);
        attach(cmd, true)
    }
}

// Git invokes editors via its own shell. No repository paths, commit
// messages, branch names, or other user data are interpolated in the command.
fn attach(cmd: &mut Command, sequence: bool) -> Result<(), String> {
    let app = env::current_exe().map_err(|e| e.to_string())?;
    cmd.env("REDGIT_REBASE_EXE", app);
    #[cfg(not(test))]
    let editor = |mode: &str| format!("\"$REDGIT_REBASE_EXE\" {mode}");
    #[cfg(test)]
    let editor = |mode: &str| {
        format!(
            "REDGIT_EDITOR_TEST={mode} \"$REDGIT_REBASE_EXE\" --exact actions::rebase::tests::rebase_end_to_end --skip"
        )
    };
    if sequence {
        cmd.env("GIT_SEQUENCE_EDITOR", editor(SEQ));
    }
    cmd.env("GIT_EDITOR", editor(MSG));
    Ok(())
}

pub(super) fn resume(
    dir: &Path,
    env: &[(String, String)],
    cmd: &mut Command,
) -> Result<(), String> {
    let root = read(dir, env, &["rev-parse", "--absolute-git-dir"])?;
    if Path::new(root.trim())
        .join("rebase-merge")
        .join(MARKER)
        .is_file()
    {
        attach(cmd, false)?;
    }
    Ok(())
}

pub fn rebase_helper() -> Option<i32> {
    let mut args = env::args_os().skip(1);
    let op = args.next()?;
    if op != SEQ && op != MSG {
        return None;
    }
    let path = PathBuf::from(args.next()?);
    Some(if helper(op == SEQ, &path).is_ok() {
        0
    } else {
        1
    })
}

fn helper(seq: bool, path: &Path) -> Result<(), String> {
    if env::var_os("REDGIT_REBASE_EXE").is_none() {
        return Err("Missing RedGit editor context.".into());
    }
    let root = read(Path::new("."), &[], &["rev-parse", "--absolute-git-dir"])?;
    let root = Path::new(root.trim());
    let state = root.join("rebase-merge");
    let expected = if seq {
        state.join("git-rebase-todo")
    } else {
        root.join("COMMIT_EDITMSG")
    };
    let metadata = fs::symlink_metadata(&expected).map_err(|e| e.to_string())?;
    if !metadata.is_file()
        || path.canonicalize().map_err(|e| e.to_string())?
            != expected.canonicalize().map_err(|e| e.to_string())?
    {
        return Err("Unexpected editor path.".into());
    }
    let file = state.join(MARKER);
    if seq {
        let plan: Plan =
            serde_json::from_str(&env::var("REDGIT_REBASE_PLAN").map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        plan.validate()?;
        let original = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut todo = Vec::new();
        for line in original
            .lines()
            .map(str::trim)
            .filter(|s| !s.starts_with('#') && !s.is_empty())
        {
            let mut parts = line.split_whitespace();
            if parts.next() != Some("pick") {
                return Err("Unsupported Git todo entry.".into());
            }
            let short = parts.next().ok_or("Missing todo commit.")?;
            if short.len() < 4 || !short.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err("Invalid abbreviated commit.".into());
            }
            todo.push(short);
        }
        if todo.len() != plan.lines.len()
            || plan
                .lines
                .iter()
                .any(|l| todo.iter().filter(|s| l.sha.starts_with(**s)).count() != 1)
        {
            return Err("Git history changed.".into());
        }
        let mut rewritten = String::new();
        for line in &plan.lines {
            rewritten.push_str(&format!("{} {}\n", line.op.as_str(), line.sha));
        }
        // Store only in Git's temporary rebase state. Continue can still apply
        // rewords after conflicts, and Git cleans this on finish or abort.
        let handle = fs::File::create_new(file).map_err(|e| e.to_string())?;
        serde_json::to_writer(handle, &plan).map_err(|e| e.to_string())?;
        fs::write(path, rewritten).map_err(|e| e.to_string())?;
    } else {
        let done = fs::read_to_string(state.join("done")).map_err(|e| e.to_string())?;
        let mut fields = done
            .lines()
            .next_back()
            .unwrap_or_default()
            .split_whitespace();
        // For squash and conflict resolution keep Git's composed message.
        if fields.next() != Some("reword") {
            return Ok(());
        }
        let short = fields.next().ok_or("Missing reword commit.")?;
        let plan: Plan = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        plan.validate()?;
        let msg = plan
            .lines
            .iter()
            .find(|line| line.op == Move::Reword && line.sha.starts_with(short))
            .ok_or("Unexpected reword target.")?;
        fs::write(path, format!("{}\n", msg.body.trim_end())).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[derive(Clone)]
pub struct RebaseEditor(Arc<Mutex<Result<Option<Editor>, String>>>);
struct Editor {
    branch: String,
    history: Vec<(String, String, String)>,
    lines: Vec<Line>,
    confirm: bool,
    error: String,
}

impl RebaseEditor {
    pub fn new(ctx: &egui::Context, dir: &Path, branch: &str) -> Self {
        let state = Self(Arc::new(Mutex::new(Ok(None))));
        let out = state.clone();
        let (ctx, dir, branch) = (ctx.clone(), dir.to_owned(), branch.to_owned());
        thread::spawn(move || {
            let loaded = Editor::load(&dir, &branch);
            if let Ok(mut lock) = out.0.lock() {
                *lock = loaded.map(Some);
            }
            ctx.request_repaint();
        });
        state
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Job> {
        let mut state = self.0.lock().ok()?;
        match &mut *state {
            Err(error) => {
                ui.colored_label(ui.visuals().error_fg_color, error.as_str());
                None
            }
            Ok(None) => {
                ui.spinner();
                None
            }
            Ok(Some(editor)) => editor.show(ui),
        }
    }
}

impl Editor {
    fn load(dir: &Path, branch: &str) -> Result<Self, String> {
        if branch.is_empty() || branch == "HEAD" {
            return Err("Check out a local branch first.".into());
        }
        let raw = read(
            dir,
            &[],
            &[
                "log",
                "--first-parent",
                "--no-show-signature",
                "-n",
                "50",
                "--format=%H%x00%P%x00%B%x00",
                "HEAD",
            ],
        )?;
        let mut history = Vec::new();
        let mut fields = raw.split('\0');
        while let (Some(sha), Some(parent), Some(body)) =
            (fields.next(), fields.next(), fields.next())
        {
            if !oid(parent) || !oid(sha.trim()) {
                break;
            }
            history.push((sha.trim().into(), parent.into(), body.trim_end().into()));
        }
        if history.is_empty() {
            return Err("The branch tip is a merge or root commit. Only linear history above it can be edited.".into());
        }
        let mut editor = Self {
            branch: branch.into(),
            history,
            lines: Vec::new(),
            confirm: false,
            error: String::new(),
        };
        editor.reset(editor.history.len().min(5));
        Ok(editor)
    }
    fn reset(&mut self, count: usize) {
        self.lines = self.history[..count]
            .iter()
            .rev()
            .map(|(sha, _, body)| Line {
                sha: sha.clone(),
                body: body.clone(),
                op: Move::Pick,
            })
            .collect();
        self.error.clear();
    }
    fn plan(&self) -> Plan {
        let mut lines = self.lines.clone();
        for line in &mut lines {
            if line.op != Move::Reword {
                line.body.clear();
            }
        }
        Plan {
            branch: self.branch.clone(),
            base: self.history[self.lines.len() - 1].1.clone(),
            head: self.history[0].0.clone(),
            lines,
        }
    }
    fn show(&mut self, ui: &mut egui::Ui) -> Option<Job> {
        use egui::{Button, Color32, ComboBox, Label, RichText, ScrollArea, TextEdit};
        let mut count = self.lines.len();
        ui.horizontal(|ui| {
            ui.strong(&self.branch);
            ui.weak("·  Oldest first");
            if !self.confirm {
                ComboBox::from_id_salt("rebase_count")
                    .selected_text(format!("Last {count} commits"))
                    .show_ui(ui, |ui| {
                        for i in 1..=self.history.len() {
                            ui.selectable_value(&mut count, i, i.to_string());
                        }
                    });
                if count != self.lines.len() || ui.button("Reset plan").clicked() {
                    self.reset(count);
                }
            }
            ui.weak(format!("Base  {}", &self.history[count - 1].1[..9]));
        });
        ui.label("Squash combines messages. Fixup keeps the previous message. The range stops at the first merge or root commit.");
        let mut swap = None;
        let h = (ui.ctx().content_rect().height() - 300.).clamp(115., 420.);
        ScrollArea::vertical().max_height(h).show(ui, |ui| {
            for (idx, line) in self.lines.iter_mut().enumerate() {
                ui.push_id(&line.sha, |ui| {
                    ui.horizontal(|ui| {
                        if !self.confirm {
                            if ui
                                .add_enabled(idx > 0, Button::new("↑"))
                                .on_hover_text("Move earlier")
                                .clicked()
                            {
                                swap = Some((idx, idx - 1));
                            }
                            if ui
                                .add_enabled(idx + 1 < count, Button::new("↓"))
                                .on_hover_text("Move later")
                                .clicked()
                            {
                                swap = Some((idx, idx + 1));
                            }
                            ComboBox::from_id_salt("op")
                                .width(91.)
                                .selected_text(line.op.as_str())
                                .show_ui(ui, |ui| {
                                    for op in [
                                        Move::Pick,
                                        Move::Reword,
                                        Move::Squash,
                                        Move::Fixup,
                                        Move::Drop,
                                    ] {
                                        ui.selectable_value(&mut line.op, op, op.as_str());
                                    }
                                });
                        } else {
                            ui.strong(line.op.as_str());
                        }
                        ui.monospace(&line.sha[..9]);
                        let caption = line.body.lines().next().unwrap_or("");
                        let text = if line.op == Move::Drop {
                            RichText::new(caption)
                                .strikethrough()
                                .color(ui.visuals().error_fg_color)
                        } else {
                            RichText::new(caption)
                        };
                        ui.add(Label::new(text).truncate())
                            .on_hover_text(&line.body);
                    });
                    if line.op == Move::Reword && !self.confirm {
                        ui.add(
                            TextEdit::multiline(&mut line.body)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY),
                        );
                    }
                });
            }
        });
        if let Some((a, b)) = swap {
            self.lines.swap(a, b);
        }
        if !self.error.is_empty() {
            ui.colored_label(ui.visuals().error_fg_color, &self.error);
        }
        if self.confirm {
            ui.colored_label(ui.visuals().warn_fg_color,"This rewrites the checked-out branch. Dropped commits leave the branch. Confirm the order before continuing.");
            let mut run = false;
            ui.horizontal(|ui| {
                if ui.button("Back").clicked() {
                    self.confirm = false;
                }
                run = ui
                    .add(
                        Button::new(RichText::new("Rewrite branch").color(Color32::WHITE))
                            .fill(Color32::from_rgb(180, 45, 50)),
                    )
                    .clicked();
            });
            if run {
                match self.plan().job() {
                    Ok(job) => return Some(job),
                    Err(e) => self.error = e,
                }
            }
        } else if ui.button("Review changes…").clicked() {
            self.error.clear();
            if self
                .lines
                .iter()
                .zip(self.history[..count].iter().rev())
                .all(|(line, (sha, _, _))| line.op == Move::Pick && line.sha == *sha)
            {
                self.error = "Change the order or choose an action first.".into();
            } else {
                match self.plan().validate() {
                    Ok(()) => self.confirm = true,
                    Err(e) => self.error = e,
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn rebase_end_to_end() {
        // The Rust test runner stands in for the GUI executable when Git
        // spawns either editor. Git appends the path as the --skip argument.
        if let Ok(mode) = env::var("REDGIT_EDITOR_TEST") {
            helper(mode == SEQ, Path::new(&env::args_os().next_back().unwrap())).unwrap();
            return;
        }
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("redgit rebase {}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let vars: Vec<(String, String)> = [
            ("GIT_CONFIG_GLOBAL", ""),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect();
        let run = |job: Job| job.run(&dir, &AtomicBool::new(false), |_| {}, &vars);
        run(Dialog::new(Action::Init, dir.to_str().unwrap(), "", &[])
            .build()
            .unwrap())
        .unwrap();
        for name in ["base", "A", "B", "C", "D", "E"] {
            fs::write(dir.join(name), name).unwrap();
            run(Job::commit_visible(name.into(), false, vec![name.into()])).unwrap();
        }
        let mut editor = Editor::load(&dir, "main").unwrap();
        editor.lines[0].op = Move::Fixup;
        assert!(editor.plan().job().is_err());
        editor.reset(5);
        editor.lines.swap(0, 1);
        editor.lines[0].op = Move::Reword;
        editor.lines[0].body = "Vũ renamed B\n\nliteral $HOME and \"quotes\"".into();
        editor.lines[2].op = Move::Squash;
        editor.lines[3].op = Move::Fixup;
        editor.lines[4].op = Move::Drop;
        let job = editor.plan().job().unwrap();
        run(job).unwrap();
        let history = read(&dir, &vars, &["log", "--format=%s"]).unwrap();
        assert_eq!(
            history.lines().collect::<Vec<_>>(),
            vec!["A", "Vũ renamed B", "base"]
        );
        assert!(
            read(&dir, &vars, &["log", "-1", "--format=%B"])
                .unwrap()
                .contains("\nC")
        );
        assert!(
            read(&dir, &vars, &["log", "-1", "--format=%B", "HEAD~"])
                .unwrap()
                .contains("$HOME")
        );
        assert!(dir.join("D").exists() && !dir.join("E").exists());
        assert!(!dir.join(".git/rebase-merge").exists());
        assert!(run(editor.plan().job().unwrap()).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
