use super::*;

pub(super) fn action_menu(ui: &mut Ui, cmds: &mut Vec<Cmd>, items: &[Action], target: &str) {
    for action in items {
        if ui.button(action.label()).clicked() {
            ui.close();
            cmds.push(Cmd::Action(*action, target.into()))
        }
    }
}

const COMMIT_ROW: f32 = 24.;

// Keep the header aligned with the solid track reserved by the list.
fn history_scroll_style() -> egui::style::ScrollStyle {
    egui::style::ScrollStyle {
        bar_width: 8.,
        bar_inner_margin: 2.,
        bar_outer_margin: 3.,
        handle_min_length: 34.,
        ..egui::style::ScrollStyle::solid()
    }
}

fn history_scroll(ui: &mut Ui, p: Palette) -> ScrollArea {
    ui.spacing_mut().scroll = history_scroll_style();
    let visuals = ui.visuals_mut();
    visuals.extreme_bg_color = p.gap;
    visuals.widgets.inactive.bg_fill = p.muted.lerp_to_gamma(p.bg, 0.28);
    visuals.widgets.hovered.bg_fill = p.muted;
    visuals.widgets.active.bg_fill = p.blue;
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.corner_radius = 4.into();
    }
    ScrollArea::vertical()
        .scroll_bar_visibility(scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .auto_shrink([false, false])
}

// Fixed-height items wrap as units, with the type aligned to one row
// instead of relying on different link, label and monospace widget baselines.
fn metadata_row(ui: &mut Ui, parents: &[String], refs: &str, p: Palette) -> Option<String> {
    let mut jump = None;
    let max_width = ui.available_width().max(1.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6., 4.);
        ui.spacing_mut().interact_size.y = 22.;
        let item = |ui: &mut Ui, value: &str, chip: bool, link: bool| {
            let color = if link {
                p.blue
            } else if chip {
                p.text
            } else {
                p.muted
            };
            let mut job = egui::text::LayoutJob::simple_singleline(
                value.into(),
                if link {
                    FontId::monospace(12.5)
                } else {
                    FontId::proportional(12.)
                },
                color,
            );
            let pad = if chip || link { 7. } else { 0. };
            job.wrap.max_width = (max_width - pad * 2.).clamp(1., 222.);
            job.wrap.max_rows = 1;
            job.wrap.break_anywhere = true;
            let g = ui.painter().layout_job(job);
            let (r, resp) = ui.allocate_exact_size(
                vec2(g.size().x.ceil() + 2. * pad, 22.),
                if link { Sense::click() } else { Sense::hover() },
            );
            if chip || link {
                ui.painter().rect_filled(
                    r.shrink2(vec2(0., 1.)),
                    4,
                    if link { p.soft } else { p.select },
                );
            }
            if link && resp.hovered() {
                ui.painter()
                    .hline(r.x_range(), r.bottom() - 2., (1., color));
            }
            let elided = g.elided;
            ui.painter().galley(r.center() - g.size() * 0.5, g, color);
            if elided {
                resp.on_hover_text(value)
            } else {
                resp
            }
        };
        if !parents.is_empty() {
            item(
                ui,
                if parents.len() == 1 {
                    "Parent"
                } else {
                    "Parents"
                },
                false,
                false,
            );
            for sha in parents {
                if item(ui, &sha[..sha.len().min(10)], false, true)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(sha)
                    .clicked()
                {
                    jump = Some(sha.clone())
                }
            }
        }
        for label in refs.split(", ").filter(|v| !v.is_empty()) {
            item(ui, label.trim_start_matches("HEAD -> "), true, false);
        }
    });
    jump
}

// Keep the author and timestamp in different columns. Use a third line when
// the details are docked in a narrow pane, rather than covering the email.
fn commit_person(ui: &mut Ui, role: &str, name: &str, email: &str, date: &str, p: Palette) {
    let narrow = ui.available_width() < 340.;
    let (row, response) = ui.allocate_exact_size(
        vec2(ui.available_width(), if narrow { 59. } else { 42. }),
        Sense::click(),
    );
    let name_left = row.left() + 44.;
    avatar(
        ui,
        pos2(row.left() + 17., row.top() + 20.),
        name,
        email,
        16.,
    );
    let stamp = if role.is_empty() {
        date.to_owned()
    } else {
        format!("{role}  ·  {date}")
    };
    let mut name_right = row.right();
    if narrow {
        clipped(
            ui,
            box_at(name_left, row.top() + 39., row.right() - name_left, 19.),
            &stamp,
            p.muted,
            false,
        );
    } else {
        let right = pos2(row.right() - 4., row.top() + 11.);
        let clock = ui.painter().text(
            right,
            Align2::RIGHT_CENTER,
            &stamp,
            FontId::proportional(11.5),
            p.muted,
        );
        name_right = clock.left() - 12.;
    }
    clipped(
        ui,
        box_at(name_left, row.top(), name_right - name_left, 21.),
        name,
        p.text,
        true,
    );
    clipped(
        ui,
        box_at(
            name_left,
            row.top() + 20.,
            row.right() - name_left - 4.,
            19.,
        ),
        email,
        p.muted,
        false,
    );
    if !email.is_empty()
        && response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{name}\n{email}\n{stamp}\nClick to copy email"))
            .clicked()
    {
        ui.ctx().copy_text(email.into());
    }
}

fn commit_heading(ui: &mut Ui, subject: &str, body: &str, p: Palette) {
    let subject = if subject.trim().is_empty() {
        "Untitled commit"
    } else {
        subject
    };
    let width = ui.available_width();
    let title = ui.add(
        Label::new(
            RichText::new(subject)
                .font(bold(if width < 340. { 16.5 } else { 18.5 }))
                .color(p.text),
        )
        .wrap()
        .selectable(true),
    );
    if !body.trim().is_empty() {
        ui.add_space(4.);
        ui.add(
            Label::new(
                RichText::new(body.trim())
                    .font(FontId::proportional(13.))
                    .color(p.muted),
            )
            .wrap()
            .selectable(true),
        );
    }
    ui.add_space(8.);
    let line = ui.cursor().top();
    ui.painter().hline(
        title.rect.left()..=title.rect.left() + width,
        line,
        (1., p.line),
    );
    ui.add_space(7.);
}

impl Tab {
    pub(super) fn histories(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        cfg: &mut Config,
        p: Palette,
        pool: &Pool,
        cmds: &mut Vec<Cmd>,
    ) {
        let right = cfg.right && r.width() > 790.;
        let n = if right { r.width() } else { r.height() };
        let size = (n * cfg.history).round().clamp(130., (n - 155.).max(130.));
        let (a, g, b) = if right {
            (
                box_at(r.left(), r.top(), size, r.height()),
                box_at(r.left() + size, r.top(), 6., r.height()),
                box_at(
                    r.left() + size + 6.,
                    r.top(),
                    r.width() - size - 6.,
                    r.height(),
                ),
            )
        } else {
            (
                box_at(r.left(), r.top(), r.width(), size),
                box_at(r.left(), r.top() + size, r.width(), 6.),
                box_at(
                    r.left(),
                    r.top() + size + 6.,
                    r.width(),
                    r.height() - size - 6.,
                ),
            )
        };
        split(
            ui,
            g,
            "history_size",
            right,
            &mut cfg.history,
            0.26,
            0.77,
            n,
            p,
        );
        surface(ui, a, p.bg, "history", |ui| {
            self.graph(ui, a, p, pool, cmds)
        });
        surface(ui, b, p.bg, "details", |ui| {
            ui.painter().hline(b.x_range(), b.top() + 31., (1., p.line));
            let mut x = b.left() + 5.;
            for (title, view, w) in [
                ("Commit", Panel::Commit, 75.),
                ("Changes", Panel::Changes, 78.),
                ("File Tree", Panel::Tree, 73.),
            ] {
                let rect = box_at(x, b.top() + 2., w, 27.);
                let resp = hit(ui, rect, title, p, false);
                let active = self.panel == view;
                let label = text(
                    ui,
                    rect.center(),
                    Align2::CENTER_CENTER,
                    title,
                    13.,
                    if active { p.blue } else { p.muted },
                );
                let amount = ui.ctx().animate_bool(resp.id.with("indicator"), active);
                if amount > 0. {
                    ui.painter().rect_filled(
                        box_at(
                            rect.center().x - label.width() * amount / 2.,
                            b.top() + 29.,
                            label.width() * amount,
                            1.5,
                        ),
                        1,
                        p.blue,
                    );
                }
                if resp.clicked() {
                    self.panel = view;
                    self.load_panel(pool);
                }
                x += w;
            }
            if glyph_button(
                ui,
                box_at(b.right() - 29., b.top(), 26., 25.),
                "dock",
                "\u{e8a7}",
                "Move details to the right / bottom",
                p,
            ) {
                cfg.right = !cfg.right
            }
            if self.page == Page::History
                && let Some((base, end)) = self.sha.split_once("..")
                && b.width() > 460.
            {
                let text = format!("{}  →  {}    ×", &base[..8], &end[..8]);
                let close = box_at(b.left() + 240., b.top() + 3., 184., 24.);
                if hit(ui, close, "comparison", p, true).clicked() {
                    self.select(pool, end.to_owned())
                }
                clipped(ui, close.shrink2(vec2(9., 0.)), &text, p.blue, false);
            }
            if self.revision().len() >= 40 && !self.revision().contains("..") && b.width() > 401. {
                let full = self.revision();
                let chip = box_at(b.right() - 151., b.top() + 4., 116., 23.);
                ui.painter().rect_filled(chip, 5, p.soft);
                let resp = hit(ui, chip, "copy_hash", p, false);
                ui.painter().text(
                    chip.left_center() + vec2(9., 0.),
                    Align2::LEFT_CENTER,
                    &full[..10],
                    FontId::monospace(13.),
                    p.text,
                );
                icon(
                    ui,
                    chip.right_center() - vec2(15., 0.),
                    "\u{e8c8}",
                    13.,
                    p.muted,
                );
                if resp
                    .on_hover_text(format!("Copy full SHA\n{full}"))
                    .clicked()
                {
                    ui.ctx().copy_text(full.into())
                }
            }
            let area = box_at(b.left(), b.top() + 32., b.width(), b.height() - 32.);
            if self.revision().is_empty() {
                text(
                    ui,
                    area.center(),
                    Align2::CENTER_CENTER,
                    "Select a commit",
                    13.,
                    p.muted,
                );
                return;
            }
            if self.panel == Panel::Commit {
                self.summary(ui, area, p, pool, cmds)
            } else {
                self.detail_files(ui, area, p, pool, cfg, cmds)
            }
        });
    }
    fn graph(&mut self, ui: &mut Ui, r: Rect, p: Palette, pool: &Pool, cmds: &mut Vec<Cmd>) {
        let mut top = r.top();
        if self.search || !self.branch_filter.is_empty() || !self.path_filter.is_empty() {
            let field = box_at(r.left() + 6., top + 3., (r.width() * 0.47).min(440.), 24.);
            let response = search_box(
                ui,
                field,
                "history-filter",
                &mut self.history_filter,
                "Message, author, ref or SHA",
                p,
            );
            if std::mem::take(&mut self.focus_search) {
                response.request_focus()
            }
            if response.changed() {
                self.path_filter.clear();
                self.debounce = Some(Instant::now())
            }
            clipped(
                ui,
                box_at(
                    field.right() + 10.,
                    top,
                    r.right() - field.right() - 42.,
                    30.,
                ),
                if self.path_filter.is_empty() {
                    &self.branch_filter
                } else {
                    &self.path_filter
                },
                p.blue,
                false,
            );
            if glyph_button(
                ui,
                box_at(r.right() - 29., top + 2., 25., 24.),
                "close_search",
                "\u{e711}",
                "Clear filters",
                p,
            ) || ui.input(|i| i.key_pressed(Key::Escape))
            {
                self.clear_filters(pool)
            }
            top += 30.;
        }
        let body = box_at(r.left(), top + 25., r.width(), r.bottom() - top - 25.);
        let overflows = self.commits.len() as f32 * COMMIT_ROW > body.height();
        let right = r.right()
            - if overflows {
                history_scroll_style().allocated_width()
            } else {
                0.
            };
        let wide = right - r.left() > 630.;
        let date = if wide { right - 159. } else { right };
        let hash = if wide { date - 110. } else { date };
        let author = if right - r.left() > 385. {
            hash - if wide {
                (r.width() * 0.163).clamp(138., 213.)
            } else {
                123.
            }
        } else {
            hash
        };
        for (left, right, title) in [
            (author, hash, "Author"),
            (hash, date, "SHA"),
            (date, right, "Commit time"),
        ] {
            if right - left < 5. {
                continue;
            }
            let h = box_at(left, top, right - left, 24.);
            ui.painter()
                .text(h.center(), Align2::CENTER_CENTER, title, bold(12.), p.muted);
            if left != r.left() {
                ui.painter()
                    .vline(left, h.y_range(), Stroke::new(1_f32, p.line));
            }
        }
        if glyph_button(
            ui,
            box_at(r.left() + 3., top, 24., 23.),
            "search",
            "\u{e721}",
            "Find commits   Ctrl+Shift+F",
            p,
        ) {
            self.search = true;
            self.focus_search = true
        }
        let specific = !self.branch_filter.is_empty() || !self.path_filter.is_empty();
        let label = if specific {
            if self.branch_filter == "HEAD" {
                "HEAD only"
            } else {
                "Filtered"
            }
        } else if self.all_refs {
            "All refs"
        } else if self.refs.upstream.is_empty() {
            "Current"
        } else {
            "Current + upstream"
        };
        let scope = box_at(r.left() + 30., top + 1., 36., 22.);
        let toggle = hit(ui, scope, "history_scope", p, false)
            .on_hover_text(format!("History scope · {label}"));
        let mut action = None;
        egui::Popup::menu(&toggle).show(|ui| {
            ui.set_min_width(195.);
            for (i, caption, on) in [
                (0, "Current + upstream", !specific && !self.all_refs),
                (1, "HEAD only", self.branch_filter == "HEAD"),
                (2, "All refs", !specific && self.all_refs),
            ] {
                if ui.selectable_label(on, caption).clicked() {
                    action = Some(i);
                    ui.close();
                }
            }
        });
        let ink = if self.all_refs || specific {
            p.blue
        } else {
            p.muted
        };
        icon(
            ui,
            scope.left_center() + vec2(11., 0.),
            "\u{e8ad}",
            14.,
            ink,
        );
        icon(ui, scope.right_center() - vec2(8., 0.), "\u{e70d}", 9., ink);
        let n = self.commit_count;
        let count = if n == 1 {
            "1 commit".to_owned()
        } else {
            format!("{n} commits")
        };
        let meta = box_at(scope.right() + 8., top, author - scope.right() - 15., 24.);
        if meta.width() >= 96. {
            let pos = pos2(
                ((r.left() + author) * 0.5).max(meta.left() + 47.),
                meta.center().y,
            );
            let bounds = text(ui, pos, Align2::CENTER_CENTER, &count, 11.5, p.muted);
            ui.interact(bounds, ui.id().with("history-count"), Sense::hover())
                .on_hover_text("Loaded commits in this view, excluding stashes");
        }
        if let Some(i) = action {
            self.all_refs = i == 2;
            self.branch_filter = if i == 1 { "HEAD".into() } else { String::new() };
            self.path_filter.clear();
            self.history(pool);
        }
        top += 24.;
        ui.painter()
            .hline(r.x_range(), top, Stroke::new(1_f32, p.line));
        if self.pending[3] && self.commits.is_empty() {
            let line = box_at(
                scope.right() + 5.,
                top - 2.,
                (r.right() - scope.right() - 10.).max(0.),
                2.,
            );
            ui.painter().rect_filled(line, 1, p.select);
            if ui.style().animation_time > 0. {
                let x = ui.input(|i| i.time) as f32;
                let pos = (1. - (x * 4.).cos()) * 0.4;
                ui.painter().rect_filled(
                    box_at(
                        line.left() + pos * line.width(),
                        line.top(),
                        line.width() * 0.2,
                        2.,
                    ),
                    1,
                    p.blue,
                );
                ui.ctx().request_repaint_after(Duration::from_millis(32));
            }
        }
        if self.commits.is_empty() {
            text(
                ui,
                pos2(r.center().x, (top + r.bottom()) / 2.),
                Align2::CENTER_CENTER,
                if self.pending[3] {
                    "Loading history…"
                } else {
                    "No commits to display"
                },
                13.,
                p.muted,
            );
            return;
        }
        let mut clicked = None;
        let mut hovered = None;
        surface(ui, body, Color32::TRANSPARENT, "graph_rows", |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut scroll = history_scroll(ui, p);
            if let Some(i) = self.scroll_to.take() {
                scroll = scroll
                    .vertical_scroll_offset((i as f32 * COMMIT_ROW - body.height() * 0.4).max(0.))
            }
            scroll.show_rows(ui, COMMIT_ROW, self.commits.len(), |ui, range| {
                let (block, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), range.len() as f32 * COMMIT_ROW),
                    Sense::hover(),
                );
                for (n, i) in range.enumerate() {
                    let c = &self.commits[i];
                    let y = block.top() + n as f32 * COMMIT_ROW;
                    let row = box_at(block.left(), y, block.width(), COMMIT_ROW);
                    let response = ui.interact(row, ui.id().with(i), Sense::click());
                    if response.hovered() {
                        hovered = Some(i)
                    }
                    let chosen = self.sha.split("..").any(|s| s == c.sha);
                    if chosen || response.hovered() {
                        ui.painter()
                            .rect_filled(row, 0, if chosen { p.active } else { p.hover });
                    }
                    if response.clicked() {
                        let base = self.sha.split("..").next().unwrap_or_default();
                        if ui.input(|i| i.modifiers.command) && !base.is_empty() && base != c.sha {
                            self.panel = Panel::Changes;
                            clicked = Some(format!("{base}..{}", c.sha));
                        } else {
                            clicked = Some(c.sha.clone())
                        }
                    }
                    if !c.is_stash() && double_click(&response, &c.sha) {
                        clicked = Some(c.sha.clone());
                        if let Some((target, detach, ambiguous)) =
                            commit_checkout_target(c, &self.refs.branches)
                        {
                            let clean = self.ready
                                && !self.busy()
                                && self.op.is_empty()
                                && self.changes.is_empty()
                                && self.message.trim().is_empty()
                                && self.description.trim().is_empty()
                                && !ambiguous;
                            if clean {
                                cmds.push(Cmd::Run(Job::quick_checkout(&target, detach)));
                            } else {
                                cmds.push(Cmd::Action(Action::Checkout, target));
                            }
                        } else {
                            self.panel = Panel::Changes;
                        }
                    }
                    let sha = &c.sha;
                    response.context_menu(|ui| {
                        ui.spacing_mut().item_spacing = vec2(4., 2.);
                        if c.is_stash() {
                            super::stashes::menu(ui, cmds, c);
                            return;
                        }
                        if !self.sha.is_empty()
                            && self.sha != *sha
                            && ui.button("Compare with selected commit").clicked()
                        {
                            self.panel = Panel::Changes;
                            clicked = Some(format!(
                                "{}..{sha}",
                                self.sha.split("..").next().unwrap_or_default()
                            ));
                            ui.close();
                        }
                        if ui.button("Copy SHA").clicked() {
                            ui.ctx().copy_text(sha.clone());
                            ui.close()
                        }
                        if ui.button("Copy subject").clicked() {
                            ui.ctx().copy_text(c.subject.clone());
                            ui.close()
                        }
                        ui.separator();
                        action_menu(
                            ui,
                            cmds,
                            &[
                                Action::Checkout,
                                Action::Branch,
                                Action::Tag,
                                Action::CherryPick,
                                Action::Revert,
                                Action::Reset,
                                Action::Merge,
                                Action::Rebase,
                                Action::FormatPatch,
                                Action::Archive,
                            ],
                            sha,
                        );
                    });
                    let cy = y + 12.;
                    let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(row));
                    let head = c
                        .refs
                        .split(", ")
                        .any(|s| s == "HEAD" || s.starts_with("HEAD -> "));
                    let mut start = super::graph::draw(
                        &paint,
                        &self.commits,
                        i,
                        row.with_max_x(author),
                        head,
                        p,
                    );
                    if c.is_stash() {
                        start = super::stashes::badge(ui, start, y, author, &c.refs, p);
                    } else if !c.refs.is_empty() {
                        for name in c.refs.split(", ").take(3) {
                            let active_branch = name == "HEAD" || name.starts_with("HEAD -> ");
                            let name = name.trim_start_matches("HEAD -> ");
                            let w = (paint
                                .layout_no_wrap(
                                    name.into(),
                                    FontId::new(13., FontFamily::Name("bold".into())),
                                    p.text,
                                )
                                .size()
                                .x
                                .ceil()
                                + 12.)
                                .min(161.);
                            if start + w > author - 55. {
                                break;
                            }
                            let chip = box_at(start, y + 2., w, 20.);
                            paint.rect_filled(
                                chip,
                                4,
                                if active_branch {
                                    rgb(0xffb833)
                                } else if name.starts_with("tag:") {
                                    rgb(0xb2dabc)
                                } else {
                                    rgb(0xbedafa)
                                },
                            );
                            clipped(ui, chip.shrink2(vec2(5., 0.)), name, rgb(0x18344b), true);
                            start += w + 5.;
                        }
                    }
                    let subject = box_at(start, y, author - start - 5., 24.);
                    let label = clipped(
                        ui,
                        subject,
                        &c.subject,
                        if c.is_stash() && !chosen {
                            p.muted
                        } else {
                            p.text
                        },
                        head,
                    );
                    let cropped_author = hash > author
                        && c.author.chars().count() as f32 * 7.4 > hash - author - 35.;
                    if response.hovered()
                        && (label.width() > subject.width() || !c.refs.is_empty() || cropped_author)
                    {
                        response.on_hover_text(format!(
                            "{}\n{} <{}>\n{}   {}",
                            c.subject, c.author, c.email, c.refs, c.sha
                        ));
                    }
                    if hash > author {
                        let center = pos2(author + 15., cy);
                        avatar(ui, center, &c.author, &c.email, 8.5);
                        clipped(
                            ui,
                            box_at(author + 30., y, hash - author - 35., 24.),
                            &c.author,
                            p.text,
                            head,
                        );
                    }
                    if wide {
                        clipped(
                            ui,
                            box_at(hash + 11., y, date - hash - 13., 24.),
                            &sha[..sha.len().min(10)],
                            p.text,
                            head,
                        );
                        clipped(ui, box_at(date + 8., y, 149., 24.), &c.date, p.text, head);
                    }
                }
            });
        });
        if let Some(s) = clicked {
            self.select(pool, s);
            if self.selected_stash().is_some() {
                self.show_stashes();
                self.reveal_stash = true;
            }
            self.hover = None
        } else if let Some(row) = hovered
            && !self.commits[row].is_stash()
            && !self.pending[8]
            && !self.pending[4]
            && !self.pending[6]
        {
            let sha = &self.commits[row].sha;
            if self.sha != *sha && !self.detail_cache.iter().any(|(s, _)| s == sha) {
                let timer = if let Some((n, t)) = self.hover
                    && n == row
                {
                    t
                } else {
                    Instant::now()
                };
                self.hover = Some((row, timer));
                let threshold = Duration::from_millis(85);
                if timer.elapsed() >= threshold {
                    self.read(pool, Read::Warm(sha.clone(), self.panel == Panel::Changes));
                    self.hover = None;
                } else {
                    ui.ctx()
                        .request_repaint_after(threshold.saturating_sub(timer.elapsed()));
                }
            }
        } else {
            self.hover = None
        }
    }
    pub(super) fn clear_filters(&mut self, pool: &Pool) {
        self.all_refs = false;
        self.search = false;
        self.branch_filter.clear();
        self.history_filter.clear();
        self.path_filter.clear();
        self.history(pool)
    }
    fn summary(&mut self, ui: &mut Ui, area: Rect, p: Palette, pool: &Pool, cmds: &mut Vec<Cmd>) {
        let Some(d) = self.detail.clone() else {
            text(
                ui,
                area.center(),
                Align2::CENTER_CENTER,
                "Reading commit…",
                13.,
                p.muted,
            );
            return;
        };
        let mut jump = None;
        let mut file = None;
        let revision = self.revision().to_owned();
        let rev = revision.as_str();
        let wide = area.width() >= 670.;
        let left = if wide {
            (area.width() * 0.58).round()
        } else {
            area.width()
        };
        let meta = box_at(
            area.left() + 18.,
            area.top() + 6.,
            left - 36.,
            area.height() - 12.,
        );
        let refs = self
            .commits
            .iter()
            .find(|c| c.sha == rev)
            .map(|c| c.refs.as_str())
            .unwrap_or("");
        let stash_title = self
            .refs
            .stashes
            .iter()
            .find(|s| s.sha == rev)
            .map(|c| c.subject.as_str());
        surface(ui, meta, p.bg, "metadata", |ui| {
            history_scroll(ui, p).id_salt(rev).show(ui, |ui| {
                ui.add_space(7.);
                let (title, body) = d.message.split_once('\n').unwrap_or((&d.message, ""));
                commit_heading(ui, stash_title.unwrap_or(title), body, p);
                let separate = !d.committer.is_empty()
                    && (d.committer != d.author
                        || d.committer_email != d.email
                        || d.committed != d.date);
                if !d.email.is_empty() {
                    commit_person(
                        ui,
                        if separate { "Author" } else { "" },
                        &d.author,
                        &d.email,
                        &d.date,
                        p,
                    );
                }
                if separate {
                    commit_person(
                        ui,
                        "Committer",
                        &d.committer,
                        &d.committer_email,
                        &d.committed,
                        p,
                    );
                }
                ui.add_space(4.);
                if let Some(parent) = metadata_row(ui, &d.parents, refs, p) {
                    jump = Some(parent);
                }
                if !wide {
                    ui.add_space(6.);
                    if ui
                        .link(format!("View {} changed files  →", d.changes.len()))
                        .clicked()
                    {
                        self.panel = Panel::Changes;
                    }
                }
            });
        });
        if !wide && self.panel == Panel::Changes {
            self.load_panel(pool)
        }
        if wide {
            let pane = box_at(
                area.left() + left,
                area.top(),
                area.width() - left,
                area.height(),
            );
            surface(ui, pane, p.soft, "summary_files", |ui| {
                ui.painter()
                    .vline(pane.left(), pane.y_range(), (1., p.line));
                let n = d.changes.len();
                ui.painter().text(
                    pane.min + vec2(14., 17.),
                    Align2::LEFT_CENTER,
                    format!("Changed files   {n}"),
                    bold(13.),
                    p.text,
                );
                let view = box_at(pane.right() - 101., pane.top() + 5., 90., 23.);
                if hit(ui, view, "view_all", p, false).clicked() {
                    self.panel = Panel::Changes;
                    self.load_panel(pool);
                }
                text(
                    ui,
                    view.center(),
                    Align2::CENTER_CENTER,
                    "View diff  →",
                    12.,
                    p.blue,
                );
                let body = box_at(
                    pane.left() + 7.,
                    pane.top() + 33.,
                    pane.width() - 14.,
                    pane.height() - 37.,
                );
                if n == 0 {
                    text(
                        ui,
                        body.center(),
                        Align2::CENTER_CENTER,
                        "No file changes",
                        13.,
                        p.muted,
                    );
                    return;
                }
                surface(ui, body, p.soft, "summary_rows", |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    history_scroll(ui, p).id_salt(self.revision()).show_rows(
                        ui,
                        25.,
                        n,
                        |ui, range| {
                            for i in range {
                                let c = &d.changes[i];
                                let (row, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 25.),
                                    Sense::hover(),
                                );
                                let resp = hit(ui, row, i, p, false).on_hover_text(&c.path);
                                let color = match c.index {
                                    'A' => p.green,
                                    'D' => p.red,
                                    'R' => p.gold,
                                    _ => p.blue,
                                };
                                let center = row.left_center() + vec2(15., 0.);
                                ui.painter().rect_filled(
                                    Rect::from_center_size(center, vec2(17., 17.)),
                                    4,
                                    color.gamma_multiply(0.14),
                                );
                                initial(ui, center, &c.index.to_string(), 10.5, color);
                                let (dir, base) = c.path.rsplit_once('/').unwrap_or(("", &c.path));
                                let x = row.left() + 32.;
                                let width = row.right() - x - 8.;
                                let name = clipped(
                                    ui,
                                    box_at(x, row.top(), width, 25.),
                                    base,
                                    p.text,
                                    false,
                                );
                                if name.right() + 44. < row.right() {
                                    clipped(
                                        ui,
                                        box_at(
                                            name.right() + 10.,
                                            row.top(),
                                            row.right() - name.right() - 16.,
                                            25.,
                                        ),
                                        dir,
                                        p.muted,
                                        false,
                                    );
                                }
                                if resp.clicked() {
                                    file = Some(c.clone());
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("Copy path").clicked() {
                                        ui.ctx().copy_text(c.path.clone());
                                        ui.close()
                                    }
                                    if ui.button("File history").clicked() {
                                        cmds.push(Cmd::FileHistory(c.path.clone()));
                                        ui.close()
                                    }
                                });
                            }
                        },
                    );
                });
            });
        }
        if let Some(s) = jump {
            if let Some(i) = self.commits.iter().position(|c| c.sha == s) {
                self.scroll_to = Some(i)
            }
            self.page = Page::History;
            self.select(pool, s)
        }
        if let Some(c) = file {
            self.panel = Panel::Changes;
            self.show_file(pool, File::new(self.diff_mode(), self.revision(), &c))
        }
    }
}

/// Resolve what double-clicking a commit row should check out:
/// returns `None` if already at HEAD, otherwise `Some((target, detach, ambiguous))`.
fn commit_checkout_target(
    commit: &Commit,
    local_branches: &[String],
) -> Option<(String, bool, bool)> {
    let mut is_head = false;
    let mut branches = Vec::new();
    for raw in commit
        .refs
        .split(", ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if raw == "HEAD" || raw.starts_with("HEAD -> ") {
            is_head = true;
            continue;
        }
        if raw.starts_with("tag: ") {
            continue;
        }
        if local_branches.iter().any(|b| b == raw) {
            branches.push(raw.to_owned());
        }
    }
    if is_head {
        return None;
    }
    match branches.len() {
        0 => Some((commit.sha.clone(), true, false)),
        1 => Some((branches.remove(0), false, false)),
        _ => Some((branches.remove(0), false, true)),
    }
}

#[cfg(test)]
mod checkout_tests {
    use super::*;

    fn commit(sha: &str, refs: &str) -> Commit {
        Commit {
            sha: sha.into(),
            refs: refs.into(),
            ..Default::default()
        }
    }

    #[test]
    fn head_commit_does_not_trigger_checkout() {
        let local = vec!["main".into(), "dev".into()];
        assert_eq!(
            commit_checkout_target(&commit("abc1234", "HEAD -> main, origin/main"), &local),
            None
        );
        assert_eq!(
            commit_checkout_target(&commit("abc1234", "HEAD"), &local),
            None
        );
    }

    #[test]
    fn old_commit_detaches_and_single_branch_switches() {
        let local = vec!["main".into(), "feature/ui".into(), "release".into()];
        assert_eq!(
            commit_checkout_target(&commit("0123456789abcdef", ""), &local),
            Some(("0123456789abcdef".into(), true, false))
        );
        assert_eq!(
            commit_checkout_target(
                &commit("0123456789abcdef", "tag: v0.2.7, origin/main"),
                &local
            ),
            Some(("0123456789abcdef".into(), true, false))
        );
        assert_eq!(
            commit_checkout_target(
                &commit("0123456789abcdef", "feature/ui, origin/feature/ui"),
                &local
            ),
            Some(("feature/ui".into(), false, false))
        );
        assert_eq!(
            commit_checkout_target(&commit("0123456789abcdef", "feature/ui, release"), &local),
            Some(("feature/ui".into(), false, true))
        );
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn history_scrollbar_stays_visible_and_tracks_position_without_hover() {
        for dark in [false, true] {
            let ctx = Context::default();
            crate::style::setup(&ctx, dark, false);
            let p = Palette::new(dark);
            let draw = |rows: usize, offset: f32, events: Vec<Event>| {
                let bounds = box_at(0., 0., 640., 240.);
                let mut viewport = Rect::NOTHING;
                let mut actual = 0.;
                let out = ctx.run(
                    RawInput {
                        screen_rect: Some(bounds),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            let mut scroll = history_scroll(ui, p);
                            if offset >= 0. {
                                scroll = scroll.vertical_scroll_offset(offset);
                            }
                            let result = scroll.show_rows(ui, COMMIT_ROW, rows, |ui, range| {
                                ui.allocate_exact_size(
                                    vec2(ui.available_width(), range.len() as f32 * COMMIT_ROW),
                                    Sense::hover(),
                                );
                            });
                            viewport = result.inner_rect;
                            actual = result.state.offset.y;
                        });
                    },
                );
                let handle = out.shapes.iter().find_map(|shape| {
                    if let Shape::Rect(r) = &shape.shape
                        && r.fill == p.muted.lerp_to_gamma(p.bg, 0.28)
                        && r.rect.left() >= viewport.right()
                    {
                        Some(r.rect)
                    } else {
                        None
                    }
                });
                (handle, actual)
            };
            draw(20_000, 0., vec![]);
            let top = draw(20_000, 0., vec![])
                .0
                .expect("visible with the pointer outside");
            assert!(top.width() >= 8. && top.height() >= 34.);
            let middle = draw(20_000, 240_000., vec![]).0.unwrap();
            let end = draw(20_000, 480_000., vec![]).0.unwrap();
            assert!(top.bottom() < middle.top() && middle.bottom() < end.top());
            assert!((middle.center().y - 120.).abs() < 1.);
            let pos = end.center();
            draw(20_000, -1., vec![Event::PointerMoved(pos)]);
            draw(
                20_000,
                -1.,
                vec![Event::PointerButton {
                    pos,
                    pressed: true,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                }],
            );
            let target = pos2(pos.x, 120.);
            let (_, offset) = draw(20_000, -1., vec![Event::PointerMoved(target)]);
            assert!(
                (200_000.0..280_000.0).contains(&offset),
                "drag did not move to the middle: {offset}"
            );
            draw(
                4,
                0.,
                vec![Event::PointerButton {
                    pos: target,
                    pressed: false,
                    button: PointerButton::Primary,
                    modifiers: Modifiers::NONE,
                }],
            );
            assert!(draw(4, 0., vec![Event::PointerGone]).0.is_none());
        }
    }

    #[test]
    fn commit_title_wraps_above_description_and_identity() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let title =
            "Fix interrupted exports when switching between the timeline and the asset inspector";
        let description = "Preserve local edits while rebuilding the preview.";
        for width in [250., 460., 840.] {
            let output = ctx.run(
                RawInput {
                    screen_rect: Some(box_at(0., 0., width, 450.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let p = Palette::new(false);
                        commit_heading(ui, title, description, p);
                        commit_person(
                            ui,
                            "Author",
                            "Minh Vo",
                            "demo@example.invalid",
                            "2026/12/29 10:00",
                            p,
                        );
                    });
                },
            );
            let label = |s: &str| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| {
                        if let Shape::Text(t) = &shape.shape
                            && t.galley.text() == s
                        {
                            Some((
                                t.galley.rect.translate(t.pos.to_vec2()),
                                t.galley.job.sections[0].format.font_id.size,
                            ))
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| panic!("Missing {s}"))
            };
            let (heading, size) = label(title);
            let (body, small) = label(description);
            let (person, _) = label("Minh Vo");
            assert!(size > small + 3.);
            assert!(heading.bottom() < body.top() && body.bottom() < person.top());
            assert!(heading.right() <= width + 1. && body.right() <= width + 1.);
        }
    }

    #[test]
    fn metadata_shares_a_baseline_and_wraps_whole_badges() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        for width in [185., 530.] {
            let frame = ctx.run(
                RawInput {
                    screen_rect: Some(box_at(0., 0., width, 250.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        metadata_row(
                            ui,
                            &["33759cd03e123456".to_string()],
                            "HEAD -> main, origin/main, origin/HEAD",
                            Palette::new(false),
                        );
                    });
                },
            );
            let mut labels = vec![];
            for entry in frame.shapes {
                if let Shape::Text(t) = entry.shape {
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    assert!(rect.left() >= -1. && rect.right() <= width + 1., "{rect:?}");
                    labels.push(rect);
                }
            }
            assert_eq!(labels.len(), 5);
            for pair in labels.windows(2) {
                let dy = pair[1].center().y - pair[0].center().y;
                assert!(dy.abs() <= 1. || dy >= 22.);
                if dy.abs() <= 1. {
                    assert!(pair[1].left() >= pair[0].right() + 3.)
                }
            }
            assert_eq!(
                labels[4].center().y > labels[0].center().y + 1.,
                width < 200.
            );
        }
    }
}
