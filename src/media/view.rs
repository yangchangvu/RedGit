use super::*;
use egui::{Ui, vec2};
fn time(seconds: f64) -> String {
    let n = seconds as u64;
    format!("{}:{:02}", n / 60, n % 60)
}
impl Media {
    pub fn show(&mut self, ui: &mut Ui) {
        use egui::{Align, Align2, FontId, Layout, Rect, RichText, Sense, UiBuilder, pos2};
        let bounds = ui.available_rect_before_wrap();
        if bounds.height() < 34. || bounds.width() < 100. {
            return;
        }
        let soft = ui.visuals().faint_bg_color;
        let muted = ui.visuals().weak_text_color();
        let accent = ui.visuals().hyperlink_color;
        let head = bounds.with_max_y(bounds.top() + 31.);
        ui.painter().rect_filled(head, 0, soft);
        let mut header = ui.new_child(
            UiBuilder::new()
                .max_rect(head.shrink2(vec2(8., 0.)))
                .layout(Layout::right_to_left(Align::Center)),
        );
        if self.clips.iter().all(Option::is_some) {
            let last = self.side;
            header.selectable_value(&mut self.side, 1, "After");
            header.selectable_value(&mut self.side, 0, "Before");
            if self.side != last {
                self.stop()
            }
        }
        let size = self.clips[self.side].as_ref().unwrap().size;
        let size_label = if size < 1024 * 1024 {
            format!("{:.1} KiB", size as f64 / 1024.)
        } else {
            format!("{:.1} MiB", size as f64 / 1048576.)
        };
        if header.available_width() > 165. {
            header.label(RichText::new(size_label).color(muted).size(12.));
        }
        let name = self.path.rsplit('/').next().unwrap_or(&self.path);
        if header.available_width() > 35. {
            let mut title = ui.new_child(
                UiBuilder::new()
                    .max_rect(header.available_rect_before_wrap())
                    .layout(Layout::left_to_right(Align::Center)),
            );
            title
                .add(egui::Label::new(name).truncate())
                .on_hover_text(&self.path);
        }
        if bounds.height() < 78. {
            return;
        }
        let gif = self.kind == Kind::Gif;
        let limit = if gif { 24 } else { 64 };
        let mut message = if size > limit * 1024 * 1024 {
            Some(format!("Preview limited to {limit} MiB."))
        } else if size == 0 {
            Some("Empty file".into())
        } else {
            None
        };
        let auto = gif || (self.kind == Kind::Video && size <= 16 * 1024 * 1024);
        if message.is_none() && auto && self.player.is_none() {
            let wait = Duration::from_millis(350).saturating_sub(self.opened.elapsed());
            if wait.is_zero() {
                self.start(ui.ctx().clone(), false);
            } else {
                ui.ctx().request_repaint_after(wait);
            }
        }
        let (mut ready, mut playing, mut pos, mut duration) = (false, false, 0., 0.);
        if let Some(player) = &self.player {
            let mut s = player.status.lock().unwrap();
            (ready, playing, pos, duration) = (s.ready, s.playing, s.seconds, s.duration);
            message = s.error.clone();
            if let Some(frame) = s.frame.take() {
                drop(s);
                if let Some(tex) = &mut self.texture {
                    tex.set(frame, egui::TextureOptions::LINEAR)
                } else {
                    self.texture = Some(ui.ctx().load_texture(
                        "Media preview",
                        frame,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
        }
        let controls = message.is_none() && duration >= 0.;
        let canvas = bounds
            .with_min_y(head.bottom())
            .with_max_y(bounds.bottom() - if controls { 38. } else { 0. });
        if canvas.height() > 8. {
            if let Some(text) = message {
                let mut error = ui.new_child(
                    UiBuilder::new()
                        .max_rect(canvas.shrink(6.))
                        .layout(Layout::centered_and_justified(egui::Direction::TopDown)),
                );
                error.add(egui::Label::new(RichText::new(text).color(muted)).wrap());
            } else if let Some(tex) = &self.texture {
                let size = tex.size_vec2();
                let target = Rect::from_center_size(
                    canvas.center(),
                    size * (canvas.size() / size).min_elem().min(1.),
                );
                ui.painter().image(
                    tex.id(),
                    target,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    egui::Color32::WHITE,
                );
            } else {
                let label = if self.player.is_some() && !ready {
                    "Loading preview…"
                } else if self.kind == Kind::Audio {
                    "Audio"
                } else if gif {
                    "GIF"
                } else {
                    "Video"
                };
                let mid = canvas.center();
                if self.kind == Kind::Audio && canvas.height() > 85. {
                    for (i, height) in [9., 18., 29., 14., 36., 22., 11.].iter().enumerate() {
                        let bar = Rect::from_center_size(
                            mid + vec2((i as f32 - 3.) * 6., -10.),
                            vec2(3., *height),
                        );
                        ui.painter().rect_filled(bar, 2, accent);
                    }
                    ui.painter().text(
                        mid + vec2(0., 24.),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.),
                        muted,
                    );
                } else {
                    ui.painter().text(
                        mid,
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(13.),
                        muted,
                    );
                }
            }
        }
        if !controls {
            return;
        }
        let footer = bounds.with_min_y(canvas.bottom());
        ui.painter().rect_filled(footer, 0, soft);
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(footer.shrink2(vec2(8., 0.)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        let button =
            egui::Button::new(RichText::new(if playing { "Pause" } else { "Play" }).color(
                if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(10, 32, 54)
                } else {
                    egui::Color32::WHITE
                },
            ))
            .fill(accent)
            .min_size(vec2(60., 25.));
        if bar
            .add_enabled(self.player.is_none() || ready, button)
            .clicked()
        {
            if let Some(player) = &self.player {
                let _ = player.control.send(Control::Play(!playing));
            } else {
                self.start(ui.ctx().clone(), true);
            }
        }
        if gif {
            bar.weak("GIF");
            return;
        }
        let wide = bar.available_width() > 224.;
        let room = bar.available_width() - if wide { 176. } else { 74. };
        if room > 26. {
            let (r, resp) = bar.allocate_exact_size(vec2(room, 24.), Sense::click_and_drag());
            let track = Rect::from_center_size(r.center(), vec2(r.width(), 4.));
            bar.painter()
                .rect_filled(track, 2, ui.visuals().widgets.inactive.bg_stroke.color);
            if duration > 0. {
                let x = egui::lerp(r.x_range(), (pos / duration).clamp(0., 1.) as f32);
                bar.painter().rect_filled(track.with_max_x(x), 2, accent);
                bar.painter()
                    .circle_filled(pos2(x, r.center().y), 4., accent);
                if (resp.clicked() || resp.dragged())
                    && let Some(point) = resp.interact_pointer_pos()
                    && let Some(player) = &self.player
                {
                    let _ = player.control.send(Control::Seek(
                        duration * egui::remap_clamp(point.x, r.x_range(), 0.0..=1.) as f64,
                    ));
                }
            }
        }
        if wide {
            bar.label(
                RichText::new(format!("{} / {}", time(pos), time(duration)))
                    .size(12.)
                    .color(muted),
            );
        }
        if bar.available_width() > 56.
            && bar
                .selectable_label(self.muted, if self.muted { "Unmute" } else { "Mute" })
                .clicked()
        {
            self.muted = !self.muted;
            if let Some(player) = &self.player {
                let _ = player.control.send(Control::Mute(self.muted));
            }
        }
    }
}
