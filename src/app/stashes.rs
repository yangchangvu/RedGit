use super::*;

impl Tab {
    pub(super) fn selected_stash(&self) -> Option<&Commit> {
        self.refs.stashes.iter().find(|s| s.sha == self.sha)
    }

    pub(super) fn diff_mode(&self) -> &'static str {
        if self.selected_stash().is_some() {
            "stash"
        } else {
            "history"
        }
    }

    pub(super) fn merge_stashes(&mut self) {
        if self.refs.stashes.is_empty() && self.commits.len() == self.commit_count {
            return;
        }
        if !self.history_filter.trim().is_empty() || !self.path_filter.is_empty() {
            return;
        }
        redgit::engine::place_stashes(&mut self.commits, &self.refs.stashes, &self.sha);
        if self.selected_stash().is_some() {
            self.scroll_to = self.commits.iter().position(|c| c.sha == self.sha);
        }
    }

    pub(super) fn jump_stash(&mut self, pool: &Pool, sha: String) {
        self.page = Page::History;
        self.stashes_closed = false;
        self.go_head = false;
        self.panel = Panel::Commit;
        self.detail_filter.clear();
        self.hover = None;
        let filtered = (!self.branch_filter.is_empty()
            && !self.commits.iter().any(|c| c.sha == sha))
            || !self.history_filter.is_empty()
            || !self.path_filter.is_empty();
        self.select(pool, sha);
        if filtered {
            self.clear_filters(pool);
        } else if let Some(row) = self.commits.iter().position(|c| c.sha == self.sha) {
            self.scroll_to = Some(row);
        } else {
            self.merge_stashes();
        }
    }
}

pub(super) fn menu(ui: &mut Ui, cmds: &mut Vec<Cmd>, stash: &Commit) {
    ui.spacing_mut().item_spacing = vec2(4., 3.);
    for (label, action) in [
        ("Apply…", Action::StashApply),
        ("Rename…", Action::StashRename),
        ("Save as Patch…", Action::StashPatch),
        ("Pop…", Action::StashPop),
        ("Branch from stash…", Action::StashBranch),
        ("Delete…", Action::StashDrop),
    ] {
        if matches!(action, Action::StashPop | Action::StashDrop) {
            ui.separator();
        }
        let mut button = Button::new(label);
        if action == Action::StashDrop {
            button = button.shortcut_text("Delete");
        }
        if ui.add(button).clicked() {
            cmds.push(Cmd::Action(action, stash.refs.clone()));
            ui.close();
        }
    }
}

pub(super) fn badge(ui: &Ui, x: f32, y: f32, right: f32, key: &str, p: Palette) -> f32 {
    let width = ui
        .painter()
        .layout_no_wrap(key.into(), FontId::proportional(12.), p.text)
        .size()
        .x
        + 29.;
    if x + width > right - 10. {
        return x;
    }
    let chip = box_at(x, y + 2., width, 20.);
    ui.painter().rect_filled(chip, 4, p.soft);
    icon(
        ui,
        chip.left_center() + vec2(11., 0.),
        "\u{e7b8}",
        12.,
        p.blue,
    );
    text(
        ui,
        chip.left_center() + vec2(22., 0.),
        Align2::LEFT_CENTER,
        key,
        12.,
        p.text,
    );
    chip.right() + 6.
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sidebar(
    ui: &mut Ui,
    rows: &[Commit],
    closed: &mut bool,
    reveal: &mut bool,
    selected: &str,
    filter: &str,
    compact: bool,
    p: Palette,
    cmds: &mut Vec<Cmd>,
) -> Option<String> {
    let (head, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 25. } else { 31. }),
        Sense::hover(),
    );
    let open = !*closed || !filter.is_empty();
    let button = hit(
        ui,
        box_at(head.left(), head.top(), head.width() - 26., head.height()),
        "stash-section",
        p,
        false,
    );
    if button.clicked() {
        *closed = !*closed;
    }
    let center = head.left_center();
    icon(
        ui,
        center + vec2(10., 0.),
        if open { "\u{e70d}" } else { "\u{e76c}" },
        10.,
        p.muted,
    );
    icon(ui, center + vec2(30., 0.), "\u{e7b8}", 13., p.muted);
    let label = text(
        ui,
        center + vec2(46., 0.),
        Align2::LEFT_CENTER,
        "Stashes",
        13.,
        p.text,
    );
    if !rows.is_empty() {
        text(
            ui,
            label.right_center() + vec2(6., 0.),
            Align2::LEFT_CENTER,
            &format!("({})", rows.len()),
            12.,
            p.muted,
        );
    }
    if (!compact || ui.rect_contains_pointer(head))
        && glyph_button(
            ui,
            box_at(head.right() - 25., head.center().y - 11., 23., 22.),
            "new-stash",
            "\u{e710}",
            "Stash changes",
            p,
        )
    {
        cmds.push(Cmd::Action(Action::Stash, String::new()));
    }
    if !open {
        return None;
    }
    let mut picked = None;
    for stash in rows {
        if !filter.is_empty()
            && !stash.subject.to_lowercase().contains(filter)
            && !stash.refs.contains(filter)
            && !stash.sha.starts_with(filter)
        {
            continue;
        }
        let (row, _) = ui.allocate_exact_size(
            vec2(head.width(), if compact { 22. } else { 25. }),
            Sense::hover(),
        );
        let active = selected == stash.sha;
        if active && *reveal {
            ui.scroll_to_rect(row, None);
            *reveal = false;
        }
        if !ui.is_rect_visible(row) {
            continue;
        }
        let resp = hit(ui, row, ("stash", &stash.sha, &stash.refs), p, active);
        icon(
            ui,
            row.left_center() + vec2(29., 0.),
            "\u{e7b8}",
            12.,
            if active { p.blue } else { p.muted },
        );
        clipped(
            ui,
            box_at(row.left() + 43., row.top(), row.width() - 48., row.height()),
            stash.stash_label(),
            p.text,
            false,
        );
        if resp.clicked() {
            picked = Some(stash.sha.clone());
        }
        resp.context_menu(|ui| menu(ui, cmds, stash));
        resp.on_hover_text(format!(
            "{}   ·   {}\n{}\n{}   ·   {}",
            stash.refs,
            stash.date,
            stash.subject,
            stash.author,
            &stash.sha[..10]
        ));
    }
    picked
}
