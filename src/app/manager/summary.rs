use super::view::button;
use super::*;
use redgit::engine::overview::Tip;

impl Manager {
    pub(super) fn summary(&mut self, ui: &mut Ui, r: Rect, p: Palette, cmds: &mut Vec<Cmd>) {
        let Some(path) = &self.selected else {
            let mid = r.center();
            icon(ui, mid - vec2(0., 61.), "\u{e8da}", 36., p.blue);
            let empty = self.entries.is_empty();
            let title = if self.scan.is_some() {
                "Looking for repositories…"
            } else if empty {
                "Open your first repository"
            } else {
                "No matches"
            };
            ui.painter().text(
                mid - vec2(0., 17.),
                Align2::CENTER_CENTER,
                title,
                bold(18.),
                p.text,
            );
            text(
                ui,
                mid + vec2(0., 11.),
                Align2::CENTER_CENTER,
                if empty {
                    "Drop a Git folder here or scan a folder of projects."
                } else {
                    "Try another search or change the filters."
                },
                13.,
                p.muted,
            );
            if self.scan.is_none()
                && button(
                    ui,
                    Rect::from_center_size(mid + vec2(0., 54.), vec2(139., 31.)),
                    if empty {
                        "Open folder…"
                    } else {
                        "Clear filters"
                    },
                    if empty { "\u{e8da}" } else { "\u{e711}" },
                    true,
                    p,
                )
                .clicked()
            {
                if empty {
                    cmds.push(Cmd::Open);
                } else {
                    self.reset_filters();
                }
            }
            return;
        };
        let left = r.left() + 19.;
        let top = r.top() + 14.;
        let right = r.right() - 19.;
        let width = right - left;
        let open = self.entries.iter().any(|e| e.open && e.path == *path);
        let action = box_at(right - 148., top + 8., 148., 32.);
        let mark = box_at(left, top + 2., 43., 43.);
        ui.painter().rect_filled(mark, 5, p.select);
        icon(ui, mark.center(), "\u{e8ad}", 24., p.blue);
        let name = repo_name(path);
        let title = box_at(
            mark.right() + 12.,
            top,
            action.left() - mark.right() - 30.,
            24.,
        );
        let mut job = egui::text::LayoutJob::simple_singleline(name, bold(18.), p.text);
        job.wrap.max_rows = 1;
        job.wrap.max_width = title.width();
        job.wrap.break_anywhere = true;
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(title.min, galley, p.text);
        let line = box_at(title.left(), top + 24., title.width() - 25., 21.);
        let path_text = path.to_string_lossy();
        let bounds = clipped(ui, line, &path_text, p.muted, false);
        if ui
            .interact(line, ui.id().with("folder_path"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("Show in folder\n{path_text}"))
            .clicked()
            && let Err(e) = super::super::input::launch(&Cmd::Folder, path)
        {
            self.details = Some(Err(e));
        }
        if glyph_button(
            ui,
            box_at(bounds.right() + 3., line.top(), 22., 21.),
            "copy-path",
            "\u{e8c8}",
            "Copy path",
            p,
        ) {
            ui.ctx().copy_text(path_text.into_owned());
        }
        if button(
            ui,
            action,
            if open {
                "Switch to tab"
            } else {
                "Open repository"
            },
            "\u{e8a7}",
            true,
            p,
        )
        .on_hover_text("Enter")
        .clicked()
        {
            cmds.push(Cmd::Path(path.clone()));
        }
        let info = match &self.details {
            Some(Ok(info)) => info,
            Some(Err(message)) => {
                text(ui, r.center(), Align2::CENTER_CENTER, message, 13., p.muted);
                if button(
                    ui,
                    Rect::from_center_size(r.center() + vec2(0., 40.), vec2(103., 30.)),
                    "Retry",
                    "\u{e72c}",
                    false,
                    p,
                )
                .clicked()
                {
                    self.refresh = true;
                }
                return;
            }
            None => {
                text(
                    ui,
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Reading repository…",
                    13.,
                    p.muted,
                );
                return;
            }
        };
        let stats = box_at(left, top + 61., width, 65.);
        ui.painter().rect_filled(stats, 5, p.soft);
        let mut x = left;
        let (state, ink) = match self.changes {
            None => ("Checking…".to_owned(), p.muted),
            Some(None) => ("Unavailable".into(), p.muted),
            Some(Some(0)) => ("Clean".into(), p.green),
            Some(Some(n)) => (format!("{n} changed"), p.gold),
        };
        let last = info
            .recent
            .first()
            .and_then(|c| c.date.get(..10))
            .unwrap_or("—");
        for (label, value, part, color) in [
            ("Current branch", info.branch.clone(), 0.31, p.blue),
            ("Working tree", state, 0.25, ink),
            (
                "Commits",
                info.total
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "—".into()),
                0.18,
                p.text,
            ),
            ("Last commit", last.to_owned(), 0.26, p.text),
        ] {
            let w = width * part;
            if x > left {
                ui.painter()
                    .vline(x, stats.top() + 13.0..=stats.bottom() - 13., (1., p.line));
            }
            text(
                ui,
                pos2(x + 13., stats.top() + 19.),
                Align2::LEFT_CENTER,
                label,
                11.5,
                p.muted,
            );
            let rect = box_at(x + 13., stats.top() + 29., w - 24., 24.);
            clipped(ui, rect, &value, color, true);
            ui.interact(rect, ui.id().with(label), Sense::hover())
                .on_hover_text(&value);
            x += w;
        }
        let bar = box_at(left, stats.bottom() + 10., width, 35.);
        ui.painter()
            .hline(bar.x_range(), bar.bottom(), (1., p.line));
        x = bar.left();
        for (section, label) in [
            (Section::Overview, "Overview".to_string()),
            (
                Section::Branches,
                format!("Branches ({})", info.branches.len()),
            ),
            (Section::Tags, format!("Tags ({})", info.tags.len())),
            (Section::Statistics, "Statistics".to_string()),
            (Section::Readme, "README".to_string()),
        ] {
            let active = self.section == section;
            let font = FontId::proportional(12.5);
            let galley =
                ui.painter()
                    .layout_no_wrap(label, font, if active { p.blue } else { p.muted });
            let w = galley.size().x + if width > 620. { 26. } else { 15. };
            let rect = box_at(x, bar.top(), w, bar.height() - 2.);
            if hit(ui, rect, ("summary_tab", section as u8), p, false).clicked() {
                self.section = section;
            }
            let pos = rect.center() - galley.size() * 0.5;
            ui.painter().galley(pos, galley, p.text);
            if active {
                ui.painter()
                    .hline(rect.x_range(), bar.bottom(), (2., p.blue));
            }
            x += w;
        }
        let content = box_at(
            left,
            bar.bottom() + 8.,
            width,
            (r.bottom() - bar.bottom() - 15.).max(0.),
        );
        surface(
            ui,
            content,
            Color32::TRANSPARENT,
            ("preview_body", path, self.section as u8),
            |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                ui.spacing_mut().scroll.bar_width = 5.;
                ui.spacing_mut().scroll.floating_allocated_width = 6.;
                let scroll = ScrollArea::vertical().auto_shrink([false, false]);
                match self.section {
                    Section::Overview => {
                        scroll.show(ui, |ui| {
                            if !info.remotes.is_empty() {
                                let (line, _) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 29.),
                                    Sense::hover(),
                                );
                                icon(
                                    ui,
                                    line.left_center() + vec2(9., 0.),
                                    "\u{e753}",
                                    14.,
                                    p.muted,
                                );
                                clipped(
                                    ui,
                                    line.shrink2(vec2(23., 0.)),
                                    &format!("Remotes   {}", info.remotes.join("  ·  ")),
                                    p.muted,
                                    false,
                                );
                            }
                            heading(ui, "Recent commits", p);
                            if info.recent.is_empty() {
                                ui.weak("No commits yet");
                            }
                            for commit in info.recent.iter().take(6) {
                                commit_row(ui, commit, p);
                            }
                            if !info.branches.is_empty() {
                                ui.add_space(10.);
                                heading(ui, "Branches", p);
                                for tip in info.branches.iter().take(5) {
                                    tip_row(ui, tip, &info.branch, false, p);
                                }
                            }
                            if !info.tags.is_empty() {
                                ui.add_space(10.);
                                heading(ui, "Tags", p);
                                for tip in info.tags.iter().take(4) {
                                    tip_row(ui, tip, "", true, p);
                                }
                            }
                        });
                    }
                    Section::Branches | Section::Tags => {
                        let tags = self.section == Section::Tags;
                        let tips = if tags { &info.tags } else { &info.branches };
                        if tips.is_empty() {
                            ui.weak(if tags { "No tags" } else { "No branches" });
                        }
                        scroll.show_rows(ui, 30., tips.len(), |ui, range| {
                            for tip in &tips[range] {
                                tip_row(ui, tip, &info.branch, tags, p);
                            }
                        });
                    }
                    Section::Statistics => {
                        scroll.show(ui, |ui| statistics(ui, info, p));
                    }
                    Section::Readme => {
                        scroll.show(ui, |ui| {
                            if info.readme.is_empty() {
                                ui.weak("No README in this checkout");
                            } else {
                                ui.add(
                                    Label::new(RichText::new(&info.readme).monospace())
                                        .wrap()
                                        .selectable(true),
                                );
                            }
                        });
                    }
                }
            },
        );
    }
}

fn heading(ui: &mut Ui, title: &str, p: Palette) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
    ui.painter().text(
        r.left_center(),
        Align2::LEFT_CENTER,
        title,
        bold(13.),
        p.text,
    );
    ui.painter().hline(r.x_range(), r.bottom(), (1., p.line));
}

fn commit_row(ui: &mut Ui, c: &Commit, p: Palette) {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(row, 4, p.hover);
    }
    avatar(
        ui,
        row.left_center() + vec2(12., 0.),
        &c.author,
        &c.email,
        9.,
    );
    let date = row.right() - 90.;
    let hash = date - 80.;
    let author = if row.width() > 610. {
        hash - 135.
    } else {
        hash
    };
    let subject = clipped(
        ui,
        box_at(row.left() + 31., row.top(), author - row.left() - 40., 30.),
        &c.subject,
        p.text,
        false,
    );
    if author < hash {
        clipped(
            ui,
            box_at(author, row.top(), 128., 30.),
            &c.author,
            p.muted,
            false,
        );
    }
    ui.painter().text(
        pos2(hash, row.center().y),
        Align2::LEFT_CENTER,
        &c.sha[..8],
        FontId::monospace(12.),
        p.blue,
    );
    text(
        ui,
        row.right_center() - vec2(5., 0.),
        Align2::RIGHT_CENTER,
        c.date.get(..10).unwrap_or(""),
        12.,
        p.muted,
    );
    if resp.clicked() {
        ui.ctx().copy_text(c.sha.clone());
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() && (subject.width() > author - row.left() - 40. || author == hash) {
        resp.on_hover_text(format!("{}\n{}  ·  {}", c.subject, c.author, c.date));
    }
}

fn tip_row(ui: &mut Ui, tip: &Tip, current: &str, tag: bool, p: Palette) {
    let (row, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(row, 4, p.hover);
    }
    let active = tip.name == current;
    icon(
        ui,
        row.left_center() + vec2(11., 0.),
        if tag { "\u{e8ec}" } else { "\u{e8ad}" },
        14.,
        if active { p.green } else { p.muted },
    );
    let w = (row.width() * 0.31).min(265.);
    let name = clipped(
        ui,
        box_at(row.left() + 29., row.top(), w - 35., 30.),
        &tip.name,
        if active { p.green } else { p.blue },
        active,
    );
    let subject = clipped(
        ui,
        box_at(row.left() + w, row.top(), row.width() - w - 100., 30.),
        &tip.subject,
        p.muted,
        false,
    );
    text(
        ui,
        row.right_center() - vec2(5., 0.),
        Align2::RIGHT_CENTER,
        &tip.date.replace('-', "/"),
        12.,
        p.muted,
    );
    if resp.clicked() {
        ui.ctx().copy_text(tip.name.clone());
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() && (name.width() > w - 35. || subject.width() > row.width() - w - 100.) {
        resp.on_hover_text(format!("{}\n{}", tip.name, tip.subject));
    }
}

fn statistics(ui: &mut Ui, info: &Overview, p: Palette) {
    use std::collections::BTreeMap;
    let mut authors = BTreeMap::new();
    for commit in &info.recent {
        *authors.entry(commit.author.as_str()).or_insert(0usize) += 1;
    }
    heading(
        ui,
        &format!("Contributors · last {} commits", info.recent.len()),
        p,
    );
    let mut authors: Vec<_> = authors.into_iter().collect();
    authors.sort_by_key(|&(_, n)| std::cmp::Reverse(n));
    for (author, n) in authors {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        clipped(
            ui,
            box_at(row.left(), row.top(), 180., 34.),
            author,
            p.text,
            false,
        );
        let bar = box_at(
            row.left() + 190.,
            row.center().y - 4.,
            row.width() - 250.,
            8.,
        );
        ui.painter().rect_filled(bar, 4, p.soft);
        ui.painter().rect_filled(
            Rect::from_min_size(
                bar.min,
                vec2(bar.width() * n as f32 / info.recent.len() as f32, 8.),
            ),
            4,
            p.blue,
        );
        text(
            ui,
            row.right_center() - vec2(8., 0.),
            Align2::RIGHT_CENTER,
            &n.to_string(),
            12.,
            p.text,
        );
    }
}
