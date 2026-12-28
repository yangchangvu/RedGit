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
        self.show_stashes();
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
    if x + width > right - 55. {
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
