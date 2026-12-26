use super::*;
use egui::{
    Color32, Context, Id, LayerId, Order, Pos2, Rect, RichText, Shape, Stroke, Ui,
    emath::TSTransform,
    epaint::{ClippedShape, shape_transform},
    layers::ShapeIdx,
    vec2,
};
use std::sync::Arc;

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
        .truncate()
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

const OPEN_SECONDS: f64 = 0.165;
const SUBMIT_SECONDS: f64 = 0.210;
const CANCEL_SECONDS: f64 = 0.128;

fn exit_id() -> Id {
    Id::new("redgit_git_dialog_exit")
}

fn now(ctx: &Context) -> f64 {
    ctx.input(|i| i.time)
}
fn phase(elapsed: f64, duration: f64) -> f32 {
    (elapsed / duration).clamp(0., 1.) as f32
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn veil(t: f32) -> Color32 {
    Color32::from_black_alpha((62. * t).round() as u8)
}

#[derive(Clone, Copy)]
struct Pose {
    center: Pos2,
    scale: f32,
    alpha: f32,
}

impl Pose {
    fn dock(card: Rect, dock: Rect) -> Self {
        if dock.is_finite() && dock.is_positive() {
            let scale = (dock.width() / card.width())
                .min(dock.height() / card.height())
                .clamp(0.065, 0.38);
            Self {
                center: dock.center(),
                scale,
                alpha: 0.,
            }
        } else {
            Self {
                center: card.center() - vec2(0., 12.),
                scale: 0.95,
                alpha: 0.,
            }
        }
    }

    fn opening(card: Rect, dock: Rect, t: f32) -> Self {
        let source = Self::dock(card, dock);
        let ease = 1. - (1. - t).powi(3);
        Self {
            center: source.center.lerp(card.center(), ease),
            scale: mix(source.scale, 1., ease),
            alpha: smooth(t / 0.58),
        }
    }

    fn transform(self, card: Rect, shape: &mut ClippedShape) {
        let offset = self.center.to_vec2() - card.center().to_vec2() * self.scale;
        shape.transform(TSTransform::new(offset, self.scale));
        let alpha = self.alpha;
        if alpha < 1. {
            if let Shape::Text(text) = &mut shape.shape {
                text.opacity_factor *= alpha;
            } else {
                shape_transform::adjust_colors(&mut shape.shape, move |c| {
                    if *c != Color32::PLACEHOLDER {
                        *c = c.gamma_multiply(alpha);
                    }
                });
            }
        }
    }
}

// This is a paint-only copy. It has no widgets, keyboard focus or Git job.
// The modal and its command are released on the actual click frame.
struct Exit {
    owner: usize,
    start: f64,
    card: Rect,
    from: Pose,
    target: Rect,
    submitted: bool,
    shapes: Vec<ClippedShape>,
}
impl Exit {
    fn paint(&self, ctx: &Context, progress: Rect) -> bool {
        let duration = if self.submitted {
            SUBMIT_SECONDS
        } else {
            CANCEL_SECONDS
        };
        let t = phase(now(ctx) - self.start, duration);
        if t >= 1. {
            return false;
        }
        let dock = if self.submitted && progress.is_finite() && progress.is_positive() {
            progress
        } else {
            self.target
        };
        let dest = Pose::dock(self.card, dock);
        let travel = if self.submitted {
            smooth(t)
        } else {
            1. - (1. - t).powi(2)
        };
        let pose = Pose {
            center: self.from.center.lerp(dest.center, travel),
            scale: mix(self.from.scale, dest.scale, travel),
            alpha: self.from.alpha * (1. - smooth((t - 0.25) / 0.75)),
        };
        let screen = ctx.content_rect();
        let layer = LayerId::new(Order::Foreground, exit_id());
        ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            list.add(
                screen,
                Shape::rect_filled(screen, 0, veil(self.from.alpha * (1. - smooth(t * 1.55)))),
            );
            for mut part in self.shapes.iter().cloned() {
                pose.transform(self.card, &mut part);
                list.add(part.clip_rect.intersect(screen), part.shape);
            }
        });
        ctx.request_repaint();
        true
    }
}

fn header_icon(ui: &mut Ui, action: Action) {
    use Action::*;
    if !matches!(action, Fetch | Pull | Push | Stash | Branch | Clone) {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
    let color = ui.visuals().hyperlink_color;
    let p = ui.painter();
    p.rect_filled(r, 7, color.gamma_multiply(0.12));
    let pt = |x: f32, y: f32| r.center() + vec2(x, y);
    let stroke = Stroke::new(1.65_f32, color);
    let line = |x, y, v, w| {
        p.line_segment([pt(x, y), pt(v, w)], stroke);
    };
    match action {
        Branch => {
            line(-5., -5., -5., 5.);
            line(-5., 3., 5., -2.);
            line(5., -2., 5., -5.);
            for (x, y) in [(-5., -6.), (-5., 6.), (5., -6.)] {
                p.circle_stroke(pt(x, y), 2., stroke);
            }
        }
        Stash => {
            p.add(Shape::closed_line(
                vec![pt(-8., -3.), pt(0., -7.), pt(8., -3.), pt(0., 1.)],
                stroke,
            ));
            for y in [1., 5.] {
                line(-8., y, 0., y + 4.);
                line(0., y + 4., 8., y);
            }
        }
        _ => {
            let dir = if action == Push { -1. } else { 1. };
            line(0., -8. * dir, 0., 3. * dir);
            line(-4., -dir, 0., 3. * dir);
            line(4., -dir, 0., 3. * dir);
            line(-7., 3. * dir, -7., 7. * dir);
            line(7., 3. * dir, 7., 7. * dir);
            line(-7., 7. * dir, 7., 7. * dir);
        }
    }
}

impl Dialog {
    pub fn show(&mut self, ctx: &Context) -> Option<Job> {
        self.show_at(
            ctx,
            self.owner.unwrap_or_default(),
            Rect::NOTHING,
            Rect::NOTHING,
            false,
        )
    }

    pub fn paint_exit(ctx: &Context, owner: usize, progress: Rect, enabled: bool) {
        let Some(exit) = ctx.data(|data| data.get_temp::<Arc<Exit>>(exit_id())) else {
            return;
        };
        if !enabled || exit.owner != owner || !exit.paint(ctx, progress) {
            ctx.data_mut(|data| data.remove::<Arc<Exit>>(exit_id()));
        }
    }

    pub fn show_at(
        &mut self,
        ctx: &Context,
        owner: usize,
        anchor: Rect,
        progress: Rect,
        motion: bool,
    ) -> Option<Job> {
        if self.closed || *self.owner.get_or_insert(owner) != owner {
            self.closed = true;
            return None;
        }
        let time = now(ctx);
        let first = self.entered.is_none();
        let start = *self.entered.get_or_insert(time);
        let t = if motion {
            phase(time - start, OPEN_SECONDS)
        } else {
            1.
        };
        let screen = ctx.content_rect();
        let label = self.action.label();
        let id = Id::new(("redgit_git_dialog", label, owner));
        let area = egui::Modal::default_area(id).fade_in(false);
        let layer = area.layer();
        // Reserve an untransformed scrim below the live window contents.
        let painter = ctx.layer_painter(layer);
        let scrim = painter.add(Shape::Noop);
        let mut submit = false;
        let mut sizing = false;
        let mut focus = self.focus;
        let popup_open = egui::Popup::is_any_open(ctx);
        let (enter, escape, click_while_moving) = ctx.input(|i| {
            let enter = i.events.iter().any(|e| {
                matches!(
                    e,
                    egui::Event::Key {
                        key: egui::Key::Enter, pressed:true, repeat:false, modifiers, ..
                    } if modifiers.is_none()
                )
            });
            let moving = t < 0.75 && (i.pointer.any_down() || i.pointer.any_released());
            (enter, i.key_pressed(egui::Key::Escape), moving)
        });
        let modal = egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .frame(
                egui::Frame::popup(&ctx.style())
                    .inner_margin(20)
                    .corner_radius(11),
            )
            .show(ctx, |ui| {
                sizing = ui.is_sizing_pass();
                if click_while_moving && !sizing {
                    // Ignore a pointer event against the final layout before the
                    // card has arrived. Keyboard input can still submit early.
                    ui.disable();
                    ui.set_opacity(1.);
                }
                ui.set_width(400_f32.min((screen.width() - 72.).max(235.)));
                ui.spacing_mut().item_spacing = vec2(9., 7.);
                ui.spacing_mut().button_padding = vec2(11., 5.);
                ui.spacing_mut().interact_size.y = 25.;
                ui.horizontal(|ui| {
                    header_icon(ui, self.action);
                    ui.label(RichText::new(label).strong().size(18.));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(19.))
                                    .frame(false)
                                    .min_size(vec2(26., 26.)),
                            )
                            .on_hover_text("Close  ·  Esc")
                            .clicked()
                        {
                            self.closed = true;
                        }
                    });
                });
                ui.add_space(3.);
                egui::ScrollArea::vertical()
                    .max_height((screen.height() - 208.).max(90.))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        self.form(ui);
                        if !self.error.is_empty() {
                            ui.colored_label(ui.visuals().error_fg_color, &self.error);
                        }
                    });
                ui.add_space(5.);
                ui.separator();
                ui.add_space(2.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let primary = if self.destructive() {
                        Color32::from_rgb(181, 48, 54)
                    } else {
                        Color32::from_rgb(21, 102, 192)
                    };
                    let button =
                        egui::Button::new(RichText::new(label).strong().color(Color32::WHITE))
                            .fill(primary)
                            .stroke(Stroke::NONE)
                            .corner_radius(5)
                            .min_size(vec2(90., 31.));
                    submit = ui.add(button).clicked();
                    if ui
                        .add(
                            egui::Button::new("Cancel")
                                .min_size(vec2(88., 31.))
                                .corner_radius(5),
                        )
                        .clicked()
                    {
                        self.closed = true;
                    }
                });
                if !sizing && !click_while_moving {
                    focus = false;
                }
            });
        self.focus = focus;
        if (!popup_open && escape) || (!click_while_moving && modal.should_close()) {
            self.closed = true;
        }
        if !first
            && modal.is_top_modal
            && !popup_open
            && !egui::Popup::is_any_open(ctx)
            && !self.destructive()
            && enter
        {
            submit = true;
        }
        let mut job = None;
        if submit && !self.closed {
            match self.build() {
                Ok(value) => {
                    self.closed = true;
                    job = Some(value);
                }
                Err(error) => {
                    self.error = error;
                    self.focus = true;
                    ctx.request_repaint();
                }
            }
        }
        if sizing {
            ctx.request_repaint();
            return job;
        }
        let card = modal.response.rect;
        let pose = Pose::opening(card, anchor, t);
        painter.set(
            scrim,
            Shape::rect_filled(screen, 0, veil(if motion { smooth(t * 1.45) } else { 1. })),
        );
        if motion && (self.closed || t < 1.) {
            let exit = ctx.graphics_mut(|layers| {
                let list = layers.entry(layer);
                let begin = scrim.0 + 1;
                let snapshot = self.closed.then(|| {
                    Arc::new(Exit {
                        owner,
                        start: time,
                        from: pose,
                        card,
                        submitted: job.is_some(),
                        target: if job.is_some() { progress } else { anchor },
                        shapes: list.all_entries().skip(begin).cloned().collect(),
                    })
                });
                if t < 1. {
                    for i in begin..list.next_idx().0 {
                        list.mutate_shape(ShapeIdx(i), |entry| pose.transform(card, entry));
                    }
                }
                snapshot
            });
            if let Some(snapshot) = exit {
                ctx.data_mut(|d| d.insert_temp(exit_id(), snapshot));
            }
            ctx.request_repaint();
        }
        job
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
            .truncate()
            .selected_text(&self.remote)
            .show_ui(ui, |ui| {
                for remote in &self.remotes {
                    ui.selectable_value(&mut self.remote, remote.clone(), remote);
                }
            });
    }

    fn remote_branch(&mut self, ui: &mut Ui, push: bool) {
        let destination = if push {
            "Destination branch"
        } else {
            "Remote branch"
        };
        ui.horizontal(|ui| {
            ui.weak(if push {
                "Push from"
            } else {
                "Update local branch"
            });
            let branch = if self.branch.is_empty() {
                "HEAD"
            } else {
                &self.branch
            };
            ui.add(
                egui::Label::new(RichText::new(branch).color(ui.visuals().hyperlink_color))
                    .truncate(),
            )
            .on_hover_text(branch);
        });
        if ui.available_width() < 345. || self.remotes.is_empty() {
            self.pick_remote(ui);
            field(ui, destination, &mut self.target, &mut self.focus);
        } else {
            ui.columns(2, |columns| {
                self.pick_remote(&mut columns[0]);
                field(
                    &mut columns[1],
                    destination,
                    &mut self.target,
                    &mut self.focus,
                );
            });
        }
        ui.add_space(2.);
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
                self.remote_branch(ui, false);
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
                self.remote_branch(ui, true);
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

#[cfg(test)]
mod motion_tests {
    use super::*;
    use egui::{Event, FullOutput, Key, Modifiers, RawInput, pos2};

    fn dock() -> Rect {
        Rect::from_center_size(pos2(136., 54.), vec2(60., 44.))
    }
    fn progress() -> Rect {
        Rect::from_center_size(pos2(636., 56.), vec2(290., 40.))
    }
    fn action(kind: Action) -> Dialog {
        Dialog::new(kind, "", "main", &["origin".into()])
    }
    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }
    fn input(t: f64, events: Vec<Event>) -> RawInput {
        RawInput {
            time: Some(t),
            screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(1280., 720.))),
            events,
            ..Default::default()
        }
    }
    fn open(
        ctx: &Context,
        d: &mut Dialog,
        t: f64,
        motion: bool,
        event: Option<Event>,
    ) -> (FullOutput, Option<Job>) {
        let mut job = None;
        let out = ctx.run(input(t, event.into_iter().collect()), |ctx| {
            if let Some(next) = d.show_at(ctx, 4, dock(), progress(), motion) {
                assert!(job.is_none());
                job = Some(next);
            }
        });
        (out, job)
    }
    fn exit(ctx: &Context, t: f64, owner: usize) -> FullOutput {
        ctx.run(input(t, vec![]), |ctx| {
            Dialog::paint_exit(ctx, owner, progress(), true)
        })
    }
    fn exiting(ctx: &Context) -> bool {
        ctx.data(|d| d.get_temp::<Arc<Exit>>(exit_id()).is_some())
    }
    fn footer(output: &FullOutput, label: &str) -> Pos2 {
        output
            .shapes
            .iter()
            .rev()
            .find_map(|s| {
                if let Shape::Text(text) = &s.shape
                    && text.galley.job.text == label
                {
                    Some(text.pos + text.galley.rect.size() * 0.5)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("Missing button {label}"))
    }

    #[test]
    fn actual_labels_travel_from_button_then_to_progress_and_release() {
        let ctx = Context::default();
        let mut d = action(Action::Pull);
        open(&ctx, &mut d, 0., true, None);
        let moving = footer(&open(&ctx, &mut d, 0.033, true, None).0, "Cancel");
        let stable = footer(&open(&ctx, &mut d, 0.23, true, None).0, "Cancel");
        assert!(moving.x > dock().center().x && moving.x < stable.x && moving.y < stable.y);
        let (last, job) = open(&ctx, &mut d, 0.25, true, Some(key(Key::Enter)));
        assert_eq!(job.unwrap().title, "Pull");
        assert!(d.closed && exiting(&ctx));
        assert!((footer(&last, "Pull").y - stable.y).abs() <= 1.);
        assert!(
            open(&ctx, &mut d, 0.28, true, Some(key(Key::Enter)))
                .1
                .is_none()
        );
        let mid = footer(&exit(&ctx, 0.36, 4), "Cancel");
        assert!(mid.y < stable.y && mid.y > progress().center().y);
        let end = footer(&exit(&ctx, 0.45, 4), "Cancel");
        assert!((end.x - progress().center().x).abs() < 24. && end.y < 100.);
        exit(&ctx, 0.47, 4);
        assert!(!exiting(&ctx));
    }

    #[test]
    fn escape_returns_to_source_and_tab_switch_cancels_the_overlay() {
        let ctx = Context::default();
        let mut d = action(Action::Push);
        open(&ctx, &mut d, 0., true, None);
        open(&ctx, &mut d, 0.2, true, None);
        assert!(
            open(&ctx, &mut d, 0.3, true, Some(key(Key::Escape)))
                .1
                .is_none()
        );
        assert!(d.closed && exiting(&ctx));
        let end = footer(&exit(&ctx, 0.408, 4), "Cancel");
        assert!((end.x - dock().center().x).abs() < 45. && end.y < 115.);
        exit(&ctx, 0.41, 5);
        assert!(!exiting(&ctx));
        let mut other = action(Action::Fetch);
        other.bind_owner(9);
        assert!(
            open(&ctx, &mut other, 0.5, true, Some(key(Key::Enter)))
                .1
                .is_none()
        );
        assert!(other.closed);
    }

    #[test]
    fn reduced_motion_mouse_submit_is_immediate_and_has_no_exit() {
        let ctx = Context::default();
        let mut d = action(Action::Fetch);
        open(&ctx, &mut d, 0., false, None);
        let button = footer(&open(&ctx, &mut d, 0.018, false, None).0, "Fetch");
        assert!(button.x > 640. && button.y > 360.);
        open(
            &ctx,
            &mut d,
            0.035,
            false,
            Some(Event::PointerMoved(button)),
        );
        for (t, pressed) in [(0.05, true), (0.068, false)] {
            let event = Event::PointerButton {
                pos: button,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let (_, job) = open(&ctx, &mut d, t, false, Some(event));
            assert_eq!(job.is_some(), !pressed);
        }
        assert!(d.closed && !exiting(&ctx));
    }

    #[test]
    fn enter_does_not_bypass_destructive_or_invalid_forms() {
        for mut dialog in [
            action(Action::Branch),
            Dialog::new(Action::DeleteFile, "scratch.txt", "main", &[]),
        ] {
            let ctx = Context::default();
            open(&ctx, &mut dialog, 0., true, None);
            open(&ctx, &mut dialog, 0.2, true, None);
            assert!(
                open(&ctx, &mut dialog, 0.3, true, Some(key(Key::Enter)))
                    .1
                    .is_none()
            );
            assert!(!dialog.closed && !exiting(&ctx));
        }
    }
}
