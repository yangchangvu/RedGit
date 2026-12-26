use super::*;

pub(super) fn action_menu(ui: &mut Ui, cmds: &mut Vec<Cmd>, items: &[Action], target: &str) {
    for action in items {
        if ui.button(action.label()).clicked() {
            ui.close();
            cmds.push(Cmd::Action(*action, target.into()))
        }
    }
}
fn lane_color(i: usize) -> Color32 {
    rgb([
        0xeb9400, 0x398be1, 0x8c59c8, 0x15a07a, 0xda496b, 0x5b91ae, 0xc69432,
    ][i % 7])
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
            if self.page == Page::Stash {
                ui.set_min_width(a.width());
                ui.add_space(4.);
                ui.horizontal(|ui| {
                    ui.add_space(6.);
                    ui.strong("Stashes");
                    if ui.button("+   Stash changes").clicked() {
                        cmds.push(Cmd::Action(Action::Stash, String::new()))
                    }
                });
                if self.refs.stashes.is_empty() {
                    text(
                        ui,
                        a.center(),
                        Align2::CENTER_CENTER,
                        "No stashes",
                        13.,
                        p.muted,
                    );
                }
                let mut next = None;
                ScrollArea::vertical().show(ui, |ui| {
                    for s in &self.refs.stashes {
                        let key = stash_ref(s);
                        let r = ui.selectable_label(self.stash == key, s);
                        if r.clicked() {
                            next = Some(key.clone())
                        }
                        r.context_menu(|ui| {
                            action_menu(
                                ui,
                                cmds,
                                &[
                                    Action::StashApply,
                                    Action::StashPop,
                                    Action::StashBranch,
                                    Action::StashDrop,
                                ],
                                &key,
                            )
                        });
                    }
                });
                if let Some(s) = next {
                    self.select(pool, s)
                }
            } else {
                self.graph(ui, a, p, pool, cmds)
            }
        });
        surface(ui, b, p.soft, "details", |ui| {
            let mut x = b.left() + 5.;
            for (title, view, w) in [
                ("Commit", Panel::Commit, 63.),
                ("Changes", Panel::Changes, 70.),
                ("File Tree", Panel::Tree, 66.),
            ] {
                let rect = box_at(x, b.top() + 1., w, 24.);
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
                            b.top() + 23.,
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
                let close = box_at(b.left() + 210., b.top() + 2., 193., 23.);
                if hit(ui, close, "comparison", p, true).clicked() {
                    self.select(pool, end.to_owned())
                }
                clipped(ui, close.shrink2(vec2(9., 0.)), &text, p.blue, false);
            }
            let area = box_at(b.left(), b.top() + 27., b.width(), b.height() - 27.);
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
            let response = ui.put(
                field,
                TextEdit::singleline(&mut self.history_filter)
                    .hint_text("Search message, author, ref or SHA…")
                    .desired_width(field.width()),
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
        let wide = r.width() > 630.;
        let date = if wide { r.right() - 159. } else { r.right() };
        let hash = if wide { date - 110. } else { date };
        let author = if r.width() > 385. {
            hash - if wide {
                (r.width() * 0.163).clamp(138., 213.)
            } else {
                123.
            }
        } else {
            hash
        };
        for (left, right, title) in [
            (r.left(), author, "Graph & subject"),
            (author, hash, "Author"),
            (hash, date, "SHA"),
            (date, r.right(), "Commit time"),
        ] {
            if right - left < 5. {
                continue;
            }
            let h = box_at(left, top, right - left, 24.);
            if title != "Graph & subject" || h.width() > 200. {
                ui.painter()
                    .text(h.center(), Align2::CENTER_CENTER, title, bold(12.), p.muted);
            }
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
        if glyph_button(
            ui,
            box_at(r.left() + 28., top, 24., 23.),
            "filter",
            "\u{e71c}",
            "Toggle current branch",
            p,
        ) {
            self.branch_filter = if self.branch_filter.is_empty() {
                "HEAD".into()
            } else {
                String::new()
            };
            self.history(pool);
        }
        top += 24.;
        ui.painter()
            .hline(r.x_range(), top, Stroke::new(1_f32, p.line));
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
        let body = box_at(r.left(), top + 1., r.width(), r.bottom() - top - 1.);
        let mut clicked = None;
        let mut hovered = None;
        surface(ui, body, Color32::TRANSPARENT, "graph_rows", |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(i) = self.scroll_to.take() {
                scroll =
                    scroll.vertical_scroll_offset((i as f32 * 24. - body.height() * 0.4).max(0.))
            }
            scroll.show_rows(ui, 24., self.commits.len(), |ui, range| {
                let (block, _) = ui.allocate_exact_size(
                    vec2(ui.available_width(), range.len() as f32 * 24.),
                    Sense::hover(),
                );
                for (n, i) in range.enumerate() {
                    let c = &self.commits[i];
                    let y = block.top() + n as f32 * 24.;
                    let row = box_at(block.left(), y, block.width(), 24.);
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
                    if double_click(&response, &c.sha) {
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
                    let x = |col: usize| block.left() + 10. + col.min(12) as f32 * 12.;
                    let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(row));
                    let line = |from: usize, to: usize, color: usize, sy: f32| {
                        let a = pos2(x(from), sy);
                        let b = pos2(x(to), sy + 24.);
                        let col = lane_color(color);
                        paint.line_segment([a, pos2(a.x, sy + 4.)], Stroke::new(1.6_f32, col));
                        paint.line_segment(
                            [pos2(a.x, sy + 4.), pos2(b.x, sy + 20.)],
                            Stroke::new(1.6_f32, col),
                        );
                        paint.line_segment([pos2(b.x, sy + 20.), b], Stroke::new(1.6_f32, col));
                    };
                    if i > 0 {
                        for &(a, b, k) in &self.commits[i - 1].edges {
                            line(a, b, k, cy - 24.)
                        }
                    }
                    for &(a, b, k) in &c.edges {
                        line(a, b, k, cy)
                    }
                    let head = c
                        .refs
                        .split(", ")
                        .any(|s| s == "HEAD" || s.starts_with("HEAD -> "));
                    let node = pos2(x(c.lane), cy);
                    paint.circle(
                        node,
                        3.6,
                        if head || c.parents.len() > 1 {
                            lane_color(c.color)
                        } else {
                            p.bg
                        },
                        Stroke::new(1.7_f32, lane_color(c.color)),
                    );
                    let mut start = x(c.lanes.max(c.lane + 1) - 1) + 11.;
                    if !c.refs.is_empty() {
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
                    let label = clipped(ui, subject, &c.subject, p.text, head);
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
            self.hover = None
        } else if let Some(row) = hovered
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
        surface(ui, area, p.soft, "metadata", |ui| {
            ScrollArea::vertical()
                .id_salt(self.revision())
                .show(ui, |ui| {
                    ui.add_space(7.);
                    ui.horizontal(|ui| {
                        ui.add_space(31.);
                        let (a, _) = ui.allocate_exact_size(vec2(61., 57.), Sense::hover());
                        avatar(ui, a.center(), &d.author, &d.email, 22.);
                        ui.vertical(|ui| {
                            ui.label(RichText::new("Author").strong());
                            ui.label(
                                RichText::new(format!("{} <{}>", d.author, d.email)).color(p.blue),
                            );
                            ui.label(&d.date);
                        });
                    });
                    ui.separator();
                    Grid::new("metadata")
                        .num_columns(2)
                        .spacing(vec2(15., 5.))
                        .show(ui, |ui| {
                            ui.add_sized(
                                [98., 20.],
                                Label::new(RichText::new("SHA").color(p.muted)).halign(Align::Max),
                            );
                            ui.horizontal_wrapped(|ui| {
                                let sha = self.revision();
                                ui.add(Label::new(sha).selectable(true).wrap());
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(sha.into())
                                }
                            });
                            ui.end_row();
                            ui.add_sized(
                                [98., 20.],
                                Label::new(RichText::new("Parents").color(p.muted))
                                    .halign(Align::Max),
                            );
                            ui.horizontal_wrapped(|ui| {
                                for s in &d.parents {
                                    if ui.link(&s[..s.len().min(10)]).clicked() {
                                        jump = Some(s.clone())
                                    }
                                }
                            });
                            ui.end_row();
                            ui.add_sized(
                                [98., 20.],
                                Label::new(RichText::new("Message").color(p.muted))
                                    .halign(Align::Max),
                            );
                            ui.add(Label::new(&d.message).wrap().selectable(true));
                            ui.end_row();
                        });
                    ui.separator();
                    for c in d.changes.iter().take(100) {
                        ui.horizontal(|ui| {
                            ui.add_space(111.);
                            ui.colored_label(p.green, c.index.to_string());
                            let r = ui.link(&c.path);
                            if r.clicked() {
                                file = Some(c.clone())
                            }
                            r.context_menu(|ui| {
                                if ui.button("File history").clicked() {
                                    cmds.push(Cmd::FileHistory(c.path.clone()));
                                    ui.close()
                                }
                            });
                        });
                    }
                    if d.changes.len() > 100
                        && ui
                            .link(format!("See all {} changes", d.changes.len()))
                            .clicked()
                    {
                        self.panel = Panel::Changes;
                        self.load_panel(pool)
                    }
                });
        });
        if let Some(s) = jump {
            if let Some(i) = self.commits.iter().position(|c| c.sha == s) {
                self.scroll_to = Some(i)
            }
            self.page = Page::History;
            self.select(pool, s)
        }
        if let Some(c) = file {
            self.panel = Panel::Changes;
            self.show_file(
                pool,
                File::new(
                    if self.page == Page::Stash {
                        "stash"
                    } else {
                        "history"
                    },
                    self.revision(),
                    &c,
                ),
            )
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
            commit_checkout_target(&commit("0123456789abcdef", "tag: v0.2.7, origin/main"), &local),
            Some(("0123456789abcdef".into(), true, false))
        );
        assert_eq!(
            commit_checkout_target(&commit("0123456789abcdef", "feature/ui, origin/feature/ui"), &local),
            Some(("feature/ui".into(), false, false))
        );
        assert_eq!(
            commit_checkout_target(&commit("0123456789abcdef", "feature/ui, release"), &local),
            Some(("feature/ui".into(), false, true))
        );
    }
}
