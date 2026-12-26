use super::*;
#[derive(Debug)]
pub(super) enum Row {
    Folder(String, usize, bool),
    File(usize, usize),
}
impl Tab {
    pub(super) fn rebuild(&mut self, tree: bool) {
        self.hidden_count = 0;
        self.hidden_staged = false;
        self.flat = Default::default();
        let filter = self.changes_filter.to_lowercase();
        let mut folders: [BTreeSet<String>; 2] = Default::default();
        for (i, c) in self.changes.iter().enumerate() {
            if !c.conflict && self.hidden.contains(&c.path) {
                self.hidden_count += 1;
                self.hidden_staged |= c.index != ' ';
                continue;
            }
            if !filter.is_empty() && !c.path.to_lowercase().contains(&filter) {
                continue;
            }
            for (j, state) in [c.worktree, c.index].into_iter().enumerate() {
                if state == ' ' {
                    continue;
                }
                let mut level = 0;
                let mut skip = false;
                if tree {
                    for (slash, _) in c.path.match_indices('/') {
                        let key = &c.path[..slash];
                        let open = !filter.is_empty() || !self.collapsed.contains(key);
                        if !folders[j].contains(key) {
                            folders[j].insert(key.into());
                            self.flat[j].push(Row::Folder(key.into(), level, open));
                        }
                        if !open {
                            skip = true;
                            break;
                        }
                        level += 1;
                    }
                }
                if !skip {
                    self.flat[j].push(Row::File(i, level))
                }
            }
        }
    }
    pub(super) fn paths(&self, staged: bool, selected: bool, folder: Option<&str>) -> Vec<String> {
        let filter = self.changes_filter.to_lowercase();
        let mut paths = BTreeSet::new();
        for c in &self.changes {
            if (if staged { c.index } else { c.worktree }) == ' '
                || (!c.conflict && self.hidden.contains(&c.path))
                || selected && !self.selected.contains(&c.path)
            {
                continue;
            }
            if !filter.is_empty() && !c.path.to_lowercase().contains(&filter) {
                continue;
            }
            if folder.is_some_and(|d| !c.path.strip_prefix(d).is_some_and(|s| s.starts_with('/'))) {
                continue;
            }
            paths.insert(c.path.clone());
            if staged && c.index == 'R' && !c.old.is_empty() {
                paths.insert(c.old.clone());
            }
        }
        paths.into_iter().collect()
    }
    pub(super) fn stage(
        &self,
        staged: bool,
        selected: bool,
        folder: Option<&str>,
        cmds: &mut Vec<Cmd>,
    ) {
        let paths = self.paths(staged, selected, folder);
        if !paths.is_empty() {
            cmds.push(Cmd::Run(Job::stage(paths, !staged)))
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn file_list(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        staged: bool,
        cfg: &mut Config,
        p: Palette,
        pool: &Pool,
        cmds: &mut Vec<Cmd>,
    ) {
        let side = staged as usize;
        let title = if staged { "Staged" } else { "Unstaged" };
        let verb = if staged { "Unstage" } else { "Stage" };
        surface(ui, rect, p.bg, title, |ui| {
            let x = rect.left();
            let y = rect.top();
            icon(
                ui,
                pos2(x + 16., y + 13.),
                if staged { "\u{e73e}" } else { "\u{e8b7}" },
                13.,
                p.muted,
            );
            text(
                ui,
                pos2(x + 31., y + 13.),
                Align2::LEFT_CENTER,
                title,
                13.,
                p.text,
            );
            if glyph_button(
                ui,
                box_at(rect.right() - 28., y + 2., 24., 22.),
                "all",
                if staged { "\u{e70e}" } else { "\u{e70d}" },
                &format!("{verb} all visible files"),
                p,
            ) {
                self.stage(staged, false, None, cmds)
            }
            let enabled = self.staged == staged && !self.selected.is_empty();
            let button = box_at(rect.right() - 96., y + 2., 65., 22.);
            let resp = hit(ui, button, "single", p, false);
            text(
                ui,
                button.center(),
                Align2::CENTER_CENTER,
                verb,
                12.5,
                if enabled {
                    p.blue
                } else {
                    p.muted.gamma_multiply(0.6)
                },
            );
            if enabled && resp.clicked() {
                self.stage(staged, true, None, cmds)
            }
            let body = box_at(x, y + 27., rect.width(), rect.height() - 27.);
            let mut toggle = None;
            let mut select = None;
            let mut hide = Vec::new();
            surface(ui, body, p.bg, "list", |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, 24., self.flat[side].len(), |ui, range| {
                        for idx in range {
                            let (r, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 24.),
                                Sense::hover(),
                            );
                            let item = &self.flat[side][idx];
                            match item {
                                Row::Folder(key, level, open) => {
                                    let xx = x + (*level).min(7) as f32 * 17. + 14.;
                                    let resp = hit(ui, r, (idx, "f"), p, false);
                                    icon(
                                        ui,
                                        pos2(xx, r.center().y),
                                        if *open { "\u{e70d}" } else { "\u{e76c}" },
                                        10.,
                                        p.text,
                                    );
                                    icon(
                                        ui,
                                        pos2(xx + 17., r.center().y),
                                        if *open { "\u{e838}" } else { "\u{e8b7}" },
                                        14.,
                                        p.gold,
                                    );
                                    clipped(
                                        ui,
                                        box_at(xx + 30., r.top(), r.right() - xx - 32., 24.),
                                        key.rsplit('/').next().unwrap_or(key),
                                        p.text,
                                        false,
                                    );
                                    if resp.clicked() {
                                        toggle = Some(key.clone())
                                    }
                                    resp.context_menu(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4., 3.);
                                        if ui.button(format!("{verb} folder")).clicked() {
                                            self.stage(staged, false, Some(key), cmds);
                                            ui.close()
                                        }
                                        if ui.button("Hide from Local Changes").clicked() {
                                            hide = self.paths(staged, false, Some(key));
                                            ui.close()
                                        }
                                    });
                                }
                                Row::File(i, level) => {
                                    let c = &self.changes[*i];
                                    let xx = x + (*level).min(7) as f32 * 17. + 28.;
                                    let active =
                                        staged == self.staged && self.selected.contains(&c.path);
                                    let resp =
                                        hit(ui, r, (*i, "path"), p, active).on_hover_text(&c.path);
                                    let code = if staged { c.index } else { c.worktree };
                                    let color = match code {
                                        'A' | '?' => p.green,
                                        'U' | 'D' => p.red,
                                        'R' => p.gold,
                                        _ => p.blue,
                                    };
                                    let tag = box_at(xx - 7., r.top() + 5., 15., 15.);
                                    ui.painter().rect_filled(tag, 2, color.gamma_multiply(0.17));
                                    text(
                                        ui,
                                        tag.center(),
                                        Align2::CENTER_CENTER,
                                        &code.to_string(),
                                        11.,
                                        color,
                                    );
                                    let label = if cfg.tree {
                                        c.path.rsplit('/').next().unwrap_or(&c.path)
                                    } else {
                                        &c.path
                                    };
                                    clipped(
                                        ui,
                                        box_at(xx + 15., r.top(), r.right() - xx - 18., 24.),
                                        label,
                                        p.text,
                                        false,
                                    );
                                    if resp.clicked() || resp.secondary_clicked() && !active {
                                        select = Some((
                                            *i,
                                            idx,
                                            ui.input(|i| i.modifiers),
                                            double_click(&resp, (&c.path, staged)),
                                        ));
                                    }
                                    resp.context_menu(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4., 3.);
                                        let paths = if active {
                                            self.paths(staged, true, None)
                                        } else {
                                            let mut v = vec![c.path.clone()];
                                            if staged && c.index == 'R' {
                                                v.push(c.old.clone())
                                            }
                                            v
                                        };
                                        if ui.button(verb).clicked() {
                                            cmds.push(Cmd::Run(Job::stage(paths.clone(), !staged)));
                                            ui.close()
                                        }
                                        if c.conflict {
                                            if ui.button("Resolve conflicts…").clicked() {
                                                cmds.push(Cmd::Resolve(c.path.clone()));
                                                ui.close()
                                            }
                                            history::action_menu(
                                                ui,
                                                cmds,
                                                &[Action::Ours, Action::Theirs],
                                                &c.path,
                                            )
                                        } else if !staged {
                                            history::action_menu(
                                                ui,
                                                cmds,
                                                if code == '?' {
                                                    &[Action::DeleteFile]
                                                } else {
                                                    &[Action::Discard]
                                                },
                                                &c.path,
                                            )
                                        }
                                        if !c.conflict
                                            && ui.button("Hide from Local Changes").clicked()
                                        {
                                            hide = paths;
                                            ui.close()
                                        }
                                        ui.separator();
                                        if ui.button("Copy path").clicked() {
                                            ui.ctx().copy_text(c.path.clone());
                                            ui.close()
                                        }
                                        if ui.button("File history").clicked() {
                                            cmds.push(Cmd::FileHistory(c.path.clone()));
                                            ui.close()
                                        }
                                        if ui.button("Blame").clicked() {
                                            cmds.push(Cmd::Blame(String::new(), c.path.clone()));
                                            ui.close()
                                        }
                                    });
                                }
                            }
                        }
                    });
            });
            if let Some((i, idx, m, double)) = select {
                let c = &self.changes[i];
                if self.staged != staged || !(m.command || m.shift) {
                    self.selected.clear()
                }
                if m.shift
                    && let Some(anchor) = &self.local_file
                    && let Some(k) = self.flat[side].iter().position(
                        |r| matches!(r,Row::File(n,_) if self.changes[*n].path==anchor.path),
                    )
                {
                    for row in &self.flat[side][k.min(idx)..=k.max(idx)] {
                        if let Row::File(n, _) = row {
                            self.selected.insert(self.changes[*n].path.clone());
                        }
                    }
                }
                self.staged = staged;
                if m.command && self.selected.remove(&c.path) {
                    self.local_file = None;
                    self.clear_file()
                } else {
                    self.selected.insert(c.path.clone());
                    let mode = if staged {
                        "staged"
                    } else if c.worktree == '?' {
                        "untracked"
                    } else {
                        "unstaged"
                    };
                    self.show_file(pool, File::new(mode, "", c));
                    if double {
                        self.stage(staged, true, None, cmds)
                    }
                }
            }
            if let Some(key) = toggle {
                if !self.collapsed.remove(&key) {
                    self.collapsed.insert(key);
                }
                self.rebuild(cfg.tree);
            }
            if !hide.is_empty() {
                self.hide(hide, cfg)
            }
        });
    }
    fn hide(&mut self, paths: Vec<String>, cfg: &mut Config) {
        self.hidden.extend(paths);
        cfg.hidden.insert(self.root.clone(), self.hidden.clone());
        self.selected.clear();
        self.local_file = None;
        self.clear_file();
        self.rebuild(cfg.tree);
    }
    pub(super) fn local(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        cfg: &mut Config,
        p: Palette,
        pool: &Pool,
        cmds: &mut Vec<Cmd>,
    ) {
        let w = cfg.file_width.clamp(213., (r.width() - 295.).max(213.));
        let (x, y) = (r.left(), r.top());
        let h = cfg.commit_h.clamp(105., (r.height() - 150.).max(105.));
        split(
            ui,
            box_at(x + w, y, 6., r.height()),
            "file_size",
            true,
            &mut cfg.file_width,
            213.,
            r.width() - 295.,
            1.,
            p,
        );
        let right = x + w + 6.;
        let rw = r.right() - right;
        split(
            ui,
            box_at(right, r.bottom() - h - 6., rw, 6.),
            "msg_size",
            false,
            &mut cfg.commit_h,
            105.,
            r.height() - 150.,
            -1.,
            p,
        );
        surface(ui, box_at(x, y, w, 32.), p.bg, "filter", |ui| {
            let response = ui.put(
                box_at(x + 6., y + 4., w - 70., 24.),
                TextEdit::singleline(&mut self.changes_filter)
                    .desired_width(w - 70.)
                    .hint_text("Filter changes…"),
            );
            if std::mem::take(&mut self.focus_search) {
                response.request_focus()
            }
            if response.changed() {
                self.rebuild(cfg.tree)
            }
            if glyph_button(
                ui,
                box_at(x + w - 58., y + 4., 24., 24.),
                "hide",
                "\u{ed1a}",
                "Hide selected paths",
                p,
            ) {
                self.hide(self.selected.iter().cloned().collect(), cfg)
            }
            if glyph_button(
                ui,
                box_at(x + w - 30., y + 4., 26., 24.),
                "tree",
                "\u{e8fd}",
                "Tree / full paths",
                p,
            ) {
                cfg.tree = !cfg.tree;
                self.rebuild(cfg.tree);
            }
        });
        let extra = if self.hidden.is_empty() {
            0.
        } else if self.hidden_open {
            111.
        } else {
            30.
        };
        let total = r.height() - 44. - extra;
        let h1 = (total * cfg.stage_ratio).round();
        self.file_list(ui, box_at(x, y + 38., w, h1), false, cfg, p, pool, cmds);
        split(
            ui,
            box_at(x, y + 38. + h1, w, 6.),
            "stage_size",
            false,
            &mut cfg.stage_ratio,
            0.2,
            0.8,
            total,
            p,
        );
        if extra > 0. {
            let slot = box_at(x, y + 44. + h1, w, extra - 4.);
            surface(ui, slot, p.soft, "hidden", |ui| {
                let mut show = None;
                ui.horizontal(|ui| {
                    if ui
                        .button(format!(
                            "{}  Hidden ({})",
                            if self.hidden_open { "−" } else { "+" },
                            self.hidden.len()
                        ))
                        .clicked()
                    {
                        self.hidden_open = !self.hidden_open
                    }
                    if ui.link("Show all").clicked() {
                        show = Some(String::new())
                    }
                });
                if self.hidden_open {
                    ScrollArea::vertical().show(ui, |ui| {
                        for path in &self.hidden {
                            ui.horizontal(|ui| {
                                if ui.link("Show").clicked() {
                                    show = Some(path.clone())
                                }
                                ui.add(Label::new(path).truncate())
                            });
                        }
                    });
                }
                if let Some(s) = show {
                    if s.is_empty() {
                        self.hidden.clear()
                    } else {
                        self.hidden.remove(&s);
                    }
                    self.hide(vec![], cfg)
                }
            });
        }
        self.file_list(
            ui,
            box_at(x, y + 44. + h1 + extra, w, total - h1),
            true,
            cfg,
            p,
            pool,
            cmds,
        );
        self.preview_ui(ui, box_at(right, y, rw, r.height() - h - 6.), p, cfg, cmds);
        let msg = box_at(right, r.bottom() - h, rw, h);
        surface(ui, msg, p.bg, "commit_box", |ui| {
            text(
                ui,
                msg.left_top() + vec2(11., 14.),
                Align2::LEFT_CENTER,
                "Commit message",
                13.,
                p.text,
            );
            text(
                ui,
                msg.right_top() + vec2(-12., 14.),
                Align2::RIGHT_CENTER,
                &format!(
                    "{} / 72",
                    self.message.lines().next().unwrap_or("").chars().count()
                ),
                12.,
                p.muted,
            );
            let editor = box_at(right + 8., msg.top() + 27., rw - 16., h - 65.);
            let resp = ui.put(
                editor,
                TextEdit::multiline(&mut self.message)
                    .hint_text("Write a summary…")
                    .min_size(editor.size())
                    .desired_width(editor.width())
                    .font(FontId::monospace(13.))
                    .margin(Margin::symmetric(7, 5)),
            );
            if std::mem::take(&mut self.focus_message) {
                resp.request_focus()
            }
            let row = box_at(right + 9., r.bottom() - 34., rw - 17., 31.);
            let mut child = ui.new_child(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            let enabled = !self.busy() && (!self.message.trim().is_empty() || self.amend);
            if rw > 350.
                && child
                    .add_enabled(enabled, Button::new("Commit & Push"))
                    .clicked()
            {
                cmds.push(Cmd::Commit(true))
            }
            if child
                .add_enabled(
                    enabled,
                    Button::new(RichText::new("Commit").color(Color32::WHITE)).fill(p.blue),
                )
                .clicked()
            {
                cmds.push(Cmd::Commit(false))
            }
            child.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.checkbox(&mut self.amend, "Amend");
            });
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hidden_conflict_and_rename() {
        let mut tab = Tab::default();
        for (path, index, worktree, conflict) in [
            ("a/1", 'M', 'M', false),
            ("a/2", ' ', 'U', true),
            ("b", 'R', ' ', false),
        ] {
            tab.changes.push(Change {
                path: path.into(),
                worktree,
                index,
                old: "prev".into(),
                conflict,
            });
            if path.starts_with('a') {
                tab.hidden.insert(path.into());
            }
        }
        tab.rebuild(true);
        assert!(tab.hidden_staged);
        assert_eq!(tab.paths(false, false, None), vec!["a/2"]);
        assert_eq!(tab.paths(true, false, None), vec!["b", "prev"]);
    }
}
