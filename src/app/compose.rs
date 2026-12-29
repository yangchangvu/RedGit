use super::*;

const TITLE_HEIGHT: f32 = 37.;
const OUTER_SPACE: f32 = 54.;
const BODY_INSET: f32 = 4.;
const BODY_MARGIN: i8 = 2;
const BODY_FONT: f32 = 13.;

pub(super) fn minimum_height(ui: &Ui) -> f32 {
    let line = ui.fonts_mut(|fonts| fonts.row_height(&FontId::proportional(BODY_FONT)));
    (OUTER_SPACE + TITLE_HEIGHT + 2. * (BODY_INSET + f32::from(BODY_MARGIN)) + 2.5 * line)
        .ceil()
        .max(150.)
}

/// The title and body are kept per tab. Never edit the message passed to a
/// currently running Git job, or implicitly replace one draft with another.
impl Tab {
    pub(super) fn commit_text(&self) -> String {
        let title = self.message.trim();
        let body = self.description.trim_end();
        if body.is_empty() {
            title.to_owned()
        } else {
            format!("{title}\n\n{body}")
        }
    }

    pub(super) fn compose(&mut self, ui: &mut Ui, rect: Rect, p: Palette, cmds: &mut Vec<Cmd>) {
        surface(ui, rect, p.bg, "commit_box", |ui| {
            let input = box_at(
                rect.left() + 10.,
                rect.top() + 9.,
                rect.width() - 20.,
                rect.height() - OUTER_SPACE,
            );
            let title = box_at(input.left(), input.top(), input.width(), TITLE_HEIGHT);
            let body = box_at(
                input.left() + 9.,
                title.bottom() + BODY_INSET,
                input.width() - 17.,
                input.bottom() - title.bottom() - 2. * BODY_INSET,
            );
            let title_id = ui.make_persistent_id("title");
            let body_id = ui.make_persistent_id("description");
            let focused = ui.memory(|m| m.has_focus(title_id) || m.has_focus(body_id));
            let emphasis = ui
                .ctx()
                .animate_bool(title_id.with("focus"), focused || self.focus_message);
            let dark = ui.visuals().dark_mode;
            let field = if dark { p.input } else { p.soft };
            let stroke = if dark { rgb(0x465165) } else { rgb(0xc9d5e4) };
            let hint = p.muted;
            let ink = if dark { rgb(0xdce6f7) } else { rgb(0x304866) };
            ui.painter().rect_filled(input, 5, field);
            ui.painter().rect_filled(
                title,
                CornerRadius {
                    nw: 5,
                    ne: 5,
                    sw: 0,
                    se: 0,
                },
                p.bg,
            );
            ui.painter()
                .hline(input.x_range(), title.bottom(), (1., p.line));
            ui.painter().rect_stroke(
                input,
                5,
                (
                    if focused { 1.5 } else { 1. },
                    stroke.lerp_to_gamma(p.blue, emphasis),
                ),
                StrokeKind::Inside,
            );
            let title_area = box_at(
                title.left() + 10.,
                title.top() + 2.,
                title.width() - 92.,
                title.height() - 4.,
            );
            let committing = self.busy() && self.activity.committing();
            let focus_title = std::mem::take(&mut self.focus_message);
            if focus_title {
                ui.memory_mut(|m| m.request_focus(title_id));
            }
            // Preserve multi-line paste. TextEdit::singleline normally replaces
            // newlines with spaces, which loses the Git subject/body boundary.
            if ui.is_enabled() && !committing && ui.memory(|m| m.has_focus(title_id)) {
                ui.input_mut(|i| {
                    for event in &mut i.events {
                        if let Event::Paste(s) = event
                            && let Some((a, b)) = s.split_once('\n')
                        {
                            let continuation =
                                b.trim_start_matches(['\r', '\n']).replace("\r\n", "\n");
                            if !continuation.trim().is_empty() {
                                if !self.description.is_empty() {
                                    self.description.push('\n');
                                }
                                self.description.push_str(&continuation);
                            }
                            *s = a.trim_end_matches('\r').to_string();
                        }
                    }
                });
            }
            let edit = ui.put(
                title_area,
                TextEdit::singleline(&mut self.message)
                    .id(title_id)
                    .interactive(!committing)
                    .frame(false)
                    .desired_width(title_area.width())
                    .min_size(title_area.size())
                    .vertical_align(Align::Center)
                    .margin(Margin::ZERO)
                    .hint_text(RichText::new("Commit title").font(bold(15.)).color(ink))
                    .font(bold(15.))
                    .text_color(p.text),
            );
            if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.is_none())
            {
                ui.memory_mut(|m| m.request_focus(body_id));
            }
            let len = self.message.chars().count();
            let count = if len > 72 { p.gold } else { p.muted };
            let counter = box_at(
                title.right() - 80.,
                title.top() + 3.,
                71.,
                title.height() - 6.,
            );
            text(
                ui,
                counter.right_center(),
                Align2::RIGHT_CENTER,
                &format!("{len} / 72"),
                12.,
                count,
            );
            ui.interact(counter, title_id.with("count"), Sense::hover())
                .on_hover_text(
                    "Recommended maximum for a commit title. Longer titles are allowed.",
                );
            surface(ui, body, Color32::TRANSPARENT, "body_clip", |ui| {
                ui.spacing_mut().scroll.bar_width = 5.;
                ScrollArea::vertical()
                    .id_salt("draft_scroll")
                    .min_scrolled_height(body.height())
                    .max_height(body.height())
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let w = ui.available_width();
                        ui.add(
                            TextEdit::multiline(&mut self.description)
                                .id(body_id)
                                .interactive(!committing)
                                .desired_width(w)
                                .desired_rows(2)
                                .min_size(vec2(w, body.height()))
                                .margin(Margin::symmetric(1, BODY_MARGIN))
                                .frame(false)
                                .font(FontId::proportional(BODY_FONT))
                                .hint_text(RichText::new("Description (optional)").color(hint)),
                        );
                    });
            });
            let row = box_at(input.left(), input.bottom() + 7., input.width(), 30.);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            child.spacing_mut().item_spacing.x = 8.;
            let enabled = !self.busy()
                && (!self.message.trim().is_empty()
                    || self.amend && self.description.trim().is_empty());
            let primary = if enabled {
                p.blue
            } else if dark {
                rgb(0x2e4b70)
            } else {
                rgb(0xdbe7f6)
            };
            let label = if !enabled {
                if dark { rgb(0xb7c9df) } else { rgb(0x466385) }
            } else if dark {
                rgb(0x0d2642)
            } else {
                Color32::WHITE
            };
            let button = |title: &str, color, fill, border, w| {
                Button::new(RichText::new(title).color(color).font(bold(12.5)))
                    .fill(fill)
                    .stroke(Stroke::new(1_f32, border))
                    .corner_radius(5)
                    .min_size(vec2(w, 28.))
            };
            child.visuals_mut().disabled_alpha = 1.;
            if row.width() >= 304.
                && child
                    .add_enabled(
                        enabled,
                        button(
                            "Commit & Push",
                            if enabled { p.blue } else { p.muted },
                            p.soft,
                            p.line,
                            115.,
                        ),
                    )
                    .on_hover_text("Commit, then review the push  ·  Ctrl+Shift+Enter")
                    .clicked()
            {
                cmds.push(Cmd::Commit(true))
            }
            if child
                .add_enabled(enabled, button("Commit", label, primary, primary, 80.))
                .on_hover_text("Commit staged changes  ·  Ctrl+Enter")
                .clicked()
            {
                cmds.push(Cmd::Commit(false))
            }
            child.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_enabled(!self.busy(), Checkbox::new(&mut self.amend, "Amend"))
                    .on_hover_text("Replace the most recent commit");
                if row.width() > 411. {
                    ui.add_space(2.);
                    let staged = format!("{} staged", self.staged_count);
                    ui.label(
                        RichText::new(staged)
                            .size(12.)
                            .color(if self.hidden_staged { p.gold } else { p.muted }),
                    );
                }
                if row.width() > 545. && focused {
                    ui.label(
                        RichText::new("·   Ctrl+Enter to commit")
                            .size(11.5)
                            .color(p.muted),
                    );
                }
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn description_reserves_two_and_a_half_lines_at_each_scale() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        for scale in [1., 1.25, 1.5, 2.] {
            let mut input = RawInput::default();
            input
                .viewports
                .get_mut(&ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let line =
                        ui.fonts_mut(|fonts| fonts.row_height(&FontId::proportional(BODY_FONT)));
                    let space = minimum_height(ui)
                        - OUTER_SPACE
                        - TITLE_HEIGHT
                        - 2. * (BODY_INSET + f32::from(BODY_MARGIN));
                    assert!(space >= 2.5 * line);
                });
            });
        }
    }
    #[test]
    fn subject_body_and_vietnamese_paste() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let mut tab = Tab {
            focus_message: true,
            ..Default::default()
        };
        let mut cmds = vec![];
        for events in [
            vec![],
            vec![],
            vec![Event::Paste(
                "Sửa lỗi hiển thị Đặng\r\n\r\nGiữ nguyên tiếng Việt.".into(),
            )],
        ] {
            let input = RawInput {
                events,
                screen_rect: Some(box_at(0., 0., 610., 150.)),
                ..Default::default()
            };
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    tab.compose(ui, ui.max_rect(), Palette::new(false), &mut cmds)
                });
            });
        }
        assert_eq!(tab.message, "Sửa lỗi hiển thị Đặng");
        assert_eq!(
            tab.commit_text(),
            "Sửa lỗi hiển thị Đặng\n\nGiữ nguyên tiếng Việt."
        );
        tab.description.clear();
        assert_eq!(tab.commit_text(), tab.message);
    }
}
