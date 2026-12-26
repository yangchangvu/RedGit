use super::*;
use egui::{Color32, RichText, Ui};

fn field(ui: &mut Ui, label: &str, text: &mut String, focus: &mut bool) {
    ui.label(label);
    let edit = ui.add(
        egui::TextEdit::singleline(text)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(7, 5)),
    );
    if std::mem::take(focus) {
        edit.request_focus();
    }
}

fn path_field(ui: &mut Ui, label: &str, text: &mut String, action: Action, focus: &mut bool) {
    ui.label(label);
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(ui.available_width() - 100.)
                .margin(egui::Margin::symmetric(7, 5)),
        );
        if std::mem::take(focus) {
            edit.request_focus();
        }
        if ui.button("Browse…").clicked() {
            let picker = rfd::FileDialog::new();
            let path = match action {
                Action::Archive => picker.add_filter("ZIP", &["zip"]).save_file(),
                Action::ApplyPatch => picker.pick_file(),
                _ => picker.pick_folder(),
            };
            if let Some(path) = path {
                *text = path.to_string_lossy().into_owned();
            }
        }
    });
}

fn choices(ui: &mut Ui, label: &str, choice: &mut usize, options: &[&str]) {
    ui.label(label);
    egui::ComboBox::from_id_salt(label)
        .width(ui.available_width())
        .selected_text(options[*choice])
        .show_ui(ui, |ui| {
            for (i, option) in options.iter().enumerate() {
                ui.selectable_value(choice, i, *option);
            }
        });
}

fn warning(ui: &mut Ui, msg: &str) {
    ui.colored_label(ui.visuals().warn_fg_color, msg);
}

impl Dialog {
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Job> {
        let mut submit = false;
        let first = self.focus;
        let label = self.action.label();
        let modal = egui::Modal::new(egui::Id::new(("redgit_action", label)))
            .backdrop_color(Color32::from_black_alpha(72))
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(18)
                    .corner_radius(8),
            )
            .show(ctx, |ui| {
                ui.set_width(388.0_f32.min((ctx.content_rect().width() - 60.).max(235.)));
                ui.spacing_mut().item_spacing = egui::vec2(8., 6.);
                ui.spacing_mut().button_padding = egui::vec2(10., 5.);
                ui.horizontal(|ui| {
                    ui.heading(label);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            self.closed = true;
                        }
                    });
                });
                ui.separator();
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 180.).max(100.))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.form(ui);
                        if !self.error.is_empty() {
                            ui.colored_label(ui.visuals().error_fg_color, &self.error);
                        }
                    });
                ui.add_space(4.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let color = if self.destructive() {
                        Color32::from_rgb(183, 48, 50)
                    } else {
                        Color32::from_rgb(24, 105, 188)
                    };
                    let button =
                        egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(color);
                    submit = ui.add(button.min_size(egui::vec2(85., 26.))).clicked();
                    if ui.button("Cancel").clicked() {
                        self.closed = true;
                    }
                });
            });
        self.focus = false;
        if modal.should_close() {
            self.closed = true;
        }
        if !first
            && modal.is_top_modal
            && !modal.any_popup_open
            && !egui::Popup::is_any_open(ctx)
            && !self.destructive()
            && ctx.input(|i| i.key_pressed(egui::Key::Enter))
        {
            submit = true;
        }
        if submit && !self.closed {
            match self.build() {
                Ok(job) => {
                    self.closed = true;
                    return Some(job);
                }
                Err(e) => self.error = e,
            }
        }
        None
    }

    fn destructive(&self) -> bool {
        use Action::*;
        matches!(
            self.action,
            DeleteFile
                | Discard
                | StashDrop
                | DeleteBranch
                | DeleteTag
                | RemoveRemote
                | RemoveWorktree
                | Ours
                | Theirs
                | Abort
                | Skip
        ) || (self.action == Reset && self.choice == 2)
            || (self.action == Push && self.flags[2])
    }

    fn pick_remote(&mut self, ui: &mut Ui) {
        if self.remotes.is_empty() {
            warning(
                ui,
                "No remotes configured. Add a remote to this repository.",
            );
            return;
        }
        ui.label("Remote");
        egui::ComboBox::from_id_salt("git-remote")
            .width(ui.available_width())
            .selected_text(&self.remote)
            .show_ui(ui, |ui| {
                for remote in &self.remotes {
                    ui.selectable_value(&mut self.remote, remote.clone(), remote);
                }
            });
    }

    fn form(&mut self, ui: &mut Ui) {
        use Action::*;
        let op = self.action;
        match op {
            Clone | Init => {
                if op == Clone {
                    field(
                        ui,
                        "Repository URL or local path",
                        &mut self.name,
                        &mut self.focus,
                    );
                }
                path_field(
                    ui,
                    "Destination folder",
                    &mut self.target,
                    op,
                    &mut self.focus,
                );
                if op == Clone {
                    field(ui, "Branch (optional)", &mut self.note, &mut self.focus);
                    ui.checkbox(&mut self.flags[0], "Clone submodules recursively");
                    ui.checkbox(&mut self.flags[1], "Shallow clone (latest revision only)");
                } else {
                    field(ui, "Initial branch", &mut self.name, &mut self.focus);
                }
            }
            Fetch => {
                ui.checkbox(&mut self.flags[3], "Fetch all remotes");
                if !self.flags[3] {
                    self.pick_remote(ui);
                }
                ui.checkbox(&mut self.flags[0], "Fetch all tags");
                ui.checkbox(&mut self.flags[1], "Remove stale remote-tracking branches");
                ui.checkbox(&mut self.flags[2], "Force fetch");
            }
            Pull => {
                ui.label(format!("Update local branch  {}", self.branch));
                self.pick_remote(ui);
                field(ui, "Remote branch", &mut self.target, &mut self.focus);
                choices(
                    ui,
                    "Update method",
                    &mut self.choice,
                    &[
                        "Rebase local commits",
                        "Merge remote changes",
                        "Fast-forward only",
                    ],
                );
                ui.checkbox(
                    &mut self.flags[0],
                    "Automatically stash and reapply local changes",
                );
            }
            Push => {
                ui.label(format!("Push from  {}", self.branch));
                self.pick_remote(ui);
                field(ui, "Destination branch", &mut self.target, &mut self.focus);
                ui.checkbox(&mut self.flags[0], "Track this remote branch");
                ui.checkbox(&mut self.flags[1], "Push all tags");
                ui.checkbox(&mut self.flags[2], "Force push (with lease)");
                ui.checkbox(&mut self.flags[3], "Skip pre-push hook");
                if self.flags[2] {
                    warning(ui, "Force push can overwrite remote commits.");
                }
            }
            Branch | Tag => {
                let tag = op == Tag;
                field(
                    ui,
                    if tag { "Tag name" } else { "Branch name" },
                    &mut self.name,
                    &mut self.focus,
                );
                field(ui, "Start at", &mut self.target, &mut self.focus);
                if tag {
                    field(ui, "Annotation (optional)", &mut self.note, &mut self.focus);
                } else {
                    ui.checkbox(&mut self.flags[0], "Check out new branch");
                }
            }
            Checkout => {
                field(ui, "Branch or revision", &mut self.target, &mut self.focus);
                ui.checkbox(&mut self.flags[0], "Detach HEAD at this revision");
            }
            RenameBranch => {
                ui.label(format!("Rename  {}", self.target));
                field(ui, "New branch name", &mut self.name, &mut self.focus);
            }
            DeleteBranch | DeleteTag => {
                ui.label(format!("Delete {} locally?", self.target));
                if op == DeleteBranch {
                    ui.checkbox(&mut self.flags[0], "Force delete an unmerged branch");
                    if self.flags[0] {
                        warning(ui, "Commits unique to this branch may become unreachable.");
                    }
                }
            }
            Merge | Rebase => {
                ui.label(format!("Current branch  {}", self.branch));
                field(
                    ui,
                    if op == Merge {
                        "Merge from"
                    } else {
                        "Rebase onto"
                    },
                    &mut self.target,
                    &mut self.focus,
                );
                if op == Merge {
                    choices(
                        ui,
                        "Merge method",
                        &mut self.choice,
                        &[
                            "Default",
                            "Always create merge commit",
                            "Fast-forward only",
                            "Squash into staged changes",
                        ],
                    );
                } else {
                    ui.checkbox(&mut self.flags[1], "Preserve merge structure");
                    warning(ui, "Rebase rewrites local history.");
                }
                ui.checkbox(&mut self.flags[0], "Automatically stash local changes");
            }
            CherryPick | Revert => {
                field(ui, "Commit", &mut self.target, &mut self.focus);
                ui.checkbox(&mut self.flags[0], "Stage changes without committing");
                ui.checkbox(&mut self.flags[1], "Merge commit · use first parent");
            }
            Reset => {
                field(
                    ui,
                    "Move current branch to",
                    &mut self.target,
                    &mut self.focus,
                );
                choices(
                    ui,
                    "Reset mode",
                    &mut self.choice,
                    &[
                        "Mixed · keep changes unstaged",
                        "Soft · keep staged changes",
                        "Hard · discard tracked changes",
                        "Keep · preserve local edits",
                    ],
                );
                if self.choice == 2 {
                    warning(
                        ui,
                        "Hard reset removes tracked edits and can overwrite obstructing untracked files.",
                    );
                }
            }
            Stash => {
                field(ui, "Message (optional)", &mut self.note, &mut self.focus);
                choices(
                    ui,
                    "After stashing",
                    &mut self.choice,
                    &["Clean working tree", "Keep staged", "Keep all"],
                );
                ui.checkbox(&mut self.flags[0], "Include untracked files");
            }
            StashApply | StashPop | StashDrop | StashBranch => {
                ui.strong(&self.target);
                match op {
                    StashDrop => warning(ui, "This permanently removes the selected stash."),
                    StashBranch => field(ui, "New branch name", &mut self.name, &mut self.focus),
                    _ => {
                        ui.checkbox(&mut self.flags[0], "Restore the staged state");
                    }
                }
            }
            Discard | DeleteFile | Ours | Theirs => {
                ui.strong(&self.target);
                warning(
                    ui,
                    match op {
                        Discard => "Unstaged changes will be lost. Staged changes will remain.",
                        DeleteFile => "This untracked file will be deleted permanently.",
                        _ => {
                            "Replace the working file with this side and mark it resolved. During a rebase, ours is the base branch."
                        }
                    },
                );
            }
            AddRemote | EditRemote | RemoveRemote => {
                if op == AddRemote {
                    field(ui, "Remote name", &mut self.name, &mut self.focus);
                } else {
                    ui.strong(&self.target);
                }
                if op == RemoveRemote {
                    warning(
                        ui,
                        "Remove local remote configuration and its remote-tracking refs?",
                    );
                } else {
                    field(
                        ui,
                        "Repository URL or local path",
                        &mut self.note,
                        &mut self.focus,
                    );
                }
            }
            AddWorktree => {
                path_field(
                    ui,
                    "Worktree directory",
                    &mut self.note,
                    op,
                    &mut self.focus,
                );
                field(ui, "New branch (optional)", &mut self.name, &mut self.focus);
                field(ui, "Start at", &mut self.target, &mut self.focus);
            }
            RemoveWorktree => {
                ui.strong(&self.target);
                warning(
                    ui,
                    "Git will remove this worktree directory if it is clean.",
                );
            }
            AddSubmodule => {
                field(ui, "Repository URL", &mut self.note, &mut self.focus);
                field(
                    ui,
                    "Relative destination (optional)",
                    &mut self.name,
                    &mut self.focus,
                );
            }
            UpdateSubmodules => {
                if self.target.is_empty() {
                    ui.strong("All submodules");
                } else {
                    ui.strong(&self.target);
                }
                ui.checkbox(&mut self.flags[0], "Include nested submodules");
                ui.checkbox(&mut self.flags[1], "Follow remote-tracking branches");
            }
            Bisect => {
                choices(
                    ui,
                    "Operation",
                    &mut self.choice,
                    &[
                        "Start bisect",
                        "Mark good",
                        "Mark bad",
                        "Skip commit",
                        "Finish and restore original branch",
                    ],
                );
                if self.choice == 0 {
                    field(ui, "Known bad commit", &mut self.target, &mut self.focus);
                    field(ui, "Known good commit", &mut self.name, &mut self.focus);
                }
            }
            ApplyPatch => {
                path_field(ui, "Patch file", &mut self.target, op, &mut self.focus);
                choices(
                    ui,
                    "Apply to",
                    &mut self.choice,
                    &[
                        "Working tree",
                        "Working tree and index",
                        "Import commits (git am)",
                        "Check only",
                    ],
                );
            }
            FormatPatch | Archive => {
                field(ui, "Revision", &mut self.target, &mut self.focus);
                path_field(
                    ui,
                    if op == Archive {
                        "New ZIP file"
                    } else {
                        "Output folder"
                    },
                    &mut self.name,
                    op,
                    &mut self.focus,
                );
            }
            Lfs => {
                choices(
                    ui,
                    "Operation",
                    &mut self.choice,
                    &[
                        "Pull LFS objects",
                        "Fetch LFS objects",
                        "Install locally",
                        "Track",
                        "Untrack",
                        "Push LFS objects",
                    ],
                );
                if matches!(self.choice, 3 | 4) {
                    field(ui, "Pattern", &mut self.name, &mut self.focus);
                }
                if self.choice == 5 {
                    self.pick_remote(ui);
                }
            }
            GarbageCollect => {
                ui.label("Run git gc to compact objects and clean up unnecessary files?");
            }
            Continue | Abort | Skip => {
                ui.label(format!("{} {}?", op.label(), self.target));
                if op != Continue {
                    warning(ui, "Current conflict resolution edits may be lost.");
                }
            }
            Identity => {
                field(ui, "Commit name", &mut self.name, &mut self.focus);
                field(ui, "Commit email", &mut self.note, &mut self.focus);
                ui.label("Updates local Git configuration for all worktrees of this repository. Authentication is separate.");
            }
        }
    }
}
