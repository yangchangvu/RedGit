//! Shared local catalog, separate presentation. Quick Launch never opens
//! working trees or requests repository details just to populate the list.
use super::*;

const ROW: f32 = 30.;

fn list_height(viewport: f32) -> f32 {
    // Always reserve whole rows, independently of the modal's cached size.
    ((viewport - 96.) / ROW).floor().clamp(4., 14.) * ROW
}
const PREVIEW: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Group {
    Repos,
    Commands,
}

impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Repos => "Repositories",
            Self::Commands => "Commands",
        }
    }
    fn prefix(self) -> char {
        match self {
            Self::Repos => '@',
            Self::Commands => '>',
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    Heading(Group, usize),
    Repo(usize),
    Command(usize),
}

type Command = (&'static str, &'static str, Cmd);

fn commands(ready: bool) -> Vec<Command> {
    use Action::*;
    let mut items = vec![
        ("Repository Manager", "Ctrl+T", Cmd::New),
        ("Open repository…", "Ctrl+O", Cmd::Open),
        ("Clone repository…", "", Cmd::Action(Clone, String::new())),
        (
            "Initialize repository…",
            "",
            Cmd::Action(Init, String::new()),
        ),
    ];
    if ready {
        items.extend([
            ("Local Changes", "Ctrl+1", Cmd::Page(Page::Local)),
            ("History", "Ctrl+2", Cmd::Page(Page::History)),
            ("Stashes", "Ctrl+3", Cmd::Stashes),
            ("Refresh", "F5", Cmd::Refresh),
            ("Show in folder", "", Cmd::Folder),
            ("Open in console", "", Cmd::Console),
            ("Git accounts", "", Cmd::Accounts),
            ("Repository statistics", "", Cmd::Stats),
            ("Git operations", "", Cmd::Log),
            ("Interactive rebase", "", Cmd::InteractiveRebase),
        ]);
        for action in [
            Fetch,
            Pull,
            Push,
            Stash,
            Branch,
            Tag,
            Checkout,
            Rebase,
            Merge,
            ApplyPatch,
            FormatPatch,
            Archive,
            AddRemote,
            AddWorktree,
            UpdateSubmodules,
            AddSubmodule,
            Lfs,
            Bisect,
            GarbageCollect,
        ] {
            items.push((action.label(), "", Cmd::Action(action, String::new())));
        }
    }
    items.extend([
        ("Workspaces", "", Cmd::Workspace),
        ("Preferences", "", Cmd::Preferences),
        ("Keyboard shortcuts", "F1", Cmd::Help),
    ]);
    items
}

fn scope(query: &str) -> (Option<Group>, &str) {
    let query = query.trim_start();
    for group in [Group::Repos, Group::Commands] {
        if let Some(q) = query.strip_prefix(group.prefix()) {
            return (Some(group), q.trim());
        }
    }
    (None, query.trim())
}

// Exact names precede prefixes, partial names and finally path-only hits.
fn rank(name: &str, extra: &str, needle: &str) -> Option<u8> {
    if needle.is_empty() {
        return Some(0);
    }
    let lower = name.to_lowercase();
    if lower == needle {
        return Some(0);
    }
    if lower.starts_with(needle) {
        return Some(1);
    }
    if needle.split_whitespace().all(|word| lower.contains(word)) {
        return Some(2);
    }
    needle
        .split_whitespace()
        .all(|word| lower.contains(word) || extra.contains(word))
        .then_some(3)
}

fn results(
    only: Option<Group>,
    needle: &str,
    entries: &[Entry],
    current: &Path,
    commands: &[Command],
) -> Vec<Row> {
    let needle = needle.replace('\\', "/").to_lowercase();
    let mut repos = Vec::new();
    let mut actions = Vec::new();
    if only != Some(Group::Commands) {
        for (idx, e) in entries.iter().enumerate() {
            if let Some(score) = rank(&e.name, &e.searchable, &needle) {
                let order = if e.open && same_path(&e.path, current) {
                    4
                } else if e.pinned {
                    0
                } else if e.open {
                    1
                } else if e.recent {
                    2
                } else {
                    3
                };
                repos.push((score, order, idx));
            }
        }
        repos.sort_unstable();
    }
    if only != Some(Group::Repos) {
        for (idx, (title, key, _)) in commands.iter().enumerate() {
            if let Some(score) = rank(title, &key.to_lowercase(), &needle) {
                actions.push((score, idx));
            }
        }
        actions.sort_unstable();
    }
    let commands_first = matches!((actions.first(),repos.first()),(Some(a),Some(r)) if a.0<r.0);
    let mut rows = Vec::new();
    let groups = if commands_first {
        [Group::Commands, Group::Repos]
    } else {
        [Group::Repos, Group::Commands]
    };
    for group in groups {
        match group {
            Group::Repos if !repos.is_empty() => {
                rows.push(Row::Heading(group, repos.len()));
                let count = if only.is_none() && !actions.is_empty() {
                    PREVIEW
                } else {
                    repos.len()
                };
                rows.extend(repos.iter().take(count).map(|&(_, _, idx)| Row::Repo(idx)));
            }
            Group::Commands if !actions.is_empty() => {
                rows.push(Row::Heading(group, actions.len()));
                let count = if only.is_none() && !repos.is_empty() {
                    PREVIEW
                } else {
                    actions.len()
                };
                rows.extend(
                    actions
                        .iter()
                        .take(count)
                        .map(|&(_, idx)| Row::Command(idx)),
                );
            }
            _ => {}
        }
    }
    rows
}

fn step(rows: &[Row], from: usize, down: bool) -> usize {
    let mut i = from;
    loop {
        i = if down {
            (i + 1) % rows.len()
        } else {
            (i + rows.len() - 1) % rows.len()
        };
        if !matches!(rows[i], Row::Heading(..)) {
            return i;
        }
    }
}

fn draw_repo(ui: &Ui, r: Rect, entry: &Entry, active: bool, p: Palette) {
    let (glyph, ink) = if active {
        ("\u{e73e}", p.green)
    } else if entry.pinned {
        ("\u{e718}", p.blue)
    } else if entry.open {
        ("\u{e8ad}", p.blue)
    } else {
        ("\u{e8ad}", p.muted)
    };
    icon(ui, r.left_center() + vec2(17., 0.), glyph, 13., ink);
    let column = r.left() + (r.width() * 0.44).round();
    clipped(
        ui,
        box_at(r.left() + 33., r.top(), column - r.left() - 46., r.height()),
        &entry.name,
        p.text,
        true,
    );
    let path = box_at(column, r.top(), r.right() - column - 12., r.height());
    if path.width() > 50. {
        let folder = view::short_folder(&entry.folder, path.width());
        let mut job =
            egui::text::LayoutJob::simple_singleline(folder, FontId::proportional(11.5), p.muted);
        job.wrap.max_rows = 1;
        job.wrap.max_width = path.width();
        job.wrap.break_anywhere = true;
        let label = ui.painter().layout_job(job);
        ui.painter()
            .with_clip_rect(ui.clip_rect().intersect(path))
            .galley(
                path.left_center() - vec2(0., label.size().y * 0.5),
                label,
                p.muted,
            );
    }
}

fn draw_command(ui: &Ui, r: Rect, (title, key, cmd): &Command, p: Palette) {
    let glyph = match cmd {
        Cmd::Open | Cmd::Folder => "\u{e8da}",
        Cmd::New => "\u{e8b7}",
        Cmd::Console => "\u{e756}",
        Cmd::Preferences => "\u{e713}",
        Cmd::Action(Action::Fetch, _) => "\u{e896}",
        Cmd::Action(Action::Push, _) => "\u{e74a}",
        Cmd::Action(Action::Pull | Action::Clone, _) => "\u{e74e}",
        Cmd::Action(Action::Stash, _) | Cmd::Stashes => "\u{e7b8}",
        Cmd::Action(Action::Init, _) => "\u{e710}",
        Cmd::Page(Page::Local) => "\u{e8f4}",
        Cmd::Page(Page::History) => "\u{e8a5}",
        Cmd::Refresh => "\u{e72c}",
        _ => "\u{e8a7}",
    };
    icon(ui, r.left_center() + vec2(17., 0.), glyph, 13., p.muted);
    clipped(
        ui,
        box_at(r.left() + 33., r.top(), r.width() - 115., r.height()),
        title,
        p.text,
        false,
    );
    if !key.is_empty() {
        text(
            ui,
            r.right_center() - vec2(10., 0.),
            Align2::RIGHT_CENTER,
            key,
            11.5,
            p.muted,
        );
    }
}

impl App {
    pub(in crate::app) fn quick_window(&mut self, ui: &mut Ui) -> bool {
        let p = self.palette;
        let opening = std::mem::take(&mut self.focus_query);
        self.sync_catalog(ui.ctx(), opening, false);
        let id = ui.make_persistent_id("quick-row");
        let mut selected = ui.data(|d| d.get_temp::<usize>(id)).unwrap_or(1);
        let mut group_filter = if opening {
            None
        } else {
            ui.data(|d| d.get_temp::<Group>(id.with("filter")))
        };
        let pressed = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Escape) {
            return true;
        }
        let down = pressed(Key::ArrowDown);
        let up = pressed(Key::ArrowUp);
        let enter = pressed(Key::Enter);
        let cycle = pressed(Key::Tab);
        if cycle {
            group_filter = match group_filter {
                None => Some(Group::Repos),
                Some(Group::Repos) => Some(Group::Commands),
                Some(Group::Commands) => None,
            };
        }
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::hover());
        let field = bar.with_max_x(bar.right() - 45.);
        let edit = search_box(
            ui,
            field,
            "quick-search",
            &mut self.query,
            "Find a repository or command…",
            p,
        );
        edit.request_focus();
        let escape = Rect::from_center_size(bar.right_center() - vec2(19., 0.), vec2(37., 25.));
        ui.painter().rect_filled(escape, 4, p.soft);
        ui.painter()
            .rect_stroke(escape, 4, (1., p.line), StrokeKind::Inside);
        let close = hit(ui, escape, "quick-close", p, false).on_hover_text("Close Quick Launch");
        text(
            ui,
            escape.center(),
            Align2::CENTER_CENTER,
            "Esc",
            11.5,
            p.muted,
        );
        if close.clicked() {
            return true;
        }
        let (typed, needle) = scope(&self.query);
        let only = typed.or(group_filter);
        let tab = &self.tabs[self.active];
        let mut actions = commands(tab.ready);
        let entries = &self.manager.entries;
        let rows = results(only, needle, entries, &tab.root, &actions);
        let mut reposition = ui
            .data_mut(|d| d.remove_temp::<bool>(id.with("reset_scroll")))
            .unwrap_or(false)
            || opening
            || cycle
            || edit.changed()
            || selected >= rows.len()
            || matches!(rows.get(selected), Some(Row::Heading(..)));
        if reposition {
            selected = 1;
        }
        if !rows.is_empty() && (down || up) {
            selected = step(&rows, selected, down);
            reposition = true;
        }
        let mut chosen = enter.then_some(selected);
        let mut switch = None;
        let height = list_height(ui.ctx().content_rect().height());
        ui.spacing_mut().item_spacing.y = 0.;
        ui.spacing_mut().scroll.bar_width = 5.;
        ui.spacing_mut().scroll.floating_allocated_width = 6.;
        let mut scroll = ScrollArea::vertical()
            .id_salt("quick-options")
            .min_scrolled_height(height)
            .max_height(height)
            .auto_shrink([false, false]);
        if reposition {
            scroll = scroll.vertical_scroll_offset(
                (selected as f32 - (height / ROW * 0.4).floor()).max(0.) * ROW,
            );
        }
        if rows.is_empty() {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let message = match only {
                Some(Group::Commands) => "No matching commands",
                _ if self.manager.scan.is_some() => "Looking for repositories…",
                Some(Group::Repos) => "No matching repositories",
                None => "No matches",
            };
            text(ui, r.center(), Align2::CENTER_CENTER, message, 13., p.muted);
            if let Some(group) = only {
                let back = Rect::from_center_size(r.center() + vec2(0., 32.), vec2(106., 26.));
                if hit(ui, back, "back", p, false).clicked() {
                    switch = Some(group);
                }
                text(
                    ui,
                    back.center(),
                    Align2::CENTER_CENTER,
                    "All results",
                    12.,
                    p.blue,
                );
            }
        } else {
            scroll.show_rows(ui, ROW, rows.len(), |ui, range| {
                for index in range {
                    let (area, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                    let r = area.shrink2(vec2(0., 1.));
                    if let Row::Heading(group, count) = rows[index] {
                        let resp = hit(ui, r, ("quick-section", group.title()), p, false);
                        let right = if only.is_some() {
                            "All results".to_owned()
                        } else if count > PREVIEW
                            && rows
                                .iter()
                                .filter(|r| matches!(r, Row::Heading(..)))
                                .count()
                                > 1
                        {
                            format!("Show all ({count})")
                        } else {
                            String::new()
                        };
                        let title = ui.painter().text(
                            r.left_center() + vec2(9., 0.),
                            Align2::LEFT_CENTER,
                            group.title(),
                            bold(12.),
                            p.muted,
                        );
                        let more = text(
                            ui,
                            r.right_center() - vec2(22., 0.),
                            Align2::RIGHT_CENTER,
                            &right,
                            11.5,
                            if resp.hovered() { p.blue } else { p.muted },
                        );
                        ui.painter().hline(
                            title.right() + 12.0..=more.left() - 12.,
                            r.center().y,
                            (1., p.line),
                        );
                        icon(
                            ui,
                            r.right_center() - vec2(11., 0.),
                            if only.is_some() {
                                "\u{e72b}"
                            } else {
                                "\u{e76c}"
                            },
                            9.,
                            p.muted,
                        );
                        if resp.clicked() {
                            switch = Some(group);
                        }
                        continue;
                    }
                    let response = hit(ui, r, ("quick", index), p, index == selected);
                    if response.clicked() {
                        chosen = Some(index);
                    }
                    match rows[index] {
                        Row::Repo(i) => {
                            let e = &entries[i];
                            draw_repo(ui, r, e, e.open && same_path(&e.path, &tab.root), p);
                            if response.hovered() {
                                response.on_hover_text(e.path.to_string_lossy());
                            }
                        }
                        Row::Command(i) => draw_command(ui, r, &actions[i], p),
                        Row::Heading(..) => unreachable!(),
                    }
                }
            });
        }
        if let Some(group) = switch {
            if typed.is_some() {
                self.query = needle.to_owned();
            }
            group_filter = if only.is_none() { Some(group) } else { None };
            selected = 1;
            ui.data_mut(|d| d.insert_temp(id.with("reset_scroll"), true));
            ui.ctx().request_repaint();
        }
        ui.data_mut(|d| {
            d.insert_temp(id, selected);
            if let Some(group) = group_filter {
                d.insert_temp(id.with("filter"), group);
            } else {
                d.remove::<Group>(id.with("filter"));
            }
        });
        match chosen.and_then(|idx| rows.get(idx)) {
            Some(Row::Repo(i)) => self.cmds.push(Cmd::Path(entries[*i].path.clone())),
            Some(Row::Command(i)) => self.cmds.push(actions.swap_remove(*i).2),
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_prioritize_names_before_paths_and_skip_headings() {
        let mut manager = Manager::default();
        let cfg = Config {
            recent: vec![
                "work/Harbor".into(),
                "projects/harbor-tools".into(),
                "repo/Harbor".into(),
                "dir/fetch/demo".into(),
            ],
            pinned: vec!["projects/harbor-tools".into()],
            ..Default::default()
        };
        let tabs = [Tab {
            ready: true,
            root: "work/Harbor".into(),
            ..Default::default()
        }];
        manager.found.paths = vec!["work/Harbor".into(), "desktop/Orchid".into()];
        manager.populate(&cfg, &tabs);
        let entries = &manager.entries;
        let cmds = commands(true);
        let current = &tabs[0].root;
        assert_eq!(entries.len(), 5);
        let all = results(None, "", entries, current, &cmds);
        assert_eq!(all[1], Row::Repo(0));
        assert_eq!(all[5], Row::Repo(1));
        assert_eq!(step(&all, 5, true), 7);
        assert_eq!(step(&all, 1, false), all.len() - 1);
        assert_eq!(step(&all, all.len() - 1, true), 1);
        assert_eq!(
            results(None, "harbor", entries, current, &cmds)[1],
            Row::Repo(2)
        );
        assert_eq!(
            results(None, "repo harb", entries, current, &cmds)[1],
            Row::Repo(2)
        );
        assert_eq!(
            results(None, "orchid", entries, current, &cmds)[1],
            Row::Repo(4)
        );
        assert!(matches!(
            results(None, "fetch", entries, current, &cmds)[1],
            Row::Command(_)
        ));
        assert_eq!(
            results(Some(Group::Repos), "fetch", entries, current, &cmds)[1],
            Row::Repo(3)
        );
        assert!(results(Some(Group::Commands), "orchid", entries, current, &cmds).is_empty());
        assert_eq!(scope(" > push"), (Some(Group::Commands), "push"));
        assert_eq!(scope("@repo"), (Some(Group::Repos), "repo"));
    }
}
