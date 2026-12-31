//! Branch choices come from the current tab's ref snapshot. Opening a dialog
//! only queries the server for the explicit Get remote branch action.
use super::{Action, Dialog, branch_picker::branch_picker};
use eframe::egui::{self, Color32, RichText, Stroke, Ui, vec2};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Choices {
    pub(super) local: Vec<String>,
    by_remote: BTreeMap<String, Vec<String>>,
    revisions: Vec<String>,
    pub(super) tracking: BTreeMap<String, String>,
    current: String,
    ahead: usize,
    behind: usize,
    pub(super) handled: bool,
    saved_heads: std::collections::BTreeSet<String>,
    new_heads: Vec<String>,
}

fn split_remote<'a>(remotes: &'a [String], value: &'a str) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter_map(|r| {
            value
                .strip_prefix(r)?
                .strip_prefix('/')
                .map(|s| (r.as_str(), s))
        })
        .max_by_key(|(r, _)| r.len())
}

fn secondary(ui: &mut Ui, label: &str) {
    let color = ui
        .visuals()
        .weak_text_color
        .unwrap_or_else(|| ui.visuals().text_color());
    ui.label(RichText::new(label).color(color).size(12.));
}
fn warning(ui: &mut Ui, label: &str) {
    let color = if ui.visuals().dark_mode {
        Color32::from_rgb(252, 192, 105)
    } else {
        Color32::from_rgb(156, 73, 17)
    };
    ui.colored_label(color, label);
}
fn segment(ui: &mut Ui, choice: &mut usize, items: &[&str]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.;
        ui.spacing_mut().button_padding.x = 5.;
        let width =
            ((ui.available_width() - 5. * (items.len() as f32 - 1.)) / items.len() as f32).floor();
        for (i, s) in items.iter().enumerate() {
            let active = i == *choice;
            let (rect, response) = ui.allocate_exact_size(vec2(width, 30.), egui::Sense::click());
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, active, *s)
            });
            let hot = response.hovered() || response.has_focus();
            let v = ui.visuals();
            let color = if active || hot {
                v.hyperlink_color
            } else {
                v.text_color()
            };
            let stroke = if active {
                v.hyperlink_color
            } else if hot {
                v.hyperlink_color.gamma_multiply(0.65)
            } else {
                v.widgets.inactive.bg_stroke.color
            };
            let bg = if active {
                if v.dark_mode {
                    Color32::from_rgb(32, 64, 96)
                } else {
                    Color32::from_rgb(227, 239, 254)
                }
            } else if hot {
                v.widgets.hovered.weak_bg_fill
            } else {
                v.window_fill()
            };
            ui.painter().rect(
                rect,
                6,
                bg,
                Stroke::new(if active { 1.25 } else { 1.0_f32 }, stroke),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                *s,
                egui::FontId::proportional(12.5),
                color,
            );
            if response.clicked() {
                *choice = i;
                changed = true
            }
        }
    });
    changed
}

impl Dialog {
    pub fn supply_pending_refs(&mut self, id: usize, refs: &crate::engine::Refs) {
        if self.owner == Some(id)
            && self.refs.current.is_empty()
            && self.remotes.is_empty()
            && !refs.branch.is_empty()
        {
            self.remotes = refs.remotes.clone();
            self.remote = self
                .remotes
                .iter()
                .find(|r| *r == "origin")
                .or(self.remotes.first())
                .cloned()
                .unwrap_or_default();
            if self.branch.is_empty() {
                self.branch = refs.branch.clone();
            }
            let default_target = self.target.is_empty();
            if default_target && matches!(self.action, Action::Pull | Action::Push) {
                self.target = self.branch.clone();
            }
            self.attach_refs(refs, default_target);
        }
    }
    pub fn attach_refs(&mut self, refs: &crate::engine::Refs, default_target: bool) {
        use Action::*;
        self.attach_stash(refs);
        self.refs = Choices::default();
        self.refs.current = refs.branch.clone();
        self.refs.ahead = refs.ahead;
        self.refs.behind = refs.behind;
        if matches!(self.action, Pull | Push | Fetch | GetBranch) {
            self.refs.local = refs.branches.clone();
            self.refs.tracking = refs.tracking.clone();
            for name in &refs.remote_branches {
                if self.action == GetBranch {
                    self.refs.saved_heads.insert(name.to_owned());
                }
                if let Some((remote, branch)) = split_remote(&self.remotes, name)
                    && branch != "HEAD"
                {
                    self.refs
                        .by_remote
                        .entry(remote.into())
                        .or_default()
                        .push(branch.into());
                }
            }
            if default_target && let Some((r, b)) = split_remote(&refs.remotes, &refs.upstream) {
                self.set_upstream(r, b);
            }
        } else if matches!(
            self.action,
            Branch
                | Tag
                | Checkout
                | Merge
                | Rebase
                | CherryPick
                | Revert
                | Reset
                | AddWorktree
                | Archive
                | FormatPatch
                | Bisect
        ) {
            let list = &mut self.refs.revisions;
            if self.action != Checkout {
                list.push("HEAD".to_owned())
            }
            list.extend(
                refs.branches
                    .iter()
                    .filter(|b| !matches!(self.action, Merge | Rebase) || **b != refs.branch)
                    .cloned(),
            );
            list.extend(refs.remote_branches.iter().cloned());
            list.extend(refs.tags.iter().map(|t| format!("refs/tags/{t}")));
        }
    }

    pub(super) fn revision_field(&mut self, ui: &mut Ui, label: &str) {
        let old = self.target.clone();
        self.refs.handled |= branch_picker(
            ui,
            "revision",
            label,
            &mut self.target,
            &self.refs.revisions,
            "Branch, tag or commit",
            &mut self.focus,
        );
        if self.target != old {
            self.error.clear();
            if self.action == Action::Checkout {
                self.flags[0] = self.target.starts_with("refs/tags/")
                    || matches!(self.target.len(), 40 | 64)
                        && self.target.bytes().all(|b| b.is_ascii_hexdigit());
            }
        }
    }

    fn source_changed(&mut self) {
        self.flags = [false; 4];
        if let Some(upstream) = self.refs.tracking.get(&self.branch)
            && let Some((r, b)) = split_remote(&self.remotes, upstream)
        {
            self.remote = r.into();
            self.target = b.into();
        } else {
            self.target = self.branch.clone();
        }
    }
    fn remote_changed(&mut self) {
        self.error.clear();
        match self.action {
            Action::GetBranch => {
                self.refs.new_heads.clear();
                self.target.clear();
                self.name.clear();
                self.error.clear();
            }
            Action::Fetch => {
                self.target.clear();
                self.flags[2] = false;
            }
            Action::Push | Action::Pull => {
                let tracked = self
                    .refs
                    .tracking
                    .get(&self.branch)
                    .and_then(|s| split_remote(&self.remotes, s))
                    .filter(|(r, _)| *r == self.remote);
                self.target = tracked
                    .map(|(_, b)| b.to_owned())
                    .unwrap_or_else(|| self.branch.clone());
                if self.action == Action::Push {
                    self.flags = [false; 4]
                }
            }
            _ => {}
        }
    }

    fn network_fields(&mut self, ui: &mut Ui) {
        let remote = self.remote.clone();
        let old = self.target.clone();
        let (label, hint) = match self.action {
            Action::Push => ("Destination branch", "Choose or type a new branch"),
            Action::Pull | Action::GetBranch => ("Remote branch", "Choose or type a branch"),
            _ => ("Remote branch", "All branches"),
        };
        let mut draw = |ui: &mut Ui, selected_remote: &str| {
            let candidates = self
                .refs
                .by_remote
                .get(selected_remote)
                .map(Vec::as_slice)
                .unwrap_or_default();
            self.refs.handled |= branch_picker(
                ui,
                "remote_branch",
                label,
                &mut self.target,
                candidates,
                hint,
                &mut self.focus,
            );
        };
        if ui.available_width() >= 375. {
            let total = ui.available_width();
            ui.horizontal_top(|ui| {
                let left = (total * 0.34).round();
                ui.allocate_ui_with_layout(
                    vec2(left, 0.),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        remote_choice(ui, &self.remotes, &mut self.remote);
                    },
                );
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    draw(ui, &self.remote);
                });
            });
        } else {
            remote_choice(ui, &self.remotes, &mut self.remote);
            draw(ui, &self.remote);
        }
        if (remote != self.remote || old != self.target) && self.action == Action::Pull {
            self.flags[1] = false;
            self.error.clear();
        }
        if remote != self.remote {
            self.remote_changed();
            self.refs.handled = true
        }
        if old != self.target {
            self.error.clear();
            if self.action == Action::Push {
                self.flags[2] = false;
                self.flags[3] = false
            }
        }
    }
    pub(super) fn network_form(&mut self, ui: &mut Ui) {
        use Action::*;
        if self.remotes.is_empty() {
            warning(
                ui,
                "No remote configured. Add one under Repository → Tools → Add remote.",
            );
            return;
        }
        if self.action == GetBranch {
            self.remote_branch_form(ui);
            return;
        }
        let fetch = self.action == Fetch;
        let push = self.action == Push;
        if fetch && self.remotes.len() > 1 {
            let mut scope = usize::from(self.flags[3]);
            if segment(ui, &mut scope, &["One remote", "All remotes"]) {
                self.refs.handled = true;
                self.flags[3] = scope == 1;
                self.flags[2] = false;
                self.error.clear();
            }
        }
        if push {
            let old = self.branch.clone();
            let mut focus = false;
            self.refs.handled |= branch_picker(
                ui,
                "push_source",
                "Local branch",
                &mut self.branch,
                &self.refs.local,
                "Select a local branch",
                &mut focus,
            );
            if self.branch != old {
                self.source_changed();
                self.error.clear();
            }
        }
        if !fetch || !self.flags[3] {
            self.network_fields(ui);
        }
        if fetch {
            if self.flags[3] {
                secondary(
                    ui,
                    "Fetch all configured remotes without changing your working files.",
                )
            } else if self.target.trim().is_empty() {
                secondary(
                    ui,
                    "Leave the branch empty to fetch all configured branches.",
                )
            } else {
                secondary(ui, "Fetch only this branch into the remote-tracking refs.")
            }
        } else {
            let branch = if self.branch.is_empty() {
                "HEAD"
            } else {
                &self.branch
            };
            let info = if push {
                if self.refs.local.is_empty() || self.refs.local.contains(&self.branch) {
                    let exists = self
                        .refs
                        .by_remote
                        .get(&self.remote)
                        .is_some_and(|v| v.contains(&self.target));
                    if exists || self.target.trim().is_empty() {
                        format!("Push {branch}  →  {}/{}", self.remote, self.target)
                    } else {
                        format!(
                            "Push {branch}  →  {}/{}   ·   Not tracked locally",
                            self.remote, self.target
                        )
                    }
                } else {
                    "Select an existing local branch to push.".into()
                }
            } else {
                format!("Pull {}/{}  →  {branch}", self.remote, self.target)
            };
            let dark = ui.visuals().dark_mode;
            let blue = ui.visuals().hyperlink_color;
            let tracked = self.branch == self.refs.current
                && self.refs.ahead + self.refs.behind > 0
                && self
                    .refs
                    .tracking
                    .get(branch)
                    .is_some_and(|up| up == &format!("{}/{}", self.remote, self.target));
            let status = if tracked {
                format!("↑ {}   ↓ {}", self.refs.ahead, self.refs.behind)
            } else {
                String::new()
            };
            let fill = if dark {
                Color32::from_rgb(31, 53, 78)
            } else {
                Color32::from_rgb(234, 243, 255)
            };
            egui::Frame::new()
                .fill(fill)
                .inner_margin(egui::Margin::symmetric(10, 4))
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().interact_size.y = 19.;
                        let right = if tracked {
                            ui.painter()
                                .layout_no_wrap(
                                    status.clone(),
                                    egui::FontId::proportional(12.),
                                    blue,
                                )
                                .size()
                                .x
                                + 12.
                        } else {
                            0.
                        };
                        let width = (ui.available_width() - right).max(24.);
                        ui.allocate_ui_with_layout(
                            vec2(width, 19.),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.add(
                                    egui::Label::new(RichText::new(&info).size(12.5).color(blue))
                                        .truncate(),
                                )
                                .on_hover_text(&info);
                            },
                        );
                        if tracked {
                            ui.label(RichText::new(status).size(12.).color(blue))
                                .on_hover_text(format!(
                                    "Local tracking data: {} ahead, {} behind",
                                    self.refs.ahead, self.refs.behind
                                ));
                        }
                    });
                });
        }
        ui.add_space(1.);
        match self.action {
            Pull => {
                ui.label("Update method");
                if segment(
                    ui,
                    &mut self.choice,
                    &["Rebase", "Merge", "FF only", "Match remote"],
                ) {
                    self.refs.handled = true;
                    self.flags[1] = false;
                    self.error.clear();
                }
                if self.choice == 3 {
                    warning(
                        ui,
                        "For rewritten history. Fetch the selected branch and replace the local branch tip without merging. The old tip is saved in a recovery ref.",
                    );
                    secondary(
                        ui,
                        "Commit or stash changes first. Find the recovery ref in Git operations.",
                    );
                    self.refs.handled |= ui
                        .checkbox(
                            &mut self.flags[1],
                            format!(
                                "Replace {} with {}/{}",
                                self.branch, self.remote, self.target
                            ),
                        )
                        .changed();
                    return;
                }
                secondary(
                    ui,
                    [
                        "Replay your local commits on top of the incoming branch.",
                        "Keep the existing history. Create a merge commit if needed.",
                        "Stop if the two branches have diverged.",
                    ][self.choice],
                );
                self.refs.handled |= ui
                    .checkbox(
                        &mut self.flags[0],
                        "Stash and restore local changes automatically",
                    )
                    .changed();
            }
            Push => {
                self.refs.handled |= ui
                    .checkbox(
                        &mut self.flags[0],
                        "Set this destination as the upstream branch",
                    )
                    .changed();
                self.refs.handled |= ui.checkbox(&mut self.flags[1], "Push all tags").changed();
                let more = ui.collapsing("Advanced options", |ui| {
                    self.refs.handled |= ui
                        .checkbox(&mut self.flags[2], "Force push with lease")
                        .changed();
                    self.refs.handled |= ui
                        .checkbox(&mut self.flags[3], "Skip pre-push hook")
                        .changed();
                });
                self.refs.handled |= more.header_response.clicked();
                if self.flags[2] {
                    warning(
                        ui,
                        "Force push can overwrite remote commits. Click Push to confirm.",
                    )
                }
                if self.flags[3] {
                    warning(ui, "The pre-push hook will not run.")
                }
            }
            Fetch => {
                self.refs.handled |= ui.checkbox(&mut self.flags[0], "Fetch all tags").changed();
                self.refs.handled |= ui
                    .checkbox(&mut self.flags[1], "Prune stale remote-tracking branches")
                    .on_hover_text("Remove tracking references no longer present on the remote.")
                    .changed();
                let more = ui.collapsing("Advanced options", |ui| {
                    self.refs.handled |= ui.checkbox(&mut self.flags[2], "Force fetch").changed();
                });
                self.refs.handled |= more.header_response.clicked();
                if self.flags[2] {
                    warning(
                        ui,
                        "Force fetch may replace local refs. Click Fetch to confirm.",
                    )
                }
            }
            _ => {}
        }
    }
}

fn remote_choice(ui: &mut Ui, remotes: &[String], selected: &mut String) {
    ui.label("Remote");
    egui::ComboBox::from_id_salt("network_remote")
        .width(ui.available_width())
        .height(190.)
        .truncate()
        .selected_text(selected.as_str())
        .show_ui(ui, |ui| {
            for r in remotes {
                ui.selectable_value(selected, r.clone(), r);
            }
        });
}

impl Dialog {
    pub fn bind_remote_list(&mut self, root: &std::path::Path, env: Vec<(String, String)>) {
        if self.action != Action::GetBranch {
            return;
        }
        if self.remotes.contains(&self.target) {
            self.remote = std::mem::take(&mut self.target);
        } else if let Some((remote, branch)) = split_remote(&self.remotes, &self.target) {
            self.remote = remote.into();
            self.target = branch.into();
        }
        self.discovery.bind(root, env);
    }

    fn remote_branch_form(&mut self, ui: &mut Ui) {
        if let Some(mut names) = self.discovery.poll(&self.remote, ui.ctx()) {
            let saved = self.refs.by_remote.entry(self.remote.clone()).or_default();
            let known = |name: &String| {
                self.refs
                    .saved_heads
                    .contains(&format!("{}/{name}", self.remote))
            };
            names.sort_by_cached_key(known);
            let fresh = names.iter().take_while(|name| !known(name)).count();
            self.refs.new_heads = names.iter().take(fresh.min(3)).cloned().collect();
            if fresh > 0 {
                self.discovery.status = format!("{fresh} new · {} on remote", names.len())
            }
            *saved = names;
        }
        let old = self.target.clone();
        self.network_fields(ui);
        if old != self.target {
            self.name.clear()
        }
        ui.horizontal(|ui| {
            secondary(ui, &self.discovery.status);
            if ui.link("Refresh").clicked() {
                self.discovery.refresh();
                self.refs.handled = true;
                ui.ctx().request_repaint();
            }
        });
        if self.target.is_empty() && !self.refs.new_heads.is_empty() {
            for branch in &self.refs.new_heads {
                let label = egui::RichText::new(branch).color(ui.visuals().hyperlink_color);
                if ui
                    .add(egui::Button::new(label).truncate().corner_radius(4))
                    .on_hover_text(format!("Use {}/{branch}", self.remote))
                    .clicked()
                {
                    self.target = branch.clone();
                    self.error.clear();
                    self.name.clear();
                    self.refs.handled = true;
                }
            }
        }
        let branch = self
            .target
            .trim()
            .strip_prefix("refs/heads/")
            .unwrap_or(self.target.trim());
        ui.label("Local branch");
        let hint = if branch.is_empty() {
            "Same as remote branch"
        } else {
            branch
        };
        if ui
            .add(
                egui::TextEdit::singleline(&mut self.name)
                    .desired_width(f32::INFINITY)
                    .margin(egui::Margin::symmetric(7, 5))
                    .hint_text(hint),
            )
            .changed()
        {
            self.error.clear();
        }
        let local = if self.name.trim().is_empty() {
            branch
        } else {
            self.name.trim()
        };
        let upstream = format!("{}/{branch}", self.remote);
        if !branch.is_empty() && self.refs.local.iter().any(|b| b == local) {
            if self.refs.tracking.get(local) == Some(&upstream) {
                secondary(
                    ui,
                    "Switch to the existing local branch. Pull separately to integrate updates.",
                );
            } else {
                warning(
                    ui,
                    "This local name is already in use. Choose a different name.",
                );
            }
        } else {
            secondary(
                ui,
                "Fetch this branch, create a tracking branch and switch to it.",
            );
        }
        if self.dirty_changes > 0 {
            ui.checkbox(
                &mut self.flags[1],
                "Stash changes before switching, then restore them",
            );
            if self.flags[1] {
                secondary(ui, "A backup stays in Stashes.")
            } else {
                secondary(ui, "Git will stop if switching would overwrite your edits.")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::Refs;
    #[test]
    fn upstream_choices_and_remote_switch_reset_unsafe_options() {
        let refs = Refs {
            branch: "main".into(),
            upstream: "upstream/trunk".into(),
            branches: vec!["main".into(), "topic/ui".into()],
            remotes: vec!["origin".into(), "upstream".into(), "origin/team".into()],
            tracking: BTreeMap::from([
                ("main".into(), "upstream/trunk".into()),
                ("topic/ui".into(), "origin/ui/main".into()),
            ]),
            remote_branches: vec![
                "upstream/trunk".into(),
                "origin/HEAD".into(),
                "origin/ui/main".into(),
                "origin/team/topic".into(),
            ],
            ..Default::default()
        };
        let mut d = Dialog::new(Action::Push, "", &refs.branch, &refs.remotes);
        d.attach_refs(&refs, true);
        assert_eq!(d.remote, "upstream");
        assert_eq!(d.target, "trunk");
        assert_eq!(d.refs.by_remote["origin"], vec!["ui/main"]);
        assert_eq!(d.refs.by_remote["origin/team"], vec!["topic"]);
        d.branch = "topic/ui".into();
        d.flags = [true; 4];
        d.source_changed();
        assert_eq!(d.flags, [false; 4]);
        assert_eq!(d.remote, "origin");
        assert_eq!(d.target, "ui/main");
        d.flags = [true; 4];
        d.remote = "upstream".into();
        d.remote_changed();
        assert_eq!(d.flags, [false; 4]);
        assert_eq!(d.target, "topic/ui");
        let mut fetch = Dialog::new(Action::Fetch, "", "", &[]);
        fetch.bind_owner(4);
        fetch.supply_pending_refs(5, &refs);
        assert!(fetch.remotes.is_empty());
        fetch.supply_pending_refs(4, &refs);
        assert_eq!(fetch.remote, "upstream");
        assert!(fetch.target.is_empty());
    }
}
