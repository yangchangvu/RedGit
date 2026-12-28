use super::*;

pub(super) fn button(
    ui: &mut Ui,
    r: Rect,
    label: &str,
    glyph: &str,
    primary: bool,
    p: Palette,
) -> Response {
    let response = hit(ui, r, ("manager_action", label), p, false);
    let hot = response.hovered() || response.has_focus();
    let ink = if primary { Color32::WHITE } else { p.text };
    let fill = match (primary, hot) {
        (true, true) => rgb(0x105cad),
        (true, false) => rgb(0x176dc9),
        (false, true) => p.hover,
        (false, false) => p.bg,
    };
    ui.painter().rect_filled(r, 5, fill);
    if !primary {
        ui.painter().rect_stroke(
            r,
            5,
            (1., if hot { p.blue } else { p.line }),
            StrokeKind::Inside,
        );
    }
    icon(ui, r.left_center() + vec2(17., 0.), glyph, 14., ink);
    text(
        ui,
        r.left_center() + vec2(31., 0.),
        Align2::LEFT_CENTER,
        label,
        12.5,
        ink,
    );
    response
}

pub(in crate::app) fn toolbar(
    ui: &mut Ui,
    r: Rect,
    p: Palette,
    cmds: &mut Vec<Cmd>,
    anchor: &mut Rect,
) {
    let start = r.left_center();
    icon(ui, start + vec2(23., 0.), "\u{e8ad}", 20., p.blue);
    ui.painter().text(
        start + vec2(43., 0.),
        Align2::LEFT_CENTER,
        "Repository Manager",
        bold(16.),
        p.text,
    );
    let mut right = r.right() - 10.;
    for (label, glyph, width, cmd) in [
        ("Open folder…", "\u{e8da}", 133., Cmd::Open),
        (
            "Clone…",
            "\u{e896}",
            98.,
            Cmd::Action(Action::Clone, String::new()),
        ),
        (
            "Initialize…",
            "\u{e710}",
            110.,
            Cmd::Action(Action::Init, String::new()),
        ),
        ("Import from Fork", "\u{e8b5}", 151., Cmd::ImportFork),
    ] {
        let area = box_at(right - width, r.center().y - 15., width, 30.);
        if button(ui, area, label, glyph, matches!(cmd, Cmd::Open), p).clicked() {
            if matches!(cmd, Cmd::Action(..)) {
                *anchor = area;
            }
            cmds.push(cmd);
        }
        right -= width + 7.;
    }
}

impl Manager {
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        p: Palette,
        cfg: &mut Config,
        tabs: &[Tab],
        cmds: &mut Vec<Cmd>,
    ) {
        let max = (r.width() * 0.43).min(520.);
        cfg.manager_width = cfg.manager_width.clamp(282., max);
        let gap = box_at(r.left() + cfg.manager_width, r.top(), 6., r.height());
        split(
            ui,
            gap,
            "manager_split",
            true,
            &mut cfg.manager_width,
            282.,
            max,
            1.,
            p,
        );
        let left = Rect::from_min_max(r.min, gap.left_bottom());
        let right = Rect::from_min_max(gap.right_top(), r.max);
        surface(ui, left, p.soft, "library", |ui| {
            self.list(ui, left, p, cfg, tabs, cmds);
        });
        surface(ui, right, p.bg, "repo_overview", |ui| {
            self.summary(ui, right, p, cmds);
        });
    }

    fn list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        p: Palette,
        cfg: &mut Config,
        tabs: &[Tab],
        cmds: &mut Vec<Cmd>,
    ) {
        let left = r.left() + 10.;
        let top = r.top() + 10.;
        let width = r.width() - 20.;
        let keyboard = ui.is_enabled() && !egui::Popup::is_any_open(ui.ctx());
        let pressed = |key| keyboard && ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let up = pressed(Key::ArrowUp);
        let down = pressed(Key::ArrowDown);
        let enter = pressed(Key::Enter);
        if pressed(Key::Escape) {
            self.reset_filters();
        }
        if keyboard
            && ui
                .ctx()
                .input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
        {
            self.focus = true;
        }
        let field = box_at(left, top, width, 31.);
        ui.painter().rect_filled(field, 5, p.bg);
        icon(
            ui,
            field.left_center() + vec2(15., 0.),
            "\u{e721}",
            14.,
            p.muted,
        );
        let response = ui.put(
            box_at(left + 28., top + 1., width - 53., 29.),
            TextEdit::singleline(&mut self.search)
                .id_salt("repo_query")
                .hint_text("Find by name or path")
                .frame(false)
                .desired_width(width - 53.)
                .margin(Margin::symmetric(1, 6)),
        );
        if keyboard && std::mem::take(&mut self.focus) {
            response.request_focus();
        }
        if response.changed() {
            self.reveal = true;
        }
        ui.painter().rect_stroke(
            field,
            5,
            (1., if response.has_focus() { p.blue } else { p.line }),
            StrokeKind::Inside,
        );
        if !self.search.is_empty()
            && glyph_button(
                ui,
                box_at(field.right() - 24., top + 4., 21., 23.),
                "clear_query",
                "\u{e711}",
                "Clear search",
                p,
            )
        {
            self.search.clear();
            self.focus = true;
            self.reveal = true;
        }
        let mut x = left;
        for (label, filter, part) in [
            ("All", Filter::All, 0.13),
            ("Recent", Filter::Recent, 0.23),
            ("Pinned", Filter::Pinned, 0.23),
            ("Open", Filter::Open, 0.18),
            ("On disk", Filter::Disk, 0.23),
        ] {
            let tab = box_at(x, top + 39., width * part - 1., 26.);
            let active = self.filter == filter;
            if hit(ui, tab, ("filter", label), p, active).clicked() {
                self.filter = filter;
                self.reveal = true;
            }
            text(
                ui,
                tab.center(),
                Align2::CENTER_CENTER,
                label,
                12.5,
                if active { p.blue } else { p.text },
            );
            x += width * part;
        }

        let location = box_at(left, top + 70., width - 29., 26.);
        let drop = hit(ui, location, "locations", p, false);
        icon(
            ui,
            location.left_center() + vec2(10., 0.),
            "\u{e8da}",
            13.,
            p.muted,
        );
        let scope = self
            .folder
            .as_deref()
            .map(repo_name)
            .unwrap_or_else(|| "All locations".into());
        clipped(ui, location.shrink2(vec2(23., 0.)), &scope, p.muted, false);
        icon(
            ui,
            location.right_center() - vec2(12., 0.),
            "\u{e70d}",
            10.,
            p.muted,
        );
        egui::Popup::menu(&drop).show(|ui| {
            ui.set_min_width(235.);
            if ui
                .selectable_label(self.folder.is_none(), "All locations")
                .clicked()
            {
                self.folder = None;
                self.reveal = true;
                ui.close();
            }
            let mut folders: BTreeSet<_> = cfg.scan_roots.iter().cloned().collect();
            for entry in &self.entries {
                if let Some(parent) = entry.path.parent() {
                    folders.insert(parent.to_owned());
                }
            }
            let mut forget = None;
            ScrollArea::vertical().max_height(270.).show(ui, |ui| {
                for folder in folders {
                    ui.horizontal(|ui| {
                        let label = folder.to_string_lossy();
                        if ui
                            .add_sized(
                                [285., 24.],
                                Button::selectable(
                                    self.folder.as_ref() == Some(&folder),
                                    label.as_ref(),
                                )
                                .truncate(),
                            )
                            .on_hover_text(label.as_ref())
                            .clicked()
                        {
                            self.folder = Some(folder.clone());
                            self.reveal = true;
                            ui.close();
                        }
                        if cfg.scan_roots.contains(&folder)
                            && ui
                                .small_button("×")
                                .on_hover_text("Stop scanning this folder")
                                .clicked()
                        {
                            forget = Some(folder);
                            ui.close();
                        }
                    });
                }
            });
            if let Some(folder) = forget {
                cfg.scan_roots.retain(|p| p != &folder);
                self.folder = None;
                self.refresh = true;
            }
        });
        if glyph_button(
            ui,
            box_at(r.right() - 35., top + 70., 25., 26.),
            "rescan",
            "\u{e72c}",
            "Refresh list and repository details   F5",
            p,
        ) {
            self.refresh = true;
        }

        let visible = self.visible();
        let pos = visible
            .iter()
            .position(|&i| self.selected.as_ref() == Some(&self.entries[i].path));
        let current = pos.unwrap_or(0);
        let index = if down {
            (current + 1).min(visible.len().saturating_sub(1))
        } else if up {
            current.saturating_sub(1)
        } else {
            current
        };
        let selected = visible.get(index).map(|&i| self.entries[i].path.clone());
        if selected != self.selected {
            self.select(selected);
        }
        if enter {
            let direct = PathBuf::from(self.search.trim().trim_matches('"'));
            if direct.is_absolute() {
                cmds.push(Cmd::Path(direct));
            } else if let Some(path) = &self.selected {
                cmds.push(Cmd::Path(path.clone()));
            }
        }

        let list = box_at(left - 3., top + 102., width + 8., r.height() - 161.);
        let mut pin = None;
        let mut forget = None;
        let mut next = None;
        surface(ui, list, Color32::TRANSPARENT, "repo_list", |ui| {
            if visible.is_empty() {
                let tip = if self.scan.is_some() {
                    "Looking for repositories…"
                } else if !self.search.is_empty() {
                    "No matching repositories"
                } else {
                    match self.filter {
                        Filter::Pinned => "Pin a repository to keep it here",
                        Filter::Open => "No open repositories",
                        Filter::Disk => "No repositories found in scanned folders",
                        Filter::Recent => "No recent repositories",
                        Filter::All => "No repositories in this location",
                    }
                };
                text(ui, list.center(), Align2::CENTER_CENTER, tip, 12.5, p.muted);
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.;
            ui.spacing_mut().scroll.bar_width = 5.0;
            ui.spacing_mut().scroll.floating_allocated_width = 6.;
            let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
            if std::mem::take(&mut self.reveal) {
                scroll = scroll
                    .vertical_scroll_offset((index as f32 * 48. - list.height() * 0.4).max(0.));
            }
            scroll.show_rows(ui, 48., visible.len(), |ui, range| {
                for i in range {
                    let entry = &self.entries[visible[i]];
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
                    let row = row.shrink2(vec2(0., 1.));
                    let body = box_at(row.left(), row.top(), row.width() - 28., row.height());
                    let resp = ui
                        .interact(body, ui.id().with(&entry.path), Sense::click())
                        .on_hover_cursor(CursorIcon::PointingHand);
                    if i == index || resp.hovered() {
                        ui.painter().rect_filled(
                            row,
                            5,
                            if i == index { p.select } else { p.hover },
                        );
                    }
                    icon(
                        ui,
                        row.left_center() + vec2(18., 0.),
                        "\u{e8ad}",
                        16.,
                        if i == index { p.blue } else { p.muted },
                    );
                    let start = row.left() + 35.;
                    let width = body.right() - start - 14.;
                    let name = clipped(
                        ui,
                        box_at(start, row.top() + 3., width, 21.),
                        &entry.name,
                        p.text,
                        true,
                    );
                    if entry.open {
                        ui.painter().circle_filled(
                            pos2(name.right() + 7., name.center().y),
                            3.,
                            p.green,
                        );
                    }
                    let mut path = egui::text::LayoutJob::simple_singleline(
                        short_folder(&entry.folder, width),
                        FontId::proportional(11.5),
                        p.muted,
                    );
                    path.wrap.max_rows = 1;
                    path.wrap.max_width = width;
                    path.wrap.break_anywhere = true;
                    let g = ui.painter().layout_job(path);
                    ui.painter()
                        .galley(pos2(start, row.top() + 25.), g, p.muted);
                    if double_click(&resp, &entry.path) {
                        cmds.push(Cmd::Path(entry.path.clone()));
                    } else if resp.clicked() {
                        next = Some(entry.path.clone());
                    }
                    resp.context_menu(|ui| {
                        if ui
                            .button(if entry.open {
                                "Switch to tab"
                            } else {
                                "Open repository"
                            })
                            .clicked()
                        {
                            cmds.push(Cmd::Path(entry.path.clone()));
                            ui.close();
                        }
                        if ui.button("Copy path").clicked() {
                            ui.ctx()
                                .copy_text(entry.path.to_string_lossy().into_owned());
                            ui.close();
                        }
                        if ui
                            .button(if entry.pinned {
                                "Unpin"
                            } else {
                                "Pin repository"
                            })
                            .clicked()
                        {
                            pin = Some(entry.path.clone());
                            ui.close();
                        }
                        if entry.recent && ui.button("Remove from Recent").clicked() {
                            forget = Some(entry.path.clone());
                            ui.close();
                        }
                    });
                    resp.on_hover_text(entry.path.to_string_lossy());
                    if entry.pinned || ui.rect_contains_pointer(row) {
                        let area = box_at(body.right(), row.center().y - 12., 25., 24.);
                        let toggle = hit(ui, area, ("pin", &entry.path), p, false);
                        icon(
                            ui,
                            area.center(),
                            "\u{e718}",
                            13.,
                            if entry.pinned { p.blue } else { p.muted },
                        );
                        if toggle
                            .on_hover_text(if entry.pinned { "Unpin" } else { "Pin to top" })
                            .clicked()
                        {
                            pin = Some(entry.path.clone());
                        }
                    }
                }
            });
        });
        if let Some(path) = next {
            self.select(Some(path));
            self.reveal = false;
        }
        if let Some(path) = pin {
            self.toggle_pin(&path, cfg);
            self.populate(cfg, tabs);
            self.reveal = true;
        }
        if let Some(path) = forget {
            cfg.recent.retain(|p| p != &path);
            self.populate(cfg, tabs);
        }
        let foot = box_at(left, r.bottom() - 39., width, 30.);
        ui.painter()
            .hline(r.x_range(), foot.top() - 7., (1., p.line));
        let status = if self.scan.is_some() {
            "Scanning…".into()
        } else if self.found.limited {
            format!("{} · Scan limited", visible.len())
        } else {
            format!("{} repos", visible.len())
        };
        text(
            ui,
            foot.left_center(),
            Align2::LEFT_CENTER,
            &status,
            11.5,
            p.muted,
        );
        if button(
            ui,
            box_at(foot.right() - 126., foot.top(), 126., 29.),
            "Scan folder…",
            "\u{e8b7}",
            false,
            p,
        )
        .clicked()
            && let Some(folder) = rfd::FileDialog::new()
                .set_title("Find Git repositories in a folder")
                .pick_folder()
        {
            if !cfg.scan_roots.contains(&folder) {
                cfg.scan_roots.push(folder.clone());
            }
            self.reset_filters();
            self.folder = Some(folder);
            self.refresh = true;
        }
    }
}

// Keep the differentiating end of a path visible when several checkouts share a prefix.
fn short_folder(path: &str, width: f32) -> String {
    let limit = (width / 6.6) as usize;
    if path.chars().count() <= limit {
        return path.into();
    }
    let prefix = path.split('/').next().unwrap_or("");
    let room = limit.saturating_sub(prefix.chars().count() + 3);
    let mut tail = "";
    for (i, _) in path.rmatch_indices('/') {
        let next = &path[i + 1..];
        if next.chars().count() > room {
            break;
        }
        tail = next;
    }
    if tail.is_empty() {
        let start = path
            .char_indices()
            .rev()
            .nth(room.saturating_sub(1))
            .map_or(0, |(i, _)| i);
        tail = &path[start..];
    }
    format!("{prefix}/…/{tail}")
}
