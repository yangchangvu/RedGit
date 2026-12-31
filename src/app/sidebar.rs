use super::chrome::format_badge;
use super::history::action_menu;
use super::*;

impl Tab {
    pub(super) fn sidebar(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        p: Palette,
        cfg: &Config,
        pool: &Pool,
        cmds: &mut Vec<Cmd>,
    ) {
        let left = r.left() + 6.;
        let top = r.top();
        let w = r.width() - 12.;
        clipped(
            ui,
            box_at(left + 7., top, w - 34., 32.),
            &self.name,
            p.text,
            true,
        );
        if glyph_button(
            ui,
            box_at(r.right() - 30., top + 3., 25., 24.),
            "settings",
            "\u{e713}",
            "Preferences",
            p,
        ) {
            cmds.push(Cmd::Preferences)
        }
        for (i, (label, glyph, page)) in [
            ("Local Changes", "\u{e8f4}", Page::Local),
            ("History", "\u{e8a5}", Page::History),
        ]
        .into_iter()
        .enumerate()
        {
            let a = box_at(left, top + 34. + i as f32 * 27., w, 26.);
            let response = hit(ui, a, label, p, self.page == page);
            icon(ui, a.left_center() + vec2(17., 0.), glyph, 14., p.text);
            clipped(
                ui,
                box_at(left + 32., a.top(), w - 84., a.height()),
                label,
                p.text,
                self.page == page,
            );
            let count = self.changes.len().saturating_sub(self.hidden_count);
            if page == Page::Local && count > 0 {
                let s = count.to_string();
                let width = 10. + s.len() as f32 * 7.;
                let tag = box_at(a.right() - width - 6., a.top() + 3., width, 20.);
                ui.painter().rect_filled(tag, 4, p.hover);
                text(ui, tag.center(), Align2::CENTER_CENTER, &s, 12., p.text);
            }
            if response.clicked() {
                cmds.push(Cmd::Page(page))
            }
        }
        let entry = box_at(left + 2., top + 96., w - 4., 26.);
        search_box(
            ui,
            entry,
            "refs-filter",
            &mut self.sidebar_filter,
            "Filter…",
            p,
        );
        let list = box_at(left, top + 130., w, r.height() - 136.);
        let filter = self.sidebar_filter.trim().to_lowercase();
        let mut branch = None;
        let mut stash = None;
        surface(ui, list, p.soft, "refs", |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    let refs = &self.refs;
                    let mut tree = Tree {
                        ui,
                        p,
                        compact: cfg.compact,
                        filter: &filter,
                        cmds,
                    };
                    use Group::*;
                    for (group, title, glyph, items, add) in [
                        (
                            Branches,
                            "Branches",
                            "\u{e8ad}",
                            refs.branches.as_slice(),
                            Action::Branch,
                        ),
                        (
                            Remotes,
                            "Remotes",
                            "\u{e753}",
                            &refs.remotes,
                            Action::AddRemote,
                        ),
                        (Tags, "Tags", "\u{e8ec}", &refs.tags, Action::Tag),
                        (Stashes, "Stashes", "\u{e7b8}", &[], Action::Stash),
                        (
                            Submodules,
                            "Submodules",
                            "\u{e74c}",
                            &refs.submodules,
                            Action::AddSubmodule,
                        ),
                        (
                            Worktrees,
                            "Worktrees",
                            "\u{e8b7}",
                            &refs.worktrees,
                            Action::AddWorktree,
                        ),
                    ] {
                        let count = if group == Stashes {
                            refs.stashes.len()
                        } else {
                            items.len()
                        };
                        let open = &mut self.expanded[group as usize];
                        if !tree.header(title, glyph, count, add, open) {
                            continue;
                        }
                        match group {
                            Stashes => {
                                for entry in &refs.stashes {
                                    if !tree.matches(&entry.subject)
                                        && !entry.refs.contains(&filter)
                                        && !entry.sha.starts_with(&filter)
                                    {
                                        continue;
                                    }
                                    let active =
                                        self.page == Page::History && entry.sha == self.sha;
                                    let reveal = active && std::mem::take(&mut self.reveal_stash);
                                    if let Some(resp) = tree.child(
                                        &entry.refs,
                                        entry.stash_label(),
                                        glyph,
                                        Level::Item,
                                        active,
                                        false,
                                        reveal,
                                    ) {
                                        if resp.clicked() {
                                            stash = Some(entry.sha.clone());
                                        }
                                        resp.context_menu(|ui| {
                                            super::stashes::menu(ui, tree.cmds, entry)
                                        });
                                        resp.on_hover_text(format!(
                                            "{}   ·   {}\n{}\n{}   ·   {}",
                                            entry.refs,
                                            entry.date,
                                            entry.subject,
                                            entry.author,
                                            &entry.sha[..10]
                                        ));
                                    }
                                }
                            }
                            Remotes => {
                                for remote in items {
                                    let prefix = format!("{remote}/");
                                    if !tree.matches(remote)
                                        && !refs.remote_branches.iter().any(|name| {
                                            name.starts_with(&prefix) && tree.matches(name)
                                        })
                                    {
                                        continue;
                                    }
                                    let expanded = !self.collapsed_remotes.contains(remote)
                                        || !filter.is_empty();
                                    if let Some(resp) = tree.child(
                                        remote,
                                        remote,
                                        glyph,
                                        Level::Remote(expanded),
                                        false,
                                        false,
                                        false,
                                    ) {
                                        if resp.clicked() && !self.collapsed_remotes.remove(remote)
                                        {
                                            self.collapsed_remotes.insert(remote.clone());
                                        }
                                        resp.context_menu(|ui| {
                                            action_menu(
                                                ui,
                                                tree.cmds,
                                                &[
                                                    Action::GetBranch,
                                                    Action::EditRemote,
                                                    Action::RemoveRemote,
                                                ],
                                                remote,
                                            )
                                        });
                                    }
                                    if expanded {
                                        for name in &refs.remote_branches {
                                            if let Some(short) = name.strip_prefix(&prefix)
                                                && tree.matches(name)
                                                && owns_branch(remote, name, &refs.remotes)
                                                && let Some(target) = tree.reference(
                                                    group,
                                                    name,
                                                    short,
                                                    "\u{e8ad}",
                                                    false,
                                                    &self.branch_filter,
                                                )
                                            {
                                                branch = Some(target);
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {
                                // Keep the checkout first without sorting or copying the ref list each frame.
                                let current = |n: &&String| group == Branches && **n == refs.branch;
                                for name in items
                                    .iter()
                                    .filter(current)
                                    .chain(items.iter().filter(|n| !current(n)))
                                {
                                    if !tree.matches(name) {
                                        continue;
                                    }
                                    let label = if group == Worktrees {
                                        Path::new(name)
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or(name)
                                    } else {
                                        name
                                    };
                                    if let Some(target) = tree.reference(
                                        group,
                                        name,
                                        label,
                                        glyph,
                                        current(&name),
                                        &self.branch_filter,
                                    ) {
                                        if matches!(group, Submodules | Worktrees) {
                                            tree.cmds.push(Cmd::Path(self.root.join(name)));
                                        } else {
                                            branch = Some(target);
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
        });
        if let Some(sha) = stash {
            self.jump_stash(pool, sha);
        } else if let Some(name) = branch {
            self.all_refs = false;
            self.branch_filter = name;
            self.path_filter.clear();
            self.switch(pool, Page::History);
            self.history(pool)
        }
    }
    pub(super) fn show_stashes(&mut self) {
        self.expanded[Group::Stashes as usize] = true;
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Branches,
    Remotes,
    Tags,
    Stashes,
    Submodules,
    Worktrees,
}

#[derive(Clone, Copy)]
enum Level {
    Item,
    Remote(bool),
    RemoteBranch,
}

fn owns_branch(remote: &str, branch: &str, remotes: &[String]) -> bool {
    !remotes.iter().any(|other| {
        other.len() > remote.len()
            && branch
                .strip_prefix(other)
                .is_some_and(|tail| tail.starts_with('/'))
    })
}

struct Tree<'a> {
    ui: &'a mut Ui,
    p: Palette,
    compact: bool,
    filter: &'a str,
    cmds: &'a mut Vec<Cmd>,
}

impl Tree<'_> {
    fn matches(&self, name: &str) -> bool {
        self.filter.is_empty() || name.to_lowercase().contains(self.filter)
    }

    fn row(&mut self, height: f32) -> Rect {
        self.ui
            .allocate_exact_size(vec2(self.ui.available_width(), height), Sense::hover())
            .0
    }

    fn header(
        &mut self,
        title: &str,
        glyph: &str,
        count: usize,
        add: Action,
        expanded: &mut bool,
    ) -> bool {
        let r = self.row(if self.compact { 26. } else { 31. });
        let ui = &mut *self.ui;
        let p = self.p;
        let opened = count != 0 && (*expanded || !self.filter.is_empty());
        let remote = add == Action::AddRemote && count > 0;
        let extra = if remote { 26. } else { 0. };
        let a = box_at(
            r.left(),
            r.top() + 1.,
            r.width() - 27. - extra,
            r.height() - 2.,
        );
        if count > 0 {
            if hit(ui, a, ("group", title), p, false).clicked() {
                *expanded = !*expanded;
            }
            icon(
                ui,
                r.left_center() + vec2(9., 0.),
                if opened { "\u{e70d}" } else { "\u{e76c}" },
                10.,
                p.muted,
            );
        }
        let ink = if count == 0 { p.muted } else { p.text };
        icon(ui, r.left_center() + vec2(26., 0.), glyph, 13., p.muted);
        clipped(
            ui,
            box_at(r.left() + 41., r.top(), r.width() - 76. - extra, r.height()),
            title,
            ink,
            count != 0,
        );
        let end = box_at(r.right() - 25., r.center().y - 11.5, 23., 23.);
        if remote
            && glyph_button(
                ui,
                end.translate(vec2(-26., 0.)),
                "get_remote_branch",
                "\u{e896}",
                "Get remote branch…",
                p,
            )
        {
            self.cmds
                .push(Cmd::Action(Action::GetBranch, String::new()));
        }
        if ui.rect_contains_pointer(r) {
            if glyph_button(ui, end, &format!("add_{title}"), "\u{e710}", add.label(), p) {
                self.cmds.push(Cmd::Action(add, "".into()));
            }
        } else if count > 0 {
            text(
                ui,
                end.center(),
                Align2::CENTER_CENTER,
                &format_badge(count),
                11.5,
                p.muted,
            );
        }
        opened
    }

    #[allow(clippy::too_many_arguments)]
    fn child(
        &mut self,
        id: &str,
        label: &str,
        glyph: &str,
        level: Level,
        selected: bool,
        current: bool,
        reveal: bool,
    ) -> Option<Response> {
        let row = self.row(if self.compact { 22. } else { 25. });
        let ui = &mut *self.ui;
        if reveal {
            ui.scroll_to_rect(row, None);
        }
        if !ui.is_rect_visible(row) {
            return None;
        }
        let p = self.p;
        let depth = if matches!(level, Level::RemoteBranch) {
            2.
        } else {
            1.
        };
        let indent = if self.compact { 15. } else { 18. };
        let x = row.left() + 26. + depth * indent;
        let target = box_at(
            x - 12.,
            row.top() + 1.,
            row.right() - x + 10.,
            row.height() - 2.,
        );
        let resp = hit(ui, target, ("ref", glyph, id, depth as u8), p, selected);
        if let Level::Remote(open) = level {
            let arrow = box_at(x - indent - 7., row.top(), 13., row.height());
            icon(
                ui,
                arrow.center(),
                if open { "\u{e70d}" } else { "\u{e76c}" },
                9.,
                p.muted,
            );
            let arrow_hit = ui
                .interact(arrow, ui.id().with(("remote_arrow", id)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let res = resp.union(arrow_hit);
            icon(ui, pos2(x, row.center().y), glyph, 12., p.muted);
            clipped(
                ui,
                box_at(x + 15., row.top(), row.right() - x - 19., row.height()),
                label,
                p.text,
                false,
            );
            return Some(res);
        }
        ui.painter().vline(x - indent, row.y_range(), (1., p.line));
        let ink = if current {
            p.green
        } else if selected {
            p.blue
        } else {
            p.muted
        };
        icon(
            ui,
            pos2(x, row.center().y),
            if current { "\u{e73e}" } else { glyph },
            12.,
            ink,
        );
        clipped(
            ui,
            box_at(x + 15., row.top(), row.right() - x - 19., row.height()),
            label,
            if current { p.green } else { p.text },
            current,
        );
        Some(resp)
    }

    fn reference(
        &mut self,
        group: Group,
        name: &str,
        label: &str,
        glyph: &str,
        current: bool,
        filter: &str,
    ) -> Option<String> {
        use Group::*;
        let prefix = match group {
            Branches => "refs/heads/",
            Remotes => "refs/remotes/",
            Tags => "refs/tags/",
            _ => "",
        };
        let selected = !prefix.is_empty() && filter.strip_prefix(prefix) == Some(name);
        let level = if group == Remotes {
            Level::RemoteBranch
        } else {
            Level::Item
        };
        let resp = self
            .child(name, label, glyph, level, selected, current, false)?
            .on_hover_text(name);
        let mut next = None;
        if !prefix.is_empty() && double_click(&resp, name) {
            self.cmds.push(Cmd::Action(
                if group == Remotes {
                    Action::GetBranch
                } else {
                    Action::Checkout
                },
                name.to_owned(),
            ));
        } else if resp.clicked() {
            next = Some(if selected {
                String::new()
            } else {
                format!("{prefix}{name}")
            });
        }
        resp.context_menu(|ui| {
            ui.spacing_mut().item_spacing = vec2(4., 3.);
            if ui.button("Copy name").clicked() {
                ui.ctx().copy_text(name.to_owned());
                ui.close()
            }
            let actions: &[Action] = match group {
                Branches => &[
                    Action::Checkout,
                    Action::Branch,
                    Action::Merge,
                    Action::Rebase,
                    Action::RenameBranch,
                    Action::DeleteBranch,
                    Action::AddWorktree,
                ],
                Remotes => &[
                    Action::GetBranch,
                    Action::Checkout,
                    Action::Branch,
                    Action::Merge,
                    Action::Rebase,
                ],
                Tags => &[Action::Checkout, Action::Branch, Action::DeleteTag],
                Submodules => &[Action::UpdateSubmodules],
                Worktrees => &[Action::RemoveWorktree],
                Stashes => unreachable!(),
            };
            action_menu(ui, self.cmds, actions, name);
        });
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_children_share_one_indent_and_remotes_nest_one_level_deeper() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let pool = Pool::new(ctx.clone());
        let mut t = Tab {
            expanded: [true; 6],
            ..Default::default()
        };
        t.refs.branch = "main".into();
        t.refs.branches = vec!["feature".into(), "main".into()];
        t.refs.stashes.push(Commit {
            sha: "a".repeat(40),
            refs: "stash@{0}".into(),
            subject: "On main: My stash".into(),
            ..Commit::default()
        });
        t.refs.remotes = vec!["origin".into()];
        t.refs.remote_branches = vec!["origin/release".into()];
        for compact in [false, true] {
            let cfg = Config {
                compact,
                ..Config::default()
            };
            let out = ctx.run(RawInput::default(), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    t.sidebar(
                        ui,
                        box_at(0., 0., 260., 690.),
                        Palette::new(false),
                        &cfg,
                        &pool,
                        &mut Vec::new(),
                    );
                });
            });
            let at = |name: &str| {
                out.shapes
                    .iter()
                    .find_map(|item| {
                        if let Shape::Text(text) = &item.shape
                            && text.galley.text() == name
                        {
                            Some(text.pos)
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| panic!("missing label {name}"))
            };
            let header = at("Branches").x;
            for name in ["Remotes", "Stashes", "Submodules", "Tags", "Worktrees"] {
                assert_eq!(at(name).x, header);
            }
            let child = at("main").x;
            assert!(child > header);
            assert!(at("main").y < at("feature").y);
            for name in ["feature", "origin", "My stash"] {
                assert_eq!(at(name).x, child);
            }
            assert_eq!(at("release").x - child, child - header);
        }
    }
}
