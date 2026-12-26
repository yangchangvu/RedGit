//! Clone treats a picked directory as a parent by default. The preview,
//! the Git argument and the path opened afterwards share one resolver.
use super::*;
use std::{fs, io::ErrorKind, sync::mpsc, thread};

#[derive(Default)]
pub(super) struct Destination {
    pub(super) exact: bool,
    pub(super) custom: Option<String>,
    pub(super) checking: Option<mpsc::Receiver<Result<Job, Issue>>>,
    pub(super) existing: Option<PathBuf>,
    pub(super) open: Option<PathBuf>,
    pub(super) focus_folder: bool,
    pub(super) consumed_enter: bool,
}

pub(super) struct Issue {
    pub message: String,
    pub existing: Option<PathBuf>,
}

impl Issue {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            existing: None,
        }
    }
}

fn suggested_name(source: &str) -> String {
    let source = source.trim();
    let mut remote = source.split(['?', '#']).next().unwrap_or_default();
    if let Some((_, suffix)) = remote.split_once("://") {
        // Do not suggest the host or URL userinfo if no path was entered.
        remote = suffix.split_once('/').map_or("", |(_, path)| path);
    } else if !source.contains(':') && !source.contains('@') || Path::new(source).is_absolute() {
        remote = source;
    }
    let path = remote.trim_end_matches(['/', '\\']);
    let last = path.rsplit(['/', '\\', ':']).next().unwrap_or_default();
    let name = if last == ".git" {
        path.strip_suffix(".git")
            .unwrap_or_default()
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\', ':'])
            .next()
            .unwrap_or_default()
    } else if last.to_ascii_lowercase().ends_with(".git") {
        &last[..last.len() - 4]
    } else {
        last
    };
    name.to_owned()
}

fn validate_folder(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Enter a repository folder name.".into());
    }
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|s| {
            matches!(
                s,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    });
    if reserved
        || name.eq_ignore_ascii_case(".git")
        || name.trim() != name
        || name.ends_with('.')
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name.encode_utf16().count() > 255
    {
        return Err(
            "Use a valid folder name without slashes, reserved characters or a trailing dot."
                .into(),
        );
    }
    Ok(())
}

impl Destination {
    pub(super) fn picked(&mut self, target: &mut String, path: PathBuf) {
        *target = path.to_string_lossy().into_owned();
        self.existing = None;
    }
    pub(super) fn new(target: &str) -> Self {
        // An explicit destination passed by a caller is already a complete path.
        Self {
            exact: !target.is_empty(),
            ..Self::default()
        }
    }
    pub(super) fn path(&self, source: &str, parent: &str) -> Result<PathBuf, String> {
        let path = Path::new(parent.trim());
        if !path.is_absolute() {
            return Err("Choose a folder or enter an absolute path.".into());
        }
        if self.exact {
            return Ok(path.to_owned());
        }
        let folder = self
            .custom
            .clone()
            .unwrap_or_else(|| suggested_name(source));
        validate_folder(&folder)?;
        Ok(path.join(folder))
    }

    // Inspect at most one entry, including hidden files. Do not create, clean,
    // rename or delete anything. Git still performs its own check when it runs.
    pub(super) fn check(path: &Path) -> Result<(), Issue> {
        match fs::symlink_metadata(path) {
            Ok(meta) if !meta.is_dir() || meta.is_symlink() => {
                return Err(Issue::new(
                    "A file or link already exists at this path. Choose a different destination.",
                ));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => {
                for dir in path.ancestors().skip(1) {
                    match fs::metadata(dir) {
                        Ok(m) if m.is_dir() => return Ok(()),
                        Ok(_) => {
                            return Err(Issue::new(
                                "The parent path contains a file. Choose another folder.",
                            ));
                        }
                        Err(e) if e.kind() == ErrorKind::NotFound => continue,
                        Err(e) => {
                            return Err(Issue::new(format!(
                                "Cannot access the parent folder. {e}"
                            )));
                        }
                    }
                }
                return Err(Issue::new(
                    "The selected drive or parent folder is unavailable.",
                ));
            }
            Err(e) => return Err(Issue::new(format!("Cannot access the destination. {e}"))),
        }
        let first = fs::read_dir(path).and_then(|mut entries| entries.next().transpose());
        match first {
            Ok(None) => Ok(()),
            Ok(Some(_)) if path.join(".git").exists() => Err(Issue {
                message: "A repository already exists here. Open it or choose another name.".into(),
                existing: Some(path.to_owned()),
            }),
            Ok(Some(_)) => Err(Issue::new(
                "This folder is not empty. Choose a different name or an empty folder. Your files are unchanged.",
            )),
            Err(e) => Err(Issue::new(format!("Cannot read the destination. {e}"))),
        }
    }

    pub(super) fn start(&mut self, ctx: &egui::Context, job: Job) {
        let (tx, rx) = mpsc::channel();
        self.checking = Some(rx);
        let ctx = ctx.clone();
        thread::spawn(move || {
            let result = job
                .open
                .as_deref()
                .ok_or_else(|| Issue::new("Missing clone path."))
                .and_then(Self::check);
            let _ = tx.send(result.map(|_| job));
            ctx.request_repaint();
        });
    }

    pub(super) fn poll(&mut self) -> Option<Result<Job, Issue>> {
        let status = match self.checking.as_ref()?.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(Issue::new("Could not check the destination. Try again."))
            }
        };
        self.checking = None;
        Some(status)
    }
}

impl Dialog {
    /// Start with the same parent-folder semantics as the native Browse picker.
    pub fn clone_in_folder(parent: &Path, source: &str) -> Self {
        let mut dialog = Self::new(Action::Clone, "", "", &[]);
        dialog
            .destination
            .picked(&mut dialog.target, parent.to_owned());
        dialog.name = source.to_owned();
        dialog
    }

    pub fn take_existing_repository(&mut self) -> Option<PathBuf> {
        self.destination.open.take()
    }

    pub(super) fn clone_form(&mut self, ui: &mut egui::Ui) {
        use egui::{Margin, RichText, TextEdit};
        let state = &mut self.destination;
        state.consumed_enter = false;
        let mut changed = false;
        ui.label("Repository URL or local path");
        let edit = ui.add(
            TextEdit::singleline(&mut self.name)
                .hint_text("https://github.com/owner/project.git")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(7, 5)),
        );
        changed |= edit.changed();
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        ui.label(if state.exact {
            "Destination folder (must be empty)"
        } else {
            "Parent folder"
        });
        ui.horizontal(|ui| {
            let input = ui.add(
                TextEdit::singleline(&mut self.target)
                    .desired_width((ui.available_width() - 102.).max(90.))
                    .margin(Margin::symmetric(7, 5))
                    .hint_text("Choose a location…"),
            );
            changed |= input.changed();
            if state.focus_folder && (self.target.is_empty() || state.exact) {
                input.request_focus();
                state.focus_folder = false;
            }
            if ui
                .add(egui::Button::new("Browse…").min_size(egui::vec2(81., 29.)))
                .clicked()
            {
                state.consumed_enter = true;
                let title = if state.exact {
                    "Choose an empty folder"
                } else {
                    "Choose the parent folder for the new repository"
                };
                let mut picker = rfd::FileDialog::new().set_title(title);
                if Path::new(&self.target).is_absolute() {
                    picker = picker.set_directory(&self.target)
                }
                if let Some(p) = picker.pick_folder() {
                    state.picked(&mut self.target, p);
                    changed = true;
                }
            }
        });
        let mut create = !state.exact;
        let toggle = ui.checkbox(&mut create, "Create a new folder for this repository");
        if toggle.changed() {
            state.exact = !create;
            state.consumed_enter = true;
            changed = true;
        }
        if create {
            let mut folder = state
                .custom
                .clone()
                .unwrap_or_else(|| suggested_name(&self.name));
            ui.horizontal(|ui| {
                ui.label("Folder name");
                let field = ui.add(
                    TextEdit::singleline(&mut folder)
                        .desired_width((ui.available_width() - 80.).max(80.))
                        .margin(Margin::symmetric(7, 5))
                        .hint_text("Repository name"),
                );
                if field.changed() {
                    state.custom = Some(folder);
                    changed = true;
                }
                if std::mem::take(&mut state.focus_folder) {
                    field.request_focus();
                }
                if ui
                    .add_enabled(
                        state.custom.is_some(),
                        egui::Button::new("Auto").min_size(egui::vec2(59., 29.)),
                    )
                    .on_hover_text("Use the name from the repository URL")
                    .clicked()
                {
                    state.custom = None;
                    changed = true;
                    state.consumed_enter = true;
                }
            });
        }
        if changed {
            self.error.clear();
            state.existing = None;
        }
        let path = state.path(&self.name, &self.target);
        let color = ui.visuals().hyperlink_color;
        egui::Frame::new()
            .fill(if ui.visuals().dark_mode {
                egui::Color32::from_rgb(31, 53, 78)
            } else {
                egui::Color32::from_rgb(234, 243, 255)
            })
            .inner_margin(9)
            .corner_radius(5)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Clone into").strong().size(12.));
                match path {
                    Ok(path) => {
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.display().to_string()).color(color),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    }
                    Err(_) if self.target.is_empty() || self.name.is_empty() => {
                        ui.weak("Enter the source and choose a folder to preview the path.");
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                }
            });
        let advanced = ui.collapsing("Advanced options", |ui| {
            ui.label("Branch (optional)");
            ui.add(
                TextEdit::singleline(&mut self.note)
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(7, 5)),
            );
            ui.checkbox(&mut self.flags[0], "Clone submodules recursively");
            ui.checkbox(&mut self.flags[1], "Shallow clone (latest revision only)");
        });
        state.consumed_enter |= advanced.header_response.clicked();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_only_the_repo_component() {
        for (source, expected) in [
            ("https://github.com/team/RedGit.git", "RedGit"),
            ("https://example.org/org/app.git/?ref=42#test", "app"),
            ("ssh://git@example.org:2222/group/hello.git", "hello"),
            ("git@github.com:team/project.git", "project"),
            ("git@intranet:hello.git", "hello"),
            (r"D:\dev\Công cụ\Red Git.git", "Red Git"),
            ("file:///srv/project/.git", "project"),
            ("https://test@example.org/", ""),
            ("https://example.org", ""),
            ("git@localhost:path/.git", "path"),
        ] {
            assert_eq!(suggested_name(source), expected, "{source}");
        }
    }

    #[test]
    fn folder_is_exactly_one_safe_component() {
        for name in [
            "",
            ".",
            "..",
            ".git",
            ".GiT",
            r"..\src",
            "a/b",
            r"C:\Temp",
            "NUL",
            "AUX.txt",
            "LPT4",
            ".git.",
            "test.",
            "trim ",
            "a:b",
            r"\\server\dir",
            "x\nfile",
        ] {
            assert!(
                validate_folder(name).is_err(),
                "Unexpected valid child {name}"
            );
        }
        for name in ["RedGit", "Bản sao 1", "client.v2", "contest", "x.gitignore"] {
            assert!(validate_folder(name).is_ok())
        }
    }

    #[test]
    fn automatic_folder_rename_and_exact_paths_are_explicit() {
        let mut dst = Destination::default();
        let dir = std::env::temp_dir();
        let mut value = String::new();
        dst.picked(&mut value, dir.clone());
        assert_eq!(
            dst.path("git@host:one.git", &value).unwrap(),
            dir.join("one")
        );
        assert_eq!(
            dst.path("git@host:two.git", &value).unwrap(),
            dir.join("two")
        );
        dst.custom = Some("different".to_owned());
        assert_eq!(
            dst.path("git@host:three.git", &value).unwrap(),
            dir.join("different")
        );
        dst.custom = Some(String::new());
        assert!(dst.path("git@host:one.git", &value).is_err());
        dst.exact = true;
        assert_eq!(dst.path("git@host:one.git", &value).unwrap(), dir);
        assert!(dst.path("git@host:one.git", "relative").is_err());
    }
}
