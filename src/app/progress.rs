//! Per-tab display state. Percentages are reported by Git for a single phase.
//! Elapsed time and silent periods are measured locally and never treated as progress.
use super::*;

#[derive(Default)]
pub(super) struct Activity {
    title: String,
    context: String,
    started: Option<Instant>,
    output_at: Option<Instant>,
    finished: Option<(Instant, bool)>,
    phase: String,
    percent: Option<u8>,
    transfer: String,
    live_transfer: bool,
    lines: VecDeque<String>,
    expanded: bool,
}

fn elapsed(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub(super) fn phase_info(line: &str) -> (&str, Option<u8>, Option<&str>) {
    let line = line.strip_prefix("remote:").unwrap_or(line).trim();
    let (phase, rest) = line.split_once(':').unwrap_or((line, ""));
    let rest = rest.trim_start();
    let pct = rest
        .split_once('%')
        .map(|(digits, _)| digits.trim())
        .filter(|s| !s.is_empty() && s.len() <= 3 && s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|&n| n <= 100);
    // During pack streaming Git sometimes knows the byte count but not the
    // number of objects. Keep its real transfer rate without inferring a %.
    let transfer = rest.split(", ").map(str::trim).find(|s| {
        s.starts_with(|c: char| c.is_ascii_digit())
            && (s.contains('|') || s.ends_with(" B") || s.ends_with("iB") || s.ends_with("bytes"))
    });
    let phase = if pct.is_some()
        || phase.ends_with(" objects")
        || phase.ends_with(" files")
        || phase.ends_with(" deltas")
        || phase.ends_with(" references")
    {
        phase
    } else if line.starts_with("Cloning into ") {
        "Cloning"
    } else if line.starts_with("Rebasing ") {
        line
    } else if line.starts_with("Updating ") {
        "Updating"
    } else if line.starts_with("Fetching ") {
        "Fetching"
    } else if line.starts_with("From ") {
        "Fetched refs"
    } else if line.starts_with("To ") {
        "Updating refs"
    } else if line.starts_with("Checking out ") {
        "Checking out"
    } else {
        "Running Git"
    };
    (phase, pct, transfer)
}

fn compact_phase(phase: &str) -> &str {
    match phase {
        "Uploading LFS objects" => "LFS upload",
        "Downloading LFS objects" => "LFS download",
        "Resolving deltas" => "Resolving",
        "Checking out files" => "Checkout",
        "Waiting for Git" => "Waiting",
        "Finding sources" => "Finding",
        _ => phase
            .strip_suffix(" objects")
            .or_else(|| phase.strip_suffix(" files"))
            .unwrap_or(phase),
    }
}

// Let the closing dialog reach the toolbar before unfolding the status.
// A quick command can finish during the handoff. Its result then occupies
// the same slot, without ever flashing a progress indicator.
fn ease(t: f32) -> f32 {
    let x = t.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn unfold(age: f32, completed: Option<f32>, motion: bool) -> (f32, f32) {
    let retract = completed.map_or(0., |elapsed| ease((elapsed - 1.50) / 0.42));
    if !motion {
        return if completed.is_some_and(|s| s >= 1.5) {
            (0., 0.)
        } else {
            (1., 1.)
        };
    }
    let spread = ease((age - 0.26) / 0.46);
    let reveal = ease((age - 0.27) / 0.35);
    (spread * (1. - retract), reveal * (1. - retract))
}

impl Activity {
    pub(super) fn network(&self) -> bool {
        matches!(
            self.title.as_str(),
            "Fetch"
                | "Get remote branch"
                | "Pull"
                | "Push"
                | "Match remote"
                | "Clone repository"
                | "Git LFS"
                | "Update submodules"
        )
    }
    pub(super) fn dock(&self, ctx: &Context, idle: Rect, full: Rect, motion: bool) -> (Rect, f32) {
        if self.started.is_none() {
            return (idle, 0.);
        }
        if !self.network() {
            return (full, if self.finished.is_some() { 0. } else { 1. });
        }
        let age = self.started.map_or(0., |t| t.elapsed().as_secs_f32());
        let done = self.finished.map(|(t, _)| t.elapsed().as_secs_f32());
        let (spread, alpha) = unfold(age, done, motion);
        if motion && (age < 0.73 || done.is_some_and(|v| v < 0.23 || (1.49..1.94).contains(&v))) {
            ctx.request_repaint_after(Duration::from_millis(16))
        } else if let Some(t) = done
            && t < 1.5
        {
            ctx.request_repaint_after(Duration::from_secs_f32(1.5 - t))
        }
        // Short operations don't need to expand to the full transfer width.
        let travel = if motion && let Some(after) = done {
            let start = ease((self.duration().as_secs_f32() - 0.26) / 0.46);
            let target = start.max(0.24);
            // Continue smoothly from the current width rather than jumping
            // to full size just as a quick operation completes.
            (start + (target - start) * ease(after / 0.34)) * (1. - ease((after - 1.5) / 0.42))
        } else {
            spread
        };
        let width = idle.width() + (full.width() - idle.width()) * travel;
        (
            Rect::from_center_size(full.center(), vec2(width, full.height())),
            alpha,
        )
    }
    pub(super) fn result_pill(&mut self, ui: &mut Ui, rect: Rect, p: Palette, tab_id: usize) {
        if let Some((ended, ok)) = self.finished {
            let (color, state) = if ok {
                (p.green, "completed")
            } else {
                (p.red, "stopped or failed")
            };
            ui.painter()
                .rect_filled(rect, 13, p.gap.gamma_multiply(0.8));
            let resp = ui
                .interact(rect, Id::new(("git-result", tab_id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                self.expanded = !self.expanded;
            }
            let line = if self.duration() < Duration::from_secs(1) {
                format!("{} {state}", self.title)
            } else {
                format!("{} {state}  ·  {}", self.title, elapsed(self.duration()))
            };
            let fade = if ui.style().animation_time > 0. && self.duration().as_millis() > 400 {
                ease(ended.elapsed().as_secs_f32() / 0.20)
            } else {
                1.
            };
            if fade < 1. {
                let prior = format!("{}  ·  {}", self.title, compact_phase(&self.phase));
                ui.painter()
                    .with_clip_rect(ui.clip_rect().intersect(rect))
                    .text(
                        rect.center() - vec2(0., fade * 3.),
                        Align2::CENTER_CENTER,
                        prior,
                        bold(12.5),
                        p.muted.gamma_multiply(1. - fade),
                    );
            }
            let heading = ui
                .painter()
                .layout_no_wrap(line, bold(12.5), color.gamma_multiply(fade));
            let pos = rect.center() - heading.size() * 0.5 + vec2(0., (1. - fade) * 3.);
            ui.painter()
                .with_clip_rect(ui.clip_rect().intersect(rect.shrink(3.)))
                .galley(pos, heading, color);
        }
    }

    pub(super) fn start(&mut self, title: &str, context: &str) {
        *self = Self {
            title: title.to_owned(),
            context: context.to_owned(),
            started: Some(Instant::now()),
            phase: "Waiting for Git".into(),
            ..Default::default()
        };
    }

    pub(super) fn update(&mut self, chunk: &str) {
        for line in chunk
            .split(['\r', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.output_at = Some(Instant::now());
            let (phase, pct, rate) = phase_info(line);
            self.phase.clear();
            self.phase.push_str(phase);
            self.percent = pct;
            self.live_transfer = rate.is_some();
            if let Some(rate) = rate {
                self.transfer = rate.into();
            }
            if self.lines.back().is_some_and(|s| s == line) {
                continue;
            }
            if self.lines.len() == 24 {
                self.lines.pop_front();
            }
            self.lines.push_back(line.to_owned());
        }
    }

    pub(super) fn committing(&self) -> bool {
        self.title == "Commit" && self.finished.is_none()
    }
    /// Keep background tabs informative without running a permanent frame loop.
    pub(super) fn tab_status(&self, ctx: &Context, compact: bool) -> String {
        let eta = self.duration();
        ctx.request_repaint_after(
            Duration::from_secs(1) - Duration::from_nanos(eta.subsec_nanos() as u64),
        );
        let elapsed = elapsed(eta);
        if compact || self.title.chars().count() > 9 {
            return elapsed;
        }
        if let Some(percent) = self.percent.filter(|&pct| pct < 100) {
            format!("{}  {percent}%", self.title)
        } else {
            format!("{}  {elapsed}", self.title)
        }
    }
    pub(super) fn finish(&mut self, ok: bool) {
        self.finished = Some((Instant::now(), ok));
    }

    fn duration(&self) -> Duration {
        self.started.map_or(Duration::ZERO, |t| {
            self.finished
                .map_or_else(|| t.elapsed(), |(end, _)| end.saturating_duration_since(t))
        })
    }

    pub(super) fn summary(&self) -> String {
        let mut line = String::new();
        if !self.context.is_empty() {
            line.push_str(&self.context);
            line.push_str("  ·  ");
        }
        line.push_str(&elapsed(self.duration()));
        if !self.transfer.is_empty() {
            line.push_str("  ·  ");
            line.push_str(&self.transfer);
        }
        line
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        p: Palette,
        cancel: &Arc<AtomicBool>,
        motion: bool,
        tab_id: usize,
    ) {
        if self.started.is_none() || self.finished.is_some() {
            self.start("Git", "");
        }
        let id = Id::new(("git-activity", tab_id));
        let stopping = cancel.load(Ordering::Acquire);
        let age = self
            .output_at
            .map_or_else(|| self.duration(), |t| t.elapsed());
        let waiting = age.as_secs() >= 4;
        let color = if waiting || stopping { p.gold } else { p.blue };
        let spin = !stopping && (self.percent.is_none() || self.percent == Some(100) || waiting);
        let duration = self.duration();
        let clock = elapsed(duration);
        let phase = if stopping {
            "Stopping"
        } else if waiting && self.percent.is_none() {
            "Waiting for Git"
        } else {
            &self.phase
        };
        let compact = rect.width() < 227.;
        let phase = if compact { compact_phase(phase) } else { phase };
        let percent = self
            .percent
            .filter(|_| !stopping)
            .map(|value| format!("{value}%"))
            .unwrap_or_default();
        let hitbox = Rect::from_min_max(rect.min, pos2(rect.right() - 29., rect.bottom()));
        let response = ui
            .interact(hitbox, id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Button,
                true,
                format!(
                    "{} {}. {phase} {percent}. Elapsed {clock}. Show progress details.",
                    self.title, self.context
                ),
            )
        });
        if response.clicked() {
            self.expanded = !self.expanded;
        }
        let paint = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
        paint.rect_filled(
            rect,
            13,
            if self.expanded {
                p.select
            } else if response.hovered() {
                p.hover
            } else {
                p.gap.gamma_multiply(0.8)
            },
        );
        let stop_rect = box_at(rect.right() - 28., rect.center().y - 13., 26., 26.);
        let stop = ui
            .interact(stop_rect, id.with("stop"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        stop.widget_info(|| {
            WidgetInfo::labeled(WidgetType::Button, !stopping, "Stop Git operation")
        });
        if stop.clicked() {
            cancel.store(true, Ordering::Release);
        }
        if stop.hovered() || stop.has_focus() {
            paint.rect_filled(stop_rect, 4, p.red.gamma_multiply(0.12));
        }
        paint.rect_filled(
            Rect::from_center_size(stop_rect.center(), vec2(10., 10.)),
            2,
            if stopping { p.muted } else { p.red },
        );
        stop.on_hover_text(if stopping {
            "Stopping Git…"
        } else {
            "Stop Git operation"
        });

        // Two lines have independent bounds. Even on a narrow screen the numeric
        // percentage and elapsed clock stay visible, regardless of branch length.
        let left = rect.left() + 8.;
        let right = hitbox.right() - 3.;
        let y = rect.center().y - 9.;
        let bottom = y + 16.5;
        let timer = paint.text(
            pos2(right, y),
            Align2::RIGHT_CENTER,
            &clock,
            FontId::proportional(13.),
            p.muted,
        );
        let mut title_x = left;
        if spin {
            let center = pos2(left + 6., y);
            paint.circle_stroke(center, 5.2, Stroke::new(1.7_f32, p.line));
            let start = if motion {
                duration.as_secs_f32() * 5.5
            } else {
                0.
            };
            paint.add(Shape::line(
                (0..=12)
                    .map(|i| center + Vec2::angled(start + i as f32 * 0.29) * 5.2)
                    .collect(),
                Stroke::new(1.8_f32, color),
            ));
            title_x += 17.;
        }
        let title_box = box_at(title_x, y - 8., timer.left() - title_x - 4., 16.);
        let title = clipped(ui, title_box, &self.title, p.text, true);
        if !self.context.is_empty() && title.right() + 32. < timer.left() {
            clipped(
                ui,
                box_at(
                    title.right() + 7.,
                    y - 8.,
                    timer.left() - title.right() - 12.,
                    16.,
                ),
                &self.context,
                p.muted,
                false,
            );
        }
        let pct_left = if percent.is_empty() {
            right
        } else {
            paint
                .text(
                    pos2(right, bottom),
                    Align2::RIGHT_CENTER,
                    &percent,
                    FontId::proportional(13.),
                    color,
                )
                .left()
                - 4.
        };
        let phase_box = box_at(left, bottom - 8., pct_left - left, 16.);
        let label = clipped(ui, phase_box, phase, color, false);
        if self.live_transfer && !waiting && !stopping && !compact && pct_left - label.right() > 74.
        {
            let rate = self
                .transfer
                .rsplit_once('|')
                .map_or(self.transfer.as_str(), |(_, rate)| rate.trim());
            clipped(
                ui,
                box_at(
                    label.right() + 7.,
                    bottom - 8.,
                    pct_left - label.right() - 9.,
                    16.,
                ),
                rate,
                p.muted,
                false,
            );
        }
        let track = box_at(left, rect.bottom() - 4., right - left, 2.5);
        paint.rect_filled(track, 1, p.line);
        if let Some(pct) = self.percent.filter(|_| !stopping) {
            let value = pct as f32 / 100.;
            let amount = if motion {
                ui.ctx()
                    .animate_value_with_time(id.with((self.started, &self.phase)), value, 0.16)
            } else {
                value
            };
            paint.rect_filled(
                box_at(
                    track.left(),
                    track.top(),
                    track.width() * amount,
                    track.height(),
                ),
                1,
                color,
            );
        }
        let repaint = if spin && motion {
            Duration::from_millis(16)
        } else {
            Duration::from_secs(1) - Duration::from_nanos(duration.subsec_nanos() as u64)
        };
        ui.ctx().request_repaint_after(repaint);
        if response.hovered() && !self.expanded {
            response.on_hover_text(format!(
                "{}  {}\n{}  {}\nClick for progress and recent output",
                self.title, self.context, self.phase, percent
            ));
        }
        self.details(ui, rect, p, Some(cancel), tab_id);
    }

    pub(super) fn completed(&mut self, ui: &mut Ui, rect: Rect, p: Palette, tab_id: usize) {
        self.details(ui, rect, p, None, tab_id);
    }

    fn details(
        &mut self,
        ui: &Ui,
        rect: Rect,
        p: Palette,
        cancel: Option<&Arc<AtomicBool>>,
        tab_id: usize,
    ) {
        if !self.expanded {
            return;
        }
        if !ui.is_enabled() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.expanded = false;
            return;
        }
        let stopping = cancel.is_some_and(|c| c.load(Ordering::Acquire));
        let (status, color) = match self.finished {
            Some((_, true)) => ("Completed", p.green),
            Some((_, false)) if self.lines.back().is_some_and(|s| s.starts_with("Stopped")) => {
                ("Stopped", p.gold)
            }
            Some((_, false)) => ("Failed", p.red),
            None if stopping => ("Stopping", p.gold),
            None => ("Running", p.blue),
        };
        let width = (ui.ctx().content_rect().width() - 48.).clamp(240., 418.);
        let area = Area::new(Id::new(("git-activity-details", tab_id)))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_TOP)
            .fixed_pos(pos2(rect.center().x, rect.bottom() + 5.))
            .movable(false)
            .fade_in(ui.style().animation_time > 0.)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(15)
                    .corner_radius(13)
                    .fill(p.bg)
                    .stroke(Stroke::new(1_f32, p.line))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(6., 6.);
                        ui.horizontal(|ui| {
                            ui.strong(&self.title);
                            ui.colored_label(color, status);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.button("Close").clicked() {
                                    self.expanded = false;
                                }
                                ui.label(elapsed(self.duration()));
                            });
                        });
                        if !self.context.is_empty() {
                            ui.add(
                                Label::new(RichText::new(&self.context).color(p.muted))
                                    .wrap()
                                    .selectable(true),
                            );
                        }
                        if self.finished.is_none() {
                            ui.horizontal(|ui| {
                                ui.label(&self.phase);
                                if let Some(pct) = self.percent {
                                    ui.colored_label(p.blue, format!("{pct}%"));
                                }
                            });
                        }
                        if !self.transfer.is_empty() {
                            ui.label(format!("Last transfer  ·  {}", self.transfer));
                        }
                        if self.finished.is_none() {
                            let age = match self.output_at {
                                Some(at) => format!("Last output {} ago", elapsed(at.elapsed())),
                                None => "Waiting for the first output from Git".into(),
                            };
                            ui.colored_label(p.muted, age);
                        }
                        if !self.lines.is_empty() {
                            ui.separator();
                            ui.strong("Recent output");
                            ScrollArea::vertical()
                                .id_salt(self.started)
                                .max_height(150.)
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &self.lines {
                                        let c = if line.starts_with("fatal:")
                                            || line.starts_with("error:")
                                        {
                                            p.red
                                        } else {
                                            p.muted
                                        };
                                        ui.add(
                                            Label::new(RichText::new(line).color(c).size(13.))
                                                .selectable(true)
                                                .wrap(),
                                        );
                                    }
                                });
                        }
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!self.lines.is_empty(), Button::new("Copy output"))
                                .clicked()
                            {
                                ui.ctx().copy_text(
                                    self.lines
                                        .iter()
                                        .map(String::as_str)
                                        .collect::<Vec<_>>()
                                        .join("\n"),
                                );
                            }
                            if let Some(stop) = cancel {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui
                                        .add_enabled(
                                            !stopping,
                                            Button::new(RichText::new("Stop").color(p.red)),
                                        )
                                        .clicked()
                                    {
                                        stop.store(true, Ordering::Release);
                                    }
                                });
                            }
                        });
                    });
            });
        if area.response.clicked_elsewhere()
            && !ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos))
            })
        {
            self.expanded = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_handoff_has_no_flash_or_jump() {
        assert_eq!(unfold(0., None, true), (0., 0.));
        let mut prev = (0., 0.);
        for i in 0..90 {
            let x = unfold(i as f32 / 100., None, true);
            assert!(x.0 >= prev.0 && x.1 >= prev.1 && x.0 - prev.0 < 0.05 && x.1 - prev.1 < 0.06);
            prev = x;
        }
        assert_eq!(prev, (1., 1.));
        assert_eq!(unfold(3., Some(2.), true), (0., 0.));
        assert_eq!(unfold(0., None, false), (1., 1.));
    }

    #[test]
    fn phase_percentage_is_never_reused_as_total_progress() {
        let mut a = Activity::default();
        a.start("Pull", "origin/main");
        assert!(a.output_at.is_none() && a.percent.is_none());
        a.update("remote: Counting objects:  28% (28/100)\rReceiving objects:  45% (45/100), 12 MiB | 1.3 MiB/s");
        assert_eq!((&*a.phase, a.percent), ("Receiving objects", Some(45)));
        assert_eq!(a.transfer, "12 MiB | 1.3 MiB/s");
        a.update("Receiving objects: 100% (100/100), 25 MiB | 2 MiB/s, done.");
        assert_eq!(a.percent, Some(100));
        assert!(a.finished.is_none());
        a.update("Resolving deltas: 2% (1/50)");
        assert_eq!(a.percent, Some(2));
        assert!(!a.live_transfer);
        assert_eq!(
            phase_info("Receiving objects: 234, 781 KiB | 1.3 MiB/s"),
            ("Receiving objects", None, Some("781 KiB | 1.3 MiB/s"))
        );
        a.update("From https://example.invalid/repo");
        assert_eq!(a.percent, None);
        a.finish(true);
        assert!(a.summary().contains("origin/main"));
        assert!(a.summary().contains("25 MiB | 2 MiB/s"));
        a.start("Push", "origin/topic");
        assert!(a.lines.is_empty() && a.transfer.is_empty() && a.percent.is_none());
        assert_eq!(elapsed(Duration::from_secs(3722)), "1:02:02");
        assert_eq!(phase_info("error: 155%"), ("Running Git", None, None));
        assert_eq!(
            phase_info("remote: test: unrelated 98%"),
            ("Running Git", None, None)
        );
        assert_eq!(
            phase_info("Uploading LFS objects: 94% (32/34), 9 MB | 12 MB/s"),
            ("Uploading LFS objects", Some(94), Some("9 MB | 12 MB/s"))
        );
    }

    fn frame(
        ctx: &Context,
        a: &mut Activity,
        cancel: &Arc<AtomicBool>,
        width: f32,
        events: Vec<Event>,
    ) {
        let input = RawInput {
            screen_rect: Some(box_at(0., 0., 960., 560.)),
            events,
            ..Default::default()
        };
        let frame = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let rect = box_at(300., 55., width, 40.);
                if a.finished.is_none() {
                    a.show(ui, rect, Palette::new(false), cancel, true, 1);
                } else {
                    a.completed(ui, rect, Palette::new(false), 1);
                }
            });
        });
        assert!(
            !ctx.tessellate(frame.shapes, frame.pixels_per_point)
                .is_empty()
        );
    }

    #[test]
    fn compact_center_opens_details_and_stop_requests_cancellation() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let mut a = Activity::default();
        let cancel = Arc::new(AtomicBool::new(false));
        a.start("Fetch", "origin/sample-long-reference-name");
        frame(&ctx, &mut a, &cancel, 165., vec![]);
        a.update("remote: Counting objects: 87% (87/100)");
        let click = |a: &mut Activity, pos: Pos2| {
            frame(&ctx, a, &cancel, 165., vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    &ctx,
                    a,
                    &cancel,
                    165.,
                    vec![Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
            }
            frame(&ctx, a, &cancel, 165., vec![]);
        };
        click(&mut a, pos2(330., 75.));
        assert!(a.expanded);
        assert!(!cancel.load(Ordering::Acquire));
        click(&mut a, pos2(450., 75.));
        assert!(cancel.load(Ordering::Acquire));
        a.update("Stopped. Check the repository.");
        a.finish(false);
        frame(&ctx, &mut a, &cancel, 165., vec![]);
        assert!(a.expanded);
        click(&mut a, pos2(820., 450.));
        assert!(!a.expanded);
    }
}
