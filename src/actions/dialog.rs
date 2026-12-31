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
                Action::StashPatch => picker
                    .add_filter("Git patch", &["patch", "diff"])
                    .save_file(),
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

fn dialog_close_button(ui: &mut Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close"));
    let dark = ui.visuals().dark_mode;
    let hot = response.hovered() || response.has_focus();
    let pressed = response.is_pointer_button_down_on();
    let amt = ui.ctx().animate_bool(response.id.with("hover"), hot);
    let paint = ui.painter();
    let (danger_bg, danger_border, danger_fg) = if dark {
        (
            Color32::from_rgba_unmultiplied(235, 87, 94, if pressed { 66 } else { 42 }),
            Color32::from_rgba_unmultiplied(255, 128, 134, 110),
            Color32::from_rgb(255, 148, 152),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(200, 48, 56, if pressed { 44 } else { 26 }),
            Color32::from_rgba_unmultiplied(200, 48, 56, 85),
            Color32::from_rgb(196, 43, 28),
        )
    };
    let idle_fill = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 10)
    } else {
        Color32::from_rgba_unmultiplied(25, 40, 61, 10)
    };
    let idle_stroke = ui
        .visuals()
        .widgets
        .inactive
        .bg_stroke
        .color
        .gamma_multiply(0.55);
    let fill = if amt > 0. {
        idle_fill.lerp_to_gamma(danger_bg, amt)
    } else {
        idle_fill
    };
    let border = if response.has_focus() {
        ui.visuals().hyperlink_color
    } else if amt > 0. {
        idle_stroke.lerp_to_gamma(danger_border, amt)
    } else {
        idle_stroke
    };
    paint.rect(
        rect,
        6,
        fill,
        Stroke::new(if response.has_focus() { 1.5 } else { 1.0_f32 }, border),
        egui::StrokeKind::Inside,
    );
    let fg = ui.visuals().weak_text_color().lerp_to_gamma(danger_fg, amt);
    let c = rect.center();
    let r = 4.25;
    let stroke = Stroke::new(1.6_f32, fg);
    paint.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
    paint.line_segment([c + vec2(r, -r), c + vec2(-r, r)], stroke);
    let clicked = response.clicked();
    response.on_hover_text("Close  ·  Esc");
    clicked
}

fn warning(ui: &mut Ui, msg: &str) {
    ui.colored_label(ui.visuals().warn_fg_color, msg);
}

const OPEN_SECONDS: f64 = 0.395;
const SUBMIT_SECONDS: f64 = 0.465;
const CANCEL_SECONDS: f64 = 0.290;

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
fn veil(dark: bool, t: f32) -> Color32 {
    let t = t.clamp(0., 1.);
    if dark {
        // A cool slate layer lifts dark panels and mutes text behind the dialog.
        Color32::from_rgba_unmultiplied(78, 89, 106, (148. * t).round() as u8)
    } else {
        Color32::from_black_alpha((52. * t).round() as u8)
    }
}

// A small bend keeps lateral toolbar launches light. Scale the lift with
// vertical travel so local, unanchored dialogs never overshoot their target.
fn travel_center(start: Pos2, end: Pos2, t: f32) -> Pos2 {
    let lift = ((end.y - start.y).abs() * 0.045).min(13.);
    start.lerp(end, t) - vec2(0., 4. * lift * t * (1. - t))
}

#[derive(Clone, Copy)]
struct Pose {
    center: Pos2,
    scale: f32,
    alpha: f32,
    scrim: f32,
    opening: Option<(Rect, f32)>,
}

impl Pose {
    fn dock(card: Rect, dock: Rect) -> (Pos2, f32) {
        if dock.is_finite() && dock.is_positive() {
            let scale = (dock.width() / card.width())
                .min(dock.height() / card.height())
                .clamp(0.065, 0.38);
            (dock.center(), scale)
        } else {
            (card.center() - vec2(0., 12.), 0.95)
        }
    }

    fn opening(card: Rect, dock: Rect, t: f32) -> Self {
        let (start, scale) = Self::dock(card, dock);
        let t = t.clamp(0., 1.);
        // Ease out after a short acceleration. Both endpoint velocities
        // vanish. Position settles slightly ahead of the card's expansion.
        let u = t + 0.28 * t * (1. - t);
        // Quintic easing brings both velocity and acceleration to zero at rest.
        let travel = (u * u * u * (10. + u * (6. * u - 15.))).clamp(0., 1.);
        let grow = smooth(t + 0.24 * t * (1. - t));
        Self {
            center: travel_center(start, card.center(), travel),
            scale: mix(scale, 1., grow),
            alpha: smooth(t / 0.65),
            scrim: smooth(t * 1.45),
            opening: (t < 1.).then_some((dock, t)),
        }
    }

    fn departure(self, card: Rect, dock: Rect, submitted: bool, elapsed: f64, t: f32) -> Self {
        // Enter/Esc can arrive while the dialog is still moving. Continue the
        // opening trajectory briefly, easing its velocity to zero as the exit
        // takes over. This preserves the exact starting pose and velocity.
        let from = if let Some((origin, at)) = self.opening {
            // Integral of the velocity (1 - u)^2. At most 16 ms of extra
            // opening travel remains, even on a long or dropped frame.
            const BRAKE: f64 = 0.048;
            let u = phase(elapsed, BRAKE);
            let carry = (BRAKE / (3. * OPEN_SECONDS)) as f32 * (1. - (1. - u).powi(3));
            Self::opening(card, origin, at + carry)
        } else {
            self
        };
        let (target, scale) = Self::dock(card, dock);
        let bias = if submitted { 0.04 } else { 0.22 };
        let travel = smooth(t + bias * t * (1. - t));
        let shrink = smooth(t + 0.16 * t * (1. - t));
        let fade_at = if submitted { 0.10 } else { 0.08 };
        Self {
            center: travel_center(from.center, target, travel),
            scale: mix(from.scale, scale, shrink),
            alpha: from.alpha * (1. - smooth((t - fade_at) / (1. - fade_at))),
            scrim: from.scrim * (1. - smooth(t / 0.78)),
            opening: None,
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
        let elapsed = (now(ctx) - self.start).max(0.);
        let t = phase(elapsed, duration);
        if t >= 1. {
            return false;
        }
        let dock = if self.submitted && progress.is_finite() && progress.is_positive() {
            progress
        } else {
            self.target
        };
        let pose = self
            .from
            .departure(self.card, dock, self.submitted, elapsed, t);
        let screen = ctx.content_rect();
        let layer = LayerId::new(Order::Foreground, exit_id());
        let scrim = veil(ctx.style().visuals.dark_mode, pose.scrim);
        ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            list.add(screen, Shape::rect_filled(screen, 0, scrim));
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
    if !matches!(
        action,
        Fetch
            | Pull
            | Push
            | Stash
            | Branch
            | Clone
            | Checkout
            | GetBranch
            | Discard
            | DeleteFile
            | DeleteBranch
            | DeleteTag
            | StashDrop
    ) {
        return;
    }
    let (r, _) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
    let color = if matches!(
        action,
        Discard | DeleteFile | DeleteBranch | DeleteTag | StashDrop
    ) {
        if ui.visuals().dark_mode {
            Color32::from_rgb(255, 139, 136)
        } else {
            Color32::from_rgb(184, 49, 57)
        }
    } else {
        ui.visuals().hyperlink_color
    };
    let p = ui.painter();
    p.rect_filled(r, 5, color.gamma_multiply(0.12));
    let pt = |x: f32, y: f32| r.center() + vec2(x, y);
    let stroke = Stroke::new(1.65_f32, color);
    let line = |x, y, v, w| {
        p.line_segment([pt(x, y), pt(v, w)], stroke);
    };
    match action {
        DeleteFile | DeleteBranch | DeleteTag | StashDrop => {
            line(-7., -5., 7., -5.);
            line(-2., -7.5, 2., -7.5);
            line(-5., -5., -4., 7.);
            line(5., -5., 4., 7.);
            line(-4., 7., 4., 7.);
            for x in [-1.6, 1.6] {
                line(x, -1.5, x, 3.5);
            }
        }
        Discard => {
            line(-7., -3., -2., -8.);
            line(-7., -3., -2., 2.);
            p.add(Shape::line(
                vec![
                    pt(-7., -3.),
                    pt(2., -3.),
                    pt(6., 0.),
                    pt(6., 4.),
                    pt(3., 7.),
                    pt(-2., 7.),
                ],
                stroke,
            ));
        }
        Branch | Checkout | GetBranch => {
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
        if !enabled || (exit.owner != 0 && exit.owner != owner) || !exit.paint(ctx, progress) {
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
        let label = self
            .cleanup
            .as_ref()
            .map_or_else(|| self.action.label(), Cleanup::title);
        let id = Id::new(("redgit_git_dialog", label, owner));
        let area = egui::Modal::default_area(id)
            .default_size(vec2(500., ctx.content_rect().height() - 34.))
            .fade_in(false);
        let layer = area.layer();
        // Reserve an untransformed scrim below the live window contents.
        let painter = ctx.layer_painter(layer);
        let scrim = painter.add(Shape::Noop);
        let checking = self.destination.checking.is_some();
        let missing_remote = matches!(
            self.action,
            Action::Fetch | Action::Pull | Action::Push | Action::GetBranch
        ) && self.remotes.is_empty();
        self.refs.handled = false;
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
            .frame(modal_frame(ctx))
            .show(ctx, |ui| {
                sizing = ui.is_sizing_pass();
                if click_while_moving && !sizing {
                    // Ignore a pointer event against the final layout before the
                    // card has arrived. Keyboard input can still submit early.
                    ui.disable();
                    ui.set_opacity(1.);
                }
                let width = match self.action {
                    Action::Clone | Action::DeleteFile | Action::Discard => 494_f32,
                    Action::Push
                    | Action::Fetch
                    | Action::Pull
                    | Action::Checkout
                    | Action::GetBranch => 464.,
                    _ => 420.,
                };
                ui.set_width(width.min((screen.width() - 72.).max(235.)));
                modal_style(ui);
                ui.horizontal(|ui| {
                    header_icon(ui, self.action);
                    ui.label(RichText::new(label).strong().size(18.));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if dialog_close_button(ui) {
                            self.closed = true;
                        }
                    });
                });
                ui.add_space(3.);
                egui::ScrollArea::vertical()
                    .max_height(
                        (screen.height()
                            - if self.action == Action::Clone && !self.error.is_empty() {
                                268.
                            } else {
                                208.
                            })
                        .max(90.),
                    )
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if checking {
                            ui.disable();
                        }
                        self.form(ui);
                        if self.action != Action::Clone && !self.error.is_empty() {
                            ui.colored_label(ui.visuals().error_fg_color, &self.error);
                        }
                    });
                if self.action == Action::Clone && !self.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.error);
                    if self.destination.existing.is_some()
                        && ui.link("Open existing repository").clicked()
                    {
                        self.destination.open = self.destination.existing.take();
                        self.closed = true;
                    }
                }
                ui.add_space(5.);
                ui.separator();
                ui.add_space(2.);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let matching = self.action == Action::Pull && self.choice == 3;
                    let enabled = !checking && !missing_remote && (!matching || self.flags[1]);
                    let (base, hover_ring) = if self.destructive() {
                        (
                            Color32::from_rgb(185, 48, 54),
                            Color32::from_rgb(220, 74, 80),
                        )
                    } else {
                        (
                            Color32::from_rgb(21, 102, 192),
                            Color32::from_rgb(35, 124, 224),
                        )
                    };
                    let button = egui::Button::new(
                        RichText::new(if let Some(files) = &self.cleanup {
                            files.verb()
                        } else if matches!(
                            self.action,
                            Action::StashDrop | Action::DeleteBranch | Action::DeleteTag
                        ) {
                            "Delete"
                        } else if matching {
                            "Match remote"
                        } else if self.action == Action::GetBranch {
                            "Fetch & switch"
                        } else {
                            label
                        })
                        .strong()
                        .color(Color32::WHITE),
                    )
                    .fill(base)
                    .stroke(Stroke::NONE)
                    .corner_radius(6)
                    .min_size(vec2(92., 32.));
                    let primary_resp = ui
                        .add_enabled(enabled, button)
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if enabled && (primary_resp.hovered() || primary_resp.has_focus()) {
                        ui.painter().rect_stroke(
                            primary_resp.rect.expand(1.5),
                            7,
                            Stroke::new(1.5_f32, hover_ring.gamma_multiply(0.75)),
                            egui::StrokeKind::Outside,
                        );
                    }
                    submit = primary_resp.clicked();
                    if checking {
                        ui.spinner();
                    }
                    let cancel_resp = ui
                        .add(
                            egui::Button::new("Cancel")
                                .min_size(vec2(88., 32.))
                                .corner_radius(6),
                        )
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    if cancel_resp.clicked() {
                        self.closed = true;
                    }
                    if self.confirmation() && ui.available_width() > 148. {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new("Enter to confirm  ·  Esc to cancel")
                                    .size(11.)
                                    .weak(),
                            );
                        });
                    }
                });
                if !sizing && !click_while_moving {
                    focus = false;
                }
            });
        self.focus = focus;
        if !self.refs.handled
            && ((!popup_open && escape) || (!click_while_moving && modal.should_close()))
        {
            self.closed = true;
        }
        if !first
            && modal.is_top_modal
            && !popup_open
            && !egui::Popup::is_any_open(ctx)
            && (!self.destructive() || self.confirmation())
            && !missing_remote
            && !self.refs.handled
            && !self.destination.consumed_enter
            && enter
        {
            submit = true;
        }
        let mut job = None;
        if checking && !self.closed {
            if let Some(result) = self.destination.poll() {
                match result {
                    Ok(value) => {
                        self.closed = true;
                        job = Some(value)
                    }
                    Err(problem) => {
                        self.error = problem.message;
                        self.destination.existing = problem.existing;
                        self.destination.focus_folder = true;
                        ctx.request_repaint();
                    }
                }
            }
        } else if submit && !self.closed {
            match self.build() {
                Ok(value) if self.action == Action::Clone => {
                    self.error.clear();
                    self.destination.existing = None;
                    self.destination.start(ctx, value);
                    ctx.request_repaint();
                }
                Ok(value) => {
                    self.closed = true;
                    job = Some(value);
                }
                Err(error) => {
                    self.error = error;
                    if self.action == Action::Clone && !self.name.trim().is_empty() {
                        self.destination.focus_folder = true;
                    } else {
                        self.focus = true;
                    }
                    ctx.request_repaint();
                }
            }
        }
        if sizing {
            ctx.request_repaint();
            return job;
        }
        paint_modal(
            ctx,
            modal.response.rect,
            anchor,
            progress,
            owner,
            time,
            t,
            motion,
            self.closed,
            job.is_some(),
            layer,
            scrim,
        );

        job
    }

    fn confirmation(&self) -> bool {
        matches!(
            self.action,
            Action::DeleteFile
                | Action::Discard
                | Action::StashDrop
                | Action::DeleteTag
                | Action::DeleteBranch
        )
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
            || (self.action == Pull && self.choice == 3)
            || (matches!(self.action, Push | Fetch) && self.flags[2])
    }

    fn remote_branch_link(&mut self, ui: &mut Ui) {
        if !self.remotes.is_empty()
            && ui
                .link("Get remote branch…")
                .on_hover_text("Fetch a branch from the remote and switch to it")
                .clicked()
        {
            self.request_remote_branch = Some(
                if self.action == Action::Fetch && !self.flags[3] && !self.target.trim().is_empty()
                {
                    format!("{}/{}", self.remote, self.target.trim())
                } else {
                    self.remote.clone()
                },
            );
            self.closed = true;
        }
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

    fn form(&mut self, ui: &mut Ui) {
        use Action::*;
        let op = self.action;
        match op {
            Clone => self.clone_form(ui),
            Init => {
                path_field(
                    ui,
                    "Destination folder",
                    &mut self.target,
                    op,
                    &mut self.focus,
                );
                field(ui, "Initial branch", &mut self.name, &mut self.focus);
            }
            Fetch | Pull | Push | GetBranch => {
                self.network_form(ui);
                if matches!(op, Fetch | Pull) {
                    self.remote_branch_link(ui);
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
                self.revision_field(ui, "Start at");
                if tag {
                    field(ui, "Annotation (optional)", &mut self.note, &mut self.focus);
                } else {
                    ui.checkbox(&mut self.flags[0], "Check out new branch");
                    if self.flags[0] && self.dirty_changes > 0 {
                        ui.checkbox(
                            &mut self.flags[1],
                            "Stash and restore local changes after switching",
                        );
                    }
                    self.remote_branch_link(ui);
                }
            }
            Checkout => {
                self.revision_field(ui, "Branch or revision");
                let target = self.target.trim();
                if !target.is_empty() {
                    let short = if matches!(target.len(), 40 | 64)
                        && target.bytes().all(|b| b.is_ascii_hexdigit())
                    {
                        &target[..target.len().min(8)]
                    } else {
                        target
                    };
                    let summary = if self.flags[0] {
                        format!("Checkout detached HEAD at {short}")
                    } else {
                        format!("Checkout {short}")
                    };
                    let dark = ui.visuals().dark_mode;
                    let fill = if dark {
                        Color32::from_rgb(30, 52, 78)
                    } else {
                        Color32::from_rgb(232, 243, 254)
                    };
                    egui::Frame::NONE
                        .fill(fill)
                        .corner_radius(6)
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.colored_label(ui.visuals().hyperlink_color, summary);
                        });
                }
                if self.dirty_changes > 0 {
                    warning(
                        ui,
                        &format!(
                            "Working tree has {} uncommitted change(s). Stash automatically to avoid checkout conflicts.",
                            self.dirty_changes
                        ),
                    );
                }
                ui.checkbox(&mut self.flags[0], "Detach HEAD at this revision");
                ui.checkbox(
                    &mut self.flags[1],
                    "Stash and restore local changes automatically",
                );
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
                self.revision_field(
                    ui,
                    if op == Merge {
                        "Merge from"
                    } else {
                        "Rebase onto"
                    },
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
                self.revision_field(ui, "Commit");
                ui.checkbox(&mut self.flags[0], "Stage changes without committing");
                ui.checkbox(&mut self.flags[1], "Merge commit · use first parent");
            }
            Reset => {
                self.revision_field(ui, "Move current branch to");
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
            StashApply | StashPop | StashDrop | StashBranch | StashRename | StashPatch => {
                ui.strong(&self.target);
                if let Some(stash) = &self.stash {
                    ui.label(&stash.subject);
                }
                match op {
                    StashRename => {
                        field(ui, "Stash name", &mut self.name, &mut self.focus);
                        ui.weak("Keeps the same snapshot and moves it to the top of Stashes.");
                    }
                    StashPatch => {
                        path_field(ui, "New patch file", &mut self.name, op, &mut self.focus);
                        ui.weak("Includes binary and untracked files saved in this stash.");
                    }
                    StashDrop => warning(ui, "This permanently removes the selected stash."),
                    StashBranch => field(ui, "New branch name", &mut self.name, &mut self.focus),
                    _ => {
                        ui.checkbox(&mut self.flags[0], "Restore the staged state");
                    }
                }
            }
            Discard | DeleteFile => {
                if let Some(files) = &self.cleanup {
                    files.show(ui)
                }
            }
            Ours | Theirs => {
                ui.strong(&self.target);
                warning(
                    ui,
                    "Replace the working file with this side and mark it resolved. During a rebase, ours is the base branch.",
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
                self.revision_field(ui, "Start at");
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
                self.revision_field(ui, "Revision");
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

fn modal_style(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = vec2(9., 7.);
    ui.spacing_mut().button_padding = vec2(11., 5.);
    ui.spacing_mut().interact_size.y = 29.;
    ui.style_mut().spacing.window_margin = egui::Margin::same(10);
    let dark = ui.visuals().dark_mode;
    let visuals = ui.visuals_mut();
    let line = if dark {
        Color32::from_rgb(71, 83, 103)
    } else {
        Color32::from_rgb(191, 204, 222)
    };
    visuals.hyperlink_color = if dark {
        Color32::from_rgb(128, 192, 255)
    } else {
        Color32::from_rgb(16, 88, 164)
    };
    visuals.weak_text_color = Some(if dark {
        Color32::from_rgb(181, 194, 214)
    } else {
        Color32::from_rgb(83, 100, 121)
    });
    visuals.widgets.inactive.bg_stroke = Stroke::new(1_f32, line);
    visuals.widgets.inactive.weak_bg_fill = if dark {
        Color32::from_rgb(49, 57, 70)
    } else {
        Color32::from_rgb(248, 250, 253)
    };

    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, line);
    visuals.selection.bg_fill = if dark {
        Color32::from_rgb(43, 78, 117)
    } else {
        Color32::from_rgb(203, 226, 253)
    };

    ui.visuals_mut().widgets.inactive.corner_radius = 5.into();
    ui.visuals_mut().widgets.active.corner_radius = 5.into();
    ui.visuals_mut().widgets.hovered.corner_radius = 5.into();
}
fn modal_frame(ctx: &Context) -> egui::Frame {
    let style = ctx.style();
    let mut frame = egui::Frame::popup(&style).inner_margin(20).corner_radius(5);
    if style.visuals.dark_mode {
        frame.shadow = egui::epaint::Shadow {
            offset: [0, 7],
            blur: 26,
            spread: 1,
            color: Color32::from_black_alpha(110),
        };
        frame.stroke = Stroke::new(1_f32, Color32::from_rgb(88, 101, 122));
    }
    frame
}
#[allow(clippy::too_many_arguments)]
fn paint_modal(
    ctx: &Context,
    card: Rect,
    anchor: Rect,
    progress: Rect,
    owner: usize,
    time: f64,
    t: f32,
    motion: bool,
    closed: bool,
    submitted: bool,
    layer: LayerId,
    scrim: ShapeIdx,
) {
    let painter = ctx.layer_painter(layer);
    let screen = ctx.content_rect();
    let pose = Pose::opening(card, anchor, t);
    painter.set(
        scrim,
        Shape::rect_filled(screen, 0, veil(ctx.style().visuals.dark_mode, pose.scrim)),
    );
    if motion && (closed || t < 1.) {
        let exit = ctx.graphics_mut(|layers| {
            let list = layers.entry(layer);
            let begin = scrim.0 + 1;
            let snapshot = closed.then(|| {
                Arc::new(Exit {
                    owner,
                    start: time,
                    from: pose,
                    card,
                    submitted,
                    target: if submitted { progress } else { anchor },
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
}

impl Dialog {
    /// Settings, accounts, confirmations and the conflict editor share the Git
    /// dialog frame and motion. Do not dismiss editors on backdrop clicks.
    pub fn overlay(
        ctx: &Context,
        title: &'static str,
        width: f32,
        dismiss: bool,
        body: impl FnOnce(&mut Ui) -> bool,
    ) -> bool {
        Self::overlay_inner(ctx, Some(title), width, dismiss, body)
    }

    /// A search-first popup with the same backdrop, motion and dismissal as other dialogs.
    pub fn command_palette(ctx: &Context, width: f32, body: impl FnOnce(&mut Ui) -> bool) -> bool {
        Self::overlay_inner(ctx, None, width, true, body)
    }

    fn overlay_inner(
        ctx: &Context,
        title: Option<&'static str>,
        width: f32,
        dismiss: bool,
        body: impl FnOnce(&mut Ui) -> bool,
    ) -> bool {
        let id = Id::new(("redgit_overlay", title.unwrap_or("Quick Launch")));
        let time = now(ctx);
        let motion = ctx.style().animation_time > 0.;
        let started = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id.with("entered"), || time));
        let t = if motion {
            phase(time - started, OPEN_SECONDS)
        } else {
            1.
        };
        let area = egui::Modal::default_area(id)
            .default_size(vec2(500., ctx.content_rect().height() - 34.))
            .fade_in(false);
        let layer = area.layer();
        let scrim = ctx.layer_painter(layer).add(Shape::Noop);
        let mut sizing = false;
        let moving = t < 0.78 && ctx.input(|i| i.pointer.any_down() || i.pointer.any_released());
        let frame = modal_frame(ctx).inner_margin(if title.is_some() { 20 } else { 10 });
        let response = egui::Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                sizing = ui.is_sizing_pass();
                if moving && !sizing {
                    ui.disable();
                    ui.set_opacity(1.);
                }
                modal_style(ui);
                ui.set_width(width.min((ctx.content_rect().width() - 64.).max(230.)));
                let mut close = false;
                if let Some(title) = title {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).size(18.).strong());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = dialog_close_button(ui);
                        });
                    });
                    ui.add_space(3.);
                }
                let done = body(ui);
                close || done
            });
        let closed = response.inner || (dismiss && !moving && response.should_close());
        if closed {
            ctx.data_mut(|d| d.remove::<f64>(id.with("entered")));
        }
        if sizing {
            ctx.request_repaint()
        } else {
            paint_modal(
                ctx,
                response.response.rect,
                Rect::NOTHING,
                Rect::NOTHING,
                0,
                time,
                t,
                motion,
                closed,
                false,
                layer,
                scrim,
            );
        }
        closed
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;
    use egui::{Event, FullOutput, Key, Modifiers, RawInput, pos2};

    #[test]
    fn modal_backdrop_preserves_light_theme_and_lifts_dark_theme() {
        assert_eq!(veil(false, 1.), Color32::from_black_alpha(52));
        assert_eq!(veil(true, 0.), Color32::TRANSPARENT);
        let dark = veil(true, 1.);
        assert!(dark.r() > 0 && dark.b() > dark.r());
        assert!(dark.a() > veil(false, 1.).a() && dark.a() < 180);
        let ctx = Context::default();
        for theme in [egui::Theme::Dark, egui::Theme::Light] {
            ctx.set_theme(theme);
            let frame = modal_frame(&ctx);
            assert_eq!(frame.fill, ctx.style().visuals.window_fill());
            if theme == egui::Theme::Dark {
                assert!(frame.shadow.blur >= 20);
            } else {
                assert_eq!(frame.shadow, ctx.style().visuals.popup_shadow);
            }
        }
    }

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
        let moving = footer(&open(&ctx, &mut d, 0.05, true, None).0, "Cancel");
        let stable = footer(
            &open(&ctx, &mut d, OPEN_SECONDS + 0.02, true, None).0,
            "Cancel",
        );
        assert!(moving.x > dock().center().x && moving.x < stable.x && moving.y < stable.y);
        let submitted = OPEN_SECONDS + 0.04;
        let (last, job) = open(&ctx, &mut d, submitted, true, Some(key(Key::Enter)));
        assert_eq!(job.unwrap().title, "Pull");
        assert!(d.closed && exiting(&ctx));
        assert!((footer(&last, "Pull").y - stable.y).abs() <= 1.);
        assert!(
            open(&ctx, &mut d, submitted + 0.01, true, Some(key(Key::Enter)))
                .1
                .is_none()
        );
        let mid = footer(&exit(&ctx, submitted + SUBMIT_SECONDS * 0.5, 4), "Cancel");
        assert!(mid.y < stable.y && mid.y > progress().center().y);
        let end = footer(&exit(&ctx, submitted + SUBMIT_SECONDS - 0.015, 4), "Cancel");
        assert!((end.x - progress().center().x).abs() < 24. && end.y < 100.);
        exit(&ctx, submitted + SUBMIT_SECONDS + 0.001, 4);
        assert!(!exiting(&ctx));
    }

    #[test]
    fn rapid_enter_dispatches_immediately_without_a_visual_jump() {
        let ctx = Context::default();
        let mut d = action(Action::Fetch);
        open(&ctx, &mut d, 0., true, None);
        open(&ctx, &mut d, 0.018, true, None);
        let time = OPEN_SECONDS * 0.32;
        let (live, job) = open(&ctx, &mut d, time, true, Some(key(Key::Enter)));
        assert_eq!(job.unwrap().title, "Fetch");
        assert!(d.closed && exiting(&ctx));
        let copied = exit(&ctx, time, 4);
        assert!(footer(&copied, "Cancel").distance(footer(&live, "Cancel")) < 0.01);
        // Turning off animations also retires a pending paint-only snapshot.
        let _ = ctx.run(input(time + 0.01, vec![]), |ctx| {
            Dialog::paint_exit(ctx, 4, progress(), false);
        });
        assert!(!exiting(&ctx));
    }

    #[test]
    fn travel_is_continuous_when_interrupted_and_settles_before_release() {
        let card = Rect::from_center_size(pos2(640., 360.), vec2(440., 320.));
        for (submitted, duration, target) in [
            (true, SUBMIT_SECONDS, progress()),
            (false, CANCEL_SECONDS, dock()),
        ] {
            let step = 0.0001;
            for at in [0.15, 0.35, 0.75, 1.] {
                let pose = Pose::opening(card, dock(), at);
                let before = Pose::opening(card, dock(), at - (step / OPEN_SECONDS) as f32);
                let start = pose.departure(card, target, submitted, 0., 0.);
                let after = pose.departure(card, target, submitted, step, (step / duration) as f32);
                assert!(start.center.distance(pose.center) < 0.001);
                assert!((start.scale - pose.scale).abs() < 0.0001);
                assert_eq!(start.alpha, pose.alpha);
                assert_eq!(start.scrim, pose.scrim);
                let in_step = pose.center - before.center;
                let out_step = after.center - start.center;
                assert!((in_step - out_step).length() < 0.01);
            }
            let stable = Pose::opening(card, dock(), 1.);
            let final_pose = stable.departure(card, target, submitted, duration, 1.);
            assert!(final_pose.center.distance(target.center()) < 0.001);
            assert_eq!(final_pose.alpha, 0.);
            assert_eq!(final_pose.scrim, 0.);
            let near = stable.departure(
                card,
                target,
                submitted,
                duration - step,
                1. - (step / duration) as f32,
            );
            assert!(near.center.distance(final_pose.center) < 0.01);
            assert!((near.scale - final_pose.scale).abs() < 0.001);
        }
        let near = Pose::opening(card, dock(), 0.99);
        assert!(near.center.distance(card.center()) < 0.01);
        assert!((near.scale - 1.).abs() < 0.001);
        assert_eq!(near.alpha, 1.);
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
        let end = footer(&exit(&ctx, 0.3 + CANCEL_SECONDS - 0.015, 4), "Cancel");
        assert!((end.x - dock().center().x).abs() < 45. && end.y < 115.);
        exit(&ctx, 0.3 + CANCEL_SECONDS - 0.01, 5);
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
    fn button_cannot_be_clicked_through_the_launch_then_accepts_one_press() {
        let ctx = Context::default();
        let mut layout = action(Action::Fetch);
        open(&ctx, &mut layout, 0., false, None);
        let target = footer(&open(&ctx, &mut layout, 0.02, false, None).0, "Fetch");
        let mut d = action(Action::Fetch);
        open(&ctx, &mut d, 0.1, true, None);
        for (t, ready) in [(0.15, false), (0.1 + OPEN_SECONDS + 0.02, true)] {
            open(&ctx, &mut d, t, true, Some(Event::PointerMoved(target)));
            for (delta, pressed) in [(0.01, true), (0.02, false)] {
                let event = Event::PointerButton {
                    pos: target,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let (_, job) = open(&ctx, &mut d, t + delta, true, Some(event));
                assert_eq!(job.is_some(), ready && !pressed);
            }
        }
        assert!(d.closed && exiting(&ctx));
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
    fn enter_confirms_exactly_one_cleanup_escape_cancels() {
        for (tracked, untracked) in [(0, 3), (3, 0), (2, 2)] {
            let files = Cleanup {
                tracked: (0..tracked)
                    .map(|i| format!("folder/file{i}.txt"))
                    .collect(),
                untracked: (0..untracked)
                    .map(|i| format!("new/asset{i}.png"))
                    .collect(),
            };
            for motion in [false, true] {
                let mut d = Dialog::cleanup(files.clone());
                let ctx = Context::default();
                assert!(
                    open(&ctx, &mut d, 0., motion, Some(key(Key::Enter)))
                        .1
                        .is_none()
                );
                let mut release = key(Key::Enter);
                if let Event::Key { pressed, .. } = &mut release {
                    *pressed = false;
                }
                let (frame, _) = open(&ctx, &mut d, 0.3, motion, Some(release));
                let _ = footer(&frame, files.verb());
                let job = open(&ctx, &mut d, 0.4, motion, Some(key(Key::Enter)))
                    .1
                    .unwrap();
                let actual = job.cleanup.unwrap();
                assert_eq!(actual.tracked, files.tracked);
                assert_eq!(actual.untracked, files.untracked);
                assert!(d.closed);
                assert!(
                    open(&ctx, &mut d, 0.5, motion, Some(key(Key::Enter)))
                        .1
                        .is_none()
                );
                let mut cancel = Dialog::cleanup(files.clone());
                open(&ctx, &mut cancel, 0.6, motion, None);
                assert!(
                    open(&ctx, &mut cancel, 0.9, motion, Some(key(Key::Escape)))
                        .1
                        .is_none()
                );
                assert!(cancel.closed);
            }
        }
    }

    #[test]
    fn enter_does_not_bypass_reset_or_invalid_forms() {
        for mut dialog in [action(Action::Branch), {
            let mut d = action(Action::Reset);
            d.choice = 2;
            d
        }] {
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
