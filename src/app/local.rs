use super::*;
#[derive(Debug)]
pub(super) enum Row {
    Folder(String, usize, bool),
    File(usize, usize),
}

// The actionable selection remains a snapshot of concrete changed paths. Never
// pass a directory to Git: a new, filtered or hidden file must not be staged.
#[derive(Default)]
pub(super) struct TreePick {
    folders: BTreeSet<String>,
    anchor: Option<(String, bool)>,
    staged_closed: BTreeSet<String>,
    filtered_closed: [BTreeSet<String>; 2],
    filter: String,
}

impl TreePick {
    fn covers(&self, key: &str) -> bool {
        self.folders.contains(key)
            || key
                .match_indices('/')
                .any(|(i, _)| self.folders.contains(&key[..i]))
    }
}

fn selectable_file(c: &Change, staged: bool, filter: &str, hidden: &BTreeSet<String>) -> bool {
    !c.conflict
        && (if staged { c.index } else { c.worktree }) != ' '
        && !hidden.contains(&c.path)
        && (filter.is_empty() || c.path.to_lowercase().contains(filter))
}

fn under(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|tail| tail.starts_with('/'))
}

#[cfg(test)]
mod tree_tests {
    use super::*;

    fn item(path: &str, worktree: char, index: char) -> Change {
        Change {
            path: path.into(),
            worktree,
            index,
            conflict: worktree == 'U',
            ..Default::default()
        }
    }

    #[test]
    fn folder_actions_are_limited_to_matching_non_conflict_paths() {
        let mut tab = Tab {
            page: Page::Local,
            changes_filter: "PNG".into(),
            changes: vec![
                item("assets/images/a.png", 'M', 'M'),
                item("assets/images/b.png", '?', ' '),
                item("assets/images/c.txt", 'M', ' '),
                item("assets/images/d.png", 'U', ' '),
                item("assets/images/e.png", 'M', ' '),
                item("assets2/z.png", 'M', ' '),
            ],
            ..Default::default()
        };
        tab.hidden.insert("assets/images/e.png".into());
        tab.rebuild(true);
        tab.pick_row(false, 1, Modifiers::NONE);
        assert_eq!(
            tab.paths(false, true, None),
            vec!["assets/images/a.png", "assets/images/b.png"]
        );
        tab.toggle_folder("assets".into(), false, true);
        assert!(matches!(tab.flat[0][0], Row::Folder(_, _, false)));
        assert!(tab.tree_pick.folders.contains("assets/images"));
        assert!(matches!(tab.flat[1][0], Row::Folder(_, _, true)));
        assert_eq!(tab.selected.len(), 2);
        let mut cfg = Config::default();
        tab.hide(tab.selected.iter().cloned().collect(), &mut cfg);
        assert!(tab.selected.is_empty());
        assert_eq!(tab.hidden.len(), 3);
        assert!(!tab.hidden.contains("assets/images/d.png"));
        assert_eq!(
            tab.paths(false, false, None),
            vec!["assets/images/d.png", "assets2/z.png"]
        );
        tab.changes_filter.clear();
        tab.rebuild(true);
        assert!(matches!(tab.flat[0][0], Row::Folder(_, _, true)));
    }

    #[test]
    fn staged_renames_and_modifier_clicks_use_concrete_paths() {
        let mut rename = item("a/a.txt", 'M', 'R');
        rename.old = "old/name.txt".into();
        let mut tab = Tab {
            changes: vec![
                rename,
                item("a/b.txt", 'M', ' '),
                item("a/c.txt", 'M', ' '),
                item("b/d.txt", 'M', 'M'),
            ],
            ..Default::default()
        };
        tab.rebuild(true);
        tab.pick_row(true, 0, Modifiers::NONE);
        assert_eq!(tab.paths(true, true, None), vec!["a/a.txt", "old/name.txt"]);
        tab.pick_row(false, 1, Modifiers::NONE);
        tab.pick_row(false, 3, Modifiers::SHIFT);
        assert_eq!(tab.selected.len(), 3);
        tab.pick_row(false, 2, Modifiers::SHIFT);
        assert_eq!(tab.selected.len(), 2);
        tab.pick_row(false, 4, Modifiers::COMMAND);
        assert_eq!(tab.selected.len(), 3);
        tab.pick_row(false, 4, Modifiers::COMMAND);
        assert_eq!(tab.paths(false, true, None), vec!["a/a.txt", "a/b.txt"]);
    }

    #[test]
    fn local_lists_and_diff_have_separate_scrollbars_only_on_overflow() {
        for dark in [false, true] {
            let ctx = Context::default();
            crate::style::fonts(&ctx);
            crate::style::setup(&ctx, dark, false);
            let p = Palette::new(dark);
            let pool = Pool::new(ctx.clone());
            let mut cfg = Config::default();
            let mut tab = Tab {
                page: Page::Local,
                changes: (0..80)
                    .map(|i| item(&format!("file-{i}.gd"), 'M', 'M'))
                    .collect(),
                ..Default::default()
            };
            tab.rebuild(cfg.tree);
            let mut diff = redgit::diff::DiffView::default();
            let patch = format!(
                "@@ -1 +1,101 @@\n-old\n+{}\n{}",
                "x".repeat(240),
                "+new\n".repeat(100)
            );
            diff.set("file-0.gd", &patch, "unstaged");
            tab.view = Some(Preview::Diff(Box::new(diff), patch.len()));
            let mut draw = |tab: &mut Tab| {
                let frame = ctx.run(
                    RawInput {
                        screen_rect: Some(box_at(0., 0., 1024., 640.)),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            tab.local(ui, ui.max_rect(), &mut cfg, p, &pool, &mut Vec::new());
                        });
                    },
                );
                frame
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        Shape::Rect(r) if r.fill == p.muted.lerp_to_gamma(p.bg, 0.28) => {
                            Some(r.rect)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            };
            draw(&mut tab);
            let bars = draw(&mut tab);
            let mut vertical: Vec<_> = bars.iter().filter(|r| r.width() == 8.).collect();
            vertical.sort_by_key(|r| (r.left() as i32, r.top() as i32));
            assert_eq!(vertical.len(), 3, "{bars:?}");
            assert_eq!(vertical[0].left(), vertical[1].left());
            assert!(vertical[0].bottom() < vertical[1].top());
            let horizontal = bars.iter().find(|r| r.height() == 8.).unwrap();
            assert!(horizontal.left() > vertical[1].right());
            assert!(horizontal.right() < vertical[2].left());

            tab.changes.truncate(1);
            tab.rebuild(false);
            tab.view = None;
            draw(&mut tab);
            assert!(draw(&mut tab).is_empty());
        }
    }

    #[test]
    fn cleanup_context_menu_uses_entire_selection_and_respects_filters() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        crate::style::setup(&ctx, false, false);
        let pool = Pool::new(ctx.clone());
        let mut tab = Tab {
            page: Page::Local,
            changes_filter: "png".into(),
            changes: vec![
                item("data/ui/a.png", '?', ' '),
                item("data/ui/b.png", '?', ' '),
                item("data/ui/c.png", 'M', 'M'),
                item("data/ui/d.png", 'U', ' '),
                item("data/ui/e.png", 'M', ' '),
                item("data/ui/skip.txt", '?', ' '),
                item("outside.png", '?', ' '),
            ],
            ..Default::default()
        };
        tab.hidden.insert("data/ui/e.png".into());
        tab.rebuild(true);
        tab.pick_row(false, 0, Modifiers::NONE);
        assert!((0..5).all(|i| tab.picked(false, i)));
        assert!(!tab.picked(false, 5));
        let selected = tab.cleanup_files(&tab.paths(false, true, None));
        assert_eq!(selected.tracked, ["data/ui/c.png"]);
        assert_eq!(selected.untracked, ["data/ui/a.png", "data/ui/b.png"]);
        let mut cfg = Config::default();
        let mut cmds = Vec::new();
        let mut draw = |events| {
            ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(box_at(0., 0., 720., 500.)),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        tab.file_list(
                            ui,
                            box_at(0., 0., 300., 300.),
                            false,
                            &mut cfg,
                            Palette::new(false),
                            &pool,
                            &mut cmds,
                        )
                    });
                },
            )
        };
        draw(vec![]);
        let mut press = |pos, button| {
            draw(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(vec![Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers: Modifiers::NONE,
                }]);
            }
            draw(vec![])
        };
        let menu = press(pos2(80., 87.), PointerButton::Secondary);
        let target = menu
            .shapes
            .iter()
            .find_map(|s| {
                if let Shape::Text(t) = &s.shape
                    && t.galley.text() == "Discard & delete (3)…"
                {
                    Some(t.pos + t.galley.size() / 2.)
                } else {
                    None
                }
            })
            .expect("right-clicking a selected file must offer a group action");
        press(target, PointerButton::Primary);
        assert!(
            matches!(cmds.as_slice(),[Cmd::Cleanup(files)] if files.tracked==selected.tracked && files.untracked==selected.untracked)
        );
    }

    #[test]
    fn cleanup_with_collapsed_folders_and_ctrl_deselect() {
        let mut tab = Tab {
            changes: vec![
                item("a/one", '?', ' '),
                item("b/two", 'M', ' '),
                item("c/three", '?', ' '),
                item("d/four", '?', ' '),
            ],
            ..Default::default()
        };
        for name in ["a", "b", "c"] {
            tab.collapsed.insert(name.into());
        }
        tab.rebuild(true);
        tab.pick_row(false, 0, Modifiers::NONE);
        tab.pick_row(false, 2, Modifiers::SHIFT);
        let files = tab.cleanup_files(&tab.paths(false, true, None));
        assert_eq!(files.tracked, ["b/two"]);
        assert_eq!(files.untracked, ["a/one", "c/three"]);
        tab.pick_row(false, 1, Modifiers::COMMAND);
        assert_eq!(tab.paths(false, true, None), ["a/one", "c/three"]);
    }

    #[test]
    fn local_folder_click_does_not_toggle_or_stage() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let pool = Pool::new(ctx.clone());
        let mut cfg = Config::default();
        let mut tab = Tab {
            page: Page::Local,
            changes: vec![item("textures/icon.png", 'M', ' ')],
            ..Default::default()
        };
        tab.rebuild(true);
        let frame = |tab: &mut Tab, cfg: &mut Config, events: Vec<Event>| {
            let screen = box_at(0., 0., 215., 210.);
            let mut cmds = Vec::new();
            let _ = ctx.run(
                RawInput {
                    events,
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        tab.file_list(
                            ui,
                            screen,
                            false,
                            cfg,
                            Palette::new(false),
                            &pool,
                            &mut cmds,
                        );
                    });
                },
            );
            assert!(cmds.is_empty(), "Folder clicks must never execute Git");
        };
        let click = |tab: &mut Tab, cfg: &mut Config, x: f32| {
            let pos = pos2(x, 39.);
            frame(tab, cfg, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                frame(
                    tab,
                    cfg,
                    vec![Event::PointerButton {
                        pos,
                        pressed,
                        button: PointerButton::Primary,
                        modifiers: Modifiers::NONE,
                    }],
                );
            }
            frame(tab, cfg, vec![]);
        };
        frame(&mut tab, &mut cfg, vec![]);
        click(&mut tab, &mut cfg, 72.);
        assert!(tab.tree_pick.folders.contains("textures"));
        assert_eq!(tab.flat[0].len(), 2);
        click(&mut tab, &mut cfg, 72.);
        assert_eq!(tab.flat[0].len(), 1);
        click(&mut tab, &mut cfg, 11.);
        assert_eq!(tab.flat[0].len(), 2);
        assert!(tab.selected.contains("textures/icon.png"));
        assert!(tab.file.is_none() && tab.local_file.is_none());
    }
}

impl Tab {
    fn clear_pick(&mut self) {
        self.selected.clear();
        self.tree_pick.folders.clear();
        self.tree_pick.anchor = None;
    }

    fn toggle_folder(&mut self, key: String, staged: bool, tree: bool) {
        let folded = if !self.changes_filter.is_empty() {
            &mut self.tree_pick.filtered_closed[staged as usize]
        } else if staged {
            &mut self.tree_pick.staged_closed
        } else {
            &mut self.collapsed
        };
        if !folded.remove(&key) {
            folded.insert(key);
        }
        self.rebuild(tree);
    }

    // Return only the file that should be previewed. Selecting a folder does
    // not choose an arbitrary file, and never starts a write operation.
    fn pick_row(&mut self, staged: bool, idx: usize, m: Modifiers) -> Option<usize> {
        let side = staged as usize;
        if self.staged != staged {
            self.clear_pick();
        }
        self.staged = staged;
        let row = self.flat[side].get(idx)?;
        let (path, file) = match row {
            Row::Folder(key, ..) => (key.clone(), None),
            Row::File(i, _) => (self.changes[*i].path.clone(), Some(*i)),
        };
        let anchor = if m.shift {
            self.tree_pick.anchor.as_ref().and_then(|(name, folder)| {
                self.flat[side].iter().position(|item| match item {
                    Row::Folder(dir, ..) => *folder && dir == name,
                    Row::File(i, _) => !folder && self.changes[*i].path == *name,
                })
            })
        } else {
            None
        };
        if !m.command {
            self.selected.clear();
            self.tree_pick.folders.clear();
        }
        if let Some(a) = anchor {
            let range = &self.flat[side][a.min(idx)..=a.max(idx)];
            if file.is_none() && matches!(self.flat[side][a], Row::Folder(..)) {
                // Shift between folders also includes collapsed rows. Resolve
                // all their current files in one pass, not once per folder.
                let mut dirs = BTreeSet::new();
                for item in range {
                    match item {
                        Row::Folder(dir, ..) => {
                            dirs.insert(dir.as_str());
                        }
                        Row::File(i, _) if !self.changes[*i].conflict => {
                            self.selected.insert(self.changes[*i].path.clone());
                        }
                        _ => {}
                    }
                }
                self.tree_pick
                    .folders
                    .extend(dirs.iter().map(|s| s.to_string()));
                let filter = &self.tree_pick.filter;
                for c in &self.changes {
                    if selectable_file(c, staged, filter, &self.hidden)
                        && c.path
                            .match_indices('/')
                            .any(|(i, _)| dirs.contains(&c.path[..i]))
                    {
                        self.selected.insert(c.path.clone());
                    }
                }
                return None;
            }
            for row in range {
                if let Row::File(i, _) = row
                    && !self.changes[*i].conflict
                {
                    self.selected.insert(self.changes[*i].path.clone());
                }
            }
        } else {
            self.tree_pick.anchor = Some((path.clone(), file.is_none()));
        }
        if let Some(i) = file {
            if m.command && !m.shift && self.selected.remove(&path) {
                self.tree_pick.folders.retain(|dir| !under(&path, dir));
                return None;
            }
            self.selected.insert(path);
            return Some(i);
        }
        if m.command && !m.shift && self.tree_pick.covers(&path) {
            self.tree_pick
                .folders
                .retain(|dir| dir != &path && !under(dir, &path) && !under(&path, dir));
            self.selected.retain(|file| !under(file, &path));
            return None;
        }
        self.tree_pick.folders.insert(path.clone());
        let filter = &self.tree_pick.filter;
        for c in &self.changes {
            if under(&c.path, &path) && selectable_file(c, staged, filter, &self.hidden) {
                self.selected.insert(c.path.clone());
            }
        }
        None
    }

    pub(super) fn rebuild(&mut self, tree: bool) {
        self.hidden_count = 0;
        self.hidden_staged = false;
        self.flat = Default::default();
        let filter = self.changes_filter.to_lowercase();
        if self.tree_pick.filter != filter {
            self.tree_pick.filtered_closed = Default::default();
            self.tree_pick.filter.clone_from(&filter);
            self.tree_pick.folders.clear();
            self.tree_pick.anchor = None;
            self.selected.retain(|s| s.to_lowercase().contains(&filter));
            if self
                .local_file
                .as_ref()
                .is_some_and(|file| !file.path.to_lowercase().contains(&filter))
            {
                self.local_file = None;
                if self.page == Page::Local {
                    self.clear_file();
                }
            }
        }
        let mut folders: [BTreeSet<&str>; 2] = Default::default();
        let folded = if filter.is_empty() {
            [&self.collapsed, &self.tree_pick.staged_closed]
        } else {
            [
                &self.tree_pick.filtered_closed[0],
                &self.tree_pick.filtered_closed[1],
            ]
        };
        for (i, c) in self.changes.iter().enumerate() {
            // A worktree refresh can turn a file into a conflict after a
            // folder click. Require explicit selection before staging it.
            if c.conflict && !self.tree_pick.folders.is_empty() {
                self.selected.remove(&c.path);
            }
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
                        let open = !folded[j].contains(key);
                        if folders[j].insert(key) {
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
        // Collapsing a parent only changes the drawn rows, not the selection.
        self.tree_pick.folders.retain(|dir| {
            folders[self.staged as usize].contains(dir.as_str())
                || self
                    .selected
                    .range(format!("{dir}/")..)
                    .next()
                    .is_some_and(|path| under(path, dir))
        });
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
            if folder.is_some_and(|d| c.conflict || !under(&c.path, d)) {
                continue;
            }
            paths.insert(c.path.clone());
            if staged && c.index == 'R' && !c.old.is_empty() {
                paths.insert(c.old.clone());
            }
        }
        paths.into_iter().collect()
    }

    fn picked(&self, staged: bool, idx: usize) -> bool {
        if self.staged != staged {
            return false;
        }
        match self.flat[staged as usize].get(idx) {
            Some(Row::File(i, _)) => self.selected.contains(&self.changes[*i].path),
            Some(Row::Folder(key, ..)) => self.tree_pick.covers(key),
            None => false,
        }
    }

    // Adjacent selected rows share an edge, including the intervening
    // levels of a selected folder. Never infer actionable files from paint.
    fn row_hit(&self, ui: &mut Ui, r: Rect, idx: usize, staged: bool, p: Palette) -> Response {
        let id = match &self.flat[staged as usize][idx] {
            Row::Folder(key, ..) => ("dir", key),
            Row::File(i, _) => ("path", &self.changes[*i].path),
        };
        let active = self.picked(staged, idx);
        if !active {
            return hit(ui, r, id, p, false);
        }
        let above = idx > 0 && self.picked(staged, idx - 1);
        let below = self.picked(staged, idx + 1);
        let top = if above { 0 } else { 4 };
        let bottom = if below { 0 } else { 4 };
        let mut band = r.shrink2(vec2(3., 0.));
        if !above {
            band.min.y += 1.
        }
        if !below {
            band.max.y -= 1.
        }
        ui.painter().rect_filled(
            band,
            CornerRadius {
                nw: top,
                ne: top,
                sw: bottom,
                se: bottom,
            },
            p.select,
        );
        ui.interact(r, ui.make_persistent_id(id), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
    }

    pub(super) fn cleanup_files(&self, paths: &[String]) -> Cleanup {
        let mut files = Cleanup::default();
        let wanted: std::collections::HashSet<_> = paths.iter().map(String::as_str).collect();
        for c in &self.changes {
            if c.worktree == ' '
                || c.conflict
                || !wanted.contains(c.path.as_str())
                || self.hidden.contains(&c.path)
                || self.refs.submodules.contains(&c.path)
                || c.path.ends_with('/')
            {
                continue;
            }
            if c.worktree == '?' {
                files.untracked.push(c.path.clone())
            } else {
                files.tracked.push(c.path.clone())
            }
        }
        files
    }

    fn cleanup_menu(&self, ui: &mut Ui, cmds: &mut Vec<Cmd>, paths: &[String]) {
        let files = self.cleanup_files(paths);
        if files.is_empty() {
            return;
        }
        ui.separator();
        let mut option = |verb: &str, count: usize| {
            let label = format!("{verb} ({count})…");
            let clicked = ui.add_enabled(!self.busy(), Button::new(label)).clicked();
            if clicked {
                ui.close();
            }
            clicked
        };
        if files.tracked.is_empty() || files.untracked.is_empty() {
            if option(files.verb(), files.len()) {
                cmds.push(Cmd::Cleanup(files));
            }
        } else if option("Discard changes", files.tracked.len()) {
            cmds.push(Cmd::Cleanup(Cleanup {
                tracked: files.tracked,
                ..Default::default()
            }));
        } else if option("Delete untracked", files.untracked.len()) {
            cmds.push(Cmd::Cleanup(Cleanup {
                untracked: files.untracked,
                ..Default::default()
            }));
        } else if option("Discard & delete", files.len()) {
            cmds.push(Cmd::Cleanup(files));
        }
    }

    pub(super) fn stage(
        &self,
        staged: bool,
        selected: bool,
        folder: Option<&str>,
        cmds: &mut Vec<Cmd>,
    ) {
        if self.busy() {
            return;
        }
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
            if enabled && (self.selected.len() > 1 || !self.tree_pick.folders.is_empty()) {
                let label = format!("{} selected", self.selected.len());
                let short = self.selected.len().to_string();
                text(
                    ui,
                    pos2(x + if staged { 82. } else { 101. }, y + 13.),
                    Align2::LEFT_CENTER,
                    if rect.width() >= 280. { &label } else { &short },
                    11.5,
                    p.muted,
                );
            }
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
                            let active = self.picked(staged, idx);
                            let resp = self.row_hit(ui, r, idx, staged, p);
                            match item {
                                Row::Folder(key, level, open) => {
                                    let origin = files::tree_origin(r, *level);
                                    let y = r.center().y;
                                    icon(
                                        ui,
                                        pos2(origin, y),
                                        if *open { "\u{e70d}" } else { "\u{e76c}" },
                                        10.,
                                        p.muted,
                                    );
                                    icon(
                                        ui,
                                        pos2(origin + 17., y),
                                        if *open { "\u{e838}" } else { "\u{e8b7}" },
                                        14.,
                                        p.gold,
                                    );
                                    files::tree_name(
                                        ui,
                                        r,
                                        origin,
                                        key.rsplit('/').next().unwrap_or(key),
                                        p.text,
                                    );
                                    let modifiers = ui.input(|i| i.modifiers);
                                    match files::folder_click(&resp, origin, key, modifiers) {
                                        files::FolderClick::Toggle => toggle = Some(key.clone()),
                                        files::FolderClick::Select => {
                                            select = Some((idx, modifiers, false))
                                        }
                                        files::FolderClick::None
                                            if resp.secondary_clicked() && !active =>
                                        {
                                            select = Some((idx, Modifiers::NONE, false));
                                        }
                                        _ => {}
                                    }
                                    resp.context_menu(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(4., 3.);
                                        let target = if active { None } else { Some(key.as_str()) };
                                        let paths = self.paths(staged, active, target);
                                        let label = if active {
                                            format!("{verb} selection")
                                        } else {
                                            format!("{verb} folder")
                                        };
                                        if ui
                                            .add_enabled(!paths.is_empty(), Button::new(label))
                                            .clicked()
                                        {
                                            cmds.push(Cmd::Run(Job::stage(paths.clone(), !staged)));
                                            ui.close()
                                        }
                                        if ui
                                            .add_enabled(
                                                !paths.is_empty(),
                                                Button::new("Hide from Local Changes"),
                                            )
                                            .clicked()
                                        {
                                            hide = paths.clone();
                                            ui.close()
                                        }
                                        if !staged {
                                            self.cleanup_menu(ui, cmds, &paths);
                                        }
                                        if ui.button("Copy relative path").clicked() {
                                            ui.ctx().copy_text(key.clone());
                                            ui.close();
                                        }
                                    });
                                    resp.on_hover_text(key);
                                }
                                Row::File(i, level) => {
                                    let c = &self.changes[*i];
                                    let origin = files::tree_origin(r, *level);
                                    let resp = resp.on_hover_text(&c.path);
                                    let code = if staged { c.index } else { c.worktree };
                                    let color = match code {
                                        'A' | '?' => p.green,
                                        'U' | 'D' => p.red,
                                        'R' => p.gold,
                                        _ => p.blue,
                                    };
                                    let center = pos2(origin + 17., r.center().y);
                                    let tag = Rect::from_center_size(center, vec2(16., 16.));
                                    ui.painter().rect_filled(tag, 3, color.gamma_multiply(0.17));
                                    initial(ui, center, &code.to_string(), 11., color);
                                    let label = if cfg.tree {
                                        c.path.rsplit('/').next().unwrap_or(&c.path)
                                    } else {
                                        &c.path
                                    };
                                    files::tree_name(ui, r, origin, label, p.text);
                                    if resp.clicked() {
                                        let modifiers = ui.input(|i| i.modifiers);
                                        let double = double_click(
                                            &resp,
                                            (&c.path, staged, modifiers.is_none()),
                                        );
                                        select = Some((
                                            idx,
                                            modifiers,
                                            double && modifiers.is_none() && !c.conflict,
                                        ));
                                    } else if resp.secondary_clicked() && !active {
                                        select = Some((idx, Modifiers::NONE, false));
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
                                            self.cleanup_menu(ui, cmds, &paths);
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
            if let Some((idx, modifiers, double)) = select {
                if let Some(i) = self.pick_row(staged, idx, modifiers) {
                    let c = &self.changes[i];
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
                } else {
                    self.local_file = None;
                    self.clear_file();
                }
            }
            if let Some(key) = toggle {
                self.toggle_folder(key, staged, cfg.tree);
            }
            if !hide.is_empty() {
                self.hide(hide, cfg)
            }
        });
    }
    fn hide(&mut self, paths: Vec<String>, cfg: &mut Config) {
        if !paths.is_empty() {
            let requested = paths.into_iter().collect::<BTreeSet<_>>();
            self.hidden.extend(
                self.changes
                    .iter()
                    .filter(|c| {
                        !c.conflict
                            && (if self.staged { c.index } else { c.worktree }) != ' '
                            && requested.contains(&c.path)
                            && (self.tree_pick.filter.is_empty()
                                || c.path.to_lowercase().contains(&self.tree_pick.filter))
                    })
                    .map(|c| c.path.clone()),
            );
        }
        cfg.hidden.insert(self.root.clone(), self.hidden.clone());
        self.clear_pick();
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
        let min_height = super::compose::minimum_height(ui);
        let h = cfg
            .commit_h
            .clamp(min_height, (r.height() - 150.).max(min_height));
        // Normalize old saved heights so the drag handle starts where it is drawn.
        if cfg.commit_h < min_height {
            cfg.commit_h = min_height;
        }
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
            min_height,
            r.height() - 150.,
            -1.,
            p,
        );
        surface(ui, box_at(x, y, w, 32.), p.bg, "filter", |ui| {
            let response = search_box(
                ui,
                box_at(x + 6., y + 4., w - 70., 24.),
                "local-filter",
                &mut self.changes_filter,
                "Filter changes…",
                p,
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
        self.compose(ui, msg, p, cmds);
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
