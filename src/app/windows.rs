use super::Popup;
use super::*;
use std::collections::HashMap;

fn overlay(
    ctx: &Context,
    title: &'static str,
    width: f32,
    body: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    Dialog::overlay(ctx, title, width, true, body)
}

fn available(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - 202.).clamp(120., 550.)
}

fn primary(ui: &mut Ui, title: &str, fill: Color32) -> bool {
    let resp = ui
        .add(
            Button::new(RichText::new(title).strong().color(Color32::WHITE))
                .fill(fill)
                .stroke(Stroke::NONE)
                .corner_radius(6)
                .min_size(vec2(92., 32.)),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_stroke(
            resp.rect.expand(1.5),
            7,
            Stroke::new(1.5_f32, fill.gamma_multiply(0.75)),
            StrokeKind::Outside,
        );
    }
    resp.clicked()
}

fn error_window(ctx: &Context, tab: &mut Tab, p: Palette, pool: &Pool) -> bool {
    let (title, details) = tab.errors.split_once(" · ").unwrap_or(("Git", &tab.errors));
    let conflict = details.contains("unmerged files")
        || details.contains("unresolved conflict")
        || details.contains("would be overwritten by")
        || details.contains("would be lost by checkout");
    let action = if title == "Pull" && details.starts_with("Pull updated the branch") {
        "Pull needs attention".to_string()
    } else if title == "Git" {
        "Git operation failed".to_string()
    } else {
        format!("{title} failed")
    };
    let mut local = false;
    let id = Id::new(("git_error", tab.id));
    let first = ctx.data_mut(|d| {
        let new = d.get_temp::<bool>(id).is_none();
        d.insert_temp(id, true);
        new
    });
    let close = Dialog::overlay(ctx, "Git error", 520., false, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&action).strong().color(p.red));
            if !tab.name.is_empty() {
                ui.add(Label::new(RichText::new(&tab.name).color(p.muted)).truncate());
            }
        });
        if details.contains("unmerged files") || details.contains("unresolved conflict") {
            ui.label("Choose Resolve in Local Changes to finish the conflict.");
        } else if conflict {
            ui.label("Git stopped to protect your files. Commit or stash your local changes, then try again.");
        }
        ui.add_space(3.);
        Frame::NONE
            .fill(p.input)
            .corner_radius(4)
            .inner_margin(9)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ScrollArea::vertical()
                    .id_salt(id)
                    .max_height((ctx.content_rect().height() - 315.).clamp(84., 285.))
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(RichText::new(details).monospace().size(12.))
                                .wrap()
                                .selectable(true),
                        );
                    });
            });
        ui.add_space(4.);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ok = primary(ui, "OK", rgb(0x196bbc));
            if ui.button("Copy details").clicked() {
                ctx.copy_text(tab.errors.clone());
            }
            if conflict && tab.ready {
                local = ui.button("Local Changes").clicked();
            }
            ok || local
        })
        .inner
            || (!first
                && ui.input_mut(|i| {
                    i.consume_key(Modifiers::NONE, Key::Enter)
                        || i.consume_key(Modifiers::NONE, Key::Escape)
                }))
    });
    if close {
        ctx.data_mut(|d| d.remove::<bool>(id));
    }
    if local {
        tab.switch(pool, Page::Local);
    }
    close
}

fn done(ui: &mut Ui) -> bool {
    ui.add_space(3.);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        primary(ui, "Done", rgb(0x196bbc))
    })
    .inner
}

impl App {
    pub(super) fn windows(&mut self, ctx: &Context) {
        let owner = self.tabs[self.active].id;
        Dialog::paint_exit(
            ctx,
            owner,
            self.progress_rect,
            self.cfg.motion
                && self.dialog.is_none()
                && self.confirm.is_none()
                && self.popup.is_none(),
        );
        if let Some(dialog) = &mut self.dialog {
            if let Some(job) = dialog.show_at(
                ctx,
                owner,
                self.dialog_anchor,
                self.progress_rect,
                self.cfg.motion,
            ) {
                self.cmds.push(Cmd::Run(job));
            }
            if let Some(path) = dialog.take_existing_repository() {
                self.cmds.push(Cmd::Path(path));
            }
            if let Some(target) = dialog.request_remote_branch.take() {
                self.cmds.push(Cmd::Action(Action::GetBranch, target));
            }
            if dialog.closed {
                self.dialog = None;
                self.dialog_anchor = Rect::NOTHING;
                ctx.request_repaint();
            }
            return;
        }
        if let Some((question, job)) = &self.confirm {
            let mut run = false;
            let hunk = job.title == "Discard hunk";
            let title = if hunk {
                "Discard hunk"
            } else {
                "Confirm Git operation"
            };
            let close = overlay(ctx, title, 450., |ui| {
                ScrollArea::vertical()
                    .max_height(available(ui))
                    .show(ui, |ui| {
                        ui.label(question);
                    });
                ui.add_space(7.);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let color = if job.title == "Commit" {
                        rgb(0x196bbc)
                    } else {
                        rgb(0xb93036)
                    };
                    run = primary(ui, if hunk {"Discard"}else{&job.title}, color);
                    let cancel=ui.button("Cancel").clicked();
                    if hunk && !cancel {
                        ui.with_layout(Layout::left_to_right(Align::Center),|ui| {
                            ui.label(RichText::new("Enter to confirm  ·  Esc to cancel").size(11.).weak());
                        });
                        run |= ui.input(|i|i.events.iter().any(|e|matches!(e, Event::Key {key:Key::Enter,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())));
                    }
                    cancel || run
                })
                .inner
            });
            if close && let Some((_, job)) = self.confirm.take() {
                if run {
                    self.cmds.push(Cmd::Run(job));
                } else if job.title == "Commit" {
                    self.tabs[self.active].after_push = false;
                }
            }
            return;
        }
        let Some(view) = self.popup else {
            let tab = &mut self.tabs[self.active];
            if !tab.errors.is_empty() && error_window(ctx, tab, self.palette, &self.pool) {
                tab.errors.clear();
                ctx.request_repaint();
            }
            return;
        };
        if view == Popup::Quick {
            if Dialog::command_palette(ctx, 584., |ui| self.quick_window(ui)) {
                self.popup = None;
                self.query.clear();
                self.focus_query = true;
            }
            return;
        }
        let (title, width) = match view {
            Popup::Update => ("Check for Updates", 410.),
            Popup::Preferences => ("Preferences", 512.),
            Popup::Workspace => ("Workspaces", 438.),
            Popup::Help => ("Keyboard shortcuts", 445.),
            Popup::Stats => ("Repository statistics", 512.),
            Popup::Rebase => ("Interactive rebase", 672.),
            Popup::Log => ("Git operations", 625.),
            Popup::Accounts | Popup::Quick => return,
        };
        let close = overlay(ctx, title, width, |ui| match view {
            Popup::Update => self.updater.show(
                ui,
                self.tabs.iter().any(Tab::busy),
                self.tabs
                    .iter()
                    .any(|t| !t.description.is_empty() || !t.message.is_empty()),
            ),
            Popup::Workspace => self.workspace_window(ui),
            Popup::Preferences => self.preference_window(ui),
            Popup::Log => log_window(ui, &mut self.tabs[self.active], self.palette),
            Popup::Stats => stats_window(ui, &self.tabs[self.active], self.palette),
            Popup::Rebase => {
                let id = Id::new("redgit_rebase");
                if let Some(mut editor) =
                    ctx.data(|d| d.get_temp::<redgit::actions::RebaseEditor>(id))
                {
                    if let Some(job) = editor.ui(ui) {
                        self.cmds.push(Cmd::Run(job));
                        return true;
                    }
                    false
                } else {
                    true
                }
            }
            Popup::Help => shortcuts_window(ui, self.palette),
            Popup::Accounts | Popup::Quick => false,
        });
        if close && !self.updater.installing() {
            self.popup = None;
            if view == Popup::Update {
                self.updater = super::update::Updater::Idle;
            }
            if view == Popup::Rebase {
                ctx.data_mut(|d| {
                    d.remove::<redgit::actions::RebaseEditor>(Id::new("redgit_rebase"))
                });
            }
        }
    }

    fn preference_window(&mut self, ui: &mut Ui) -> bool {
        let cfg = &mut self.cfg;
        let old = (cfg.tree, cfg.watch, cfg.limit);
        ScrollArea::vertical()
            .max_height(available(ui))
            .show(ui, |ui| {
                ui.strong("Appearance");
                ui.horizontal(|ui| {
                    for (label, system, dark) in [
                        ("Light", false, false),
                        ("Dark", false, true),
                        ("Follow system", true, false),
                    ] {
                        let selected = cfg.system == system && (system || cfg.dark == dark);
                        if ui.selectable_label(selected, label).clicked() {
                            cfg.system = system;
                            if !system {
                                cfg.dark = dark;
                            }
                        }
                    }
                });
                ui.columns(2,|cols|{
                    let mut reduce = !cfg.motion;
                    if cols[0].checkbox(&mut reduce,"Reduce motion").changed(){cfg.motion = !reduce;}
                    cols[0].checkbox(&mut cfg.compact,"Compact sidebar");
                    cols[0].checkbox(&mut cfg.tree,"Group files by folder");
                    cols[1].checkbox(&mut cfg.right,"Commit details on the right");
                    cols[1].checkbox(&mut cfg.split,"Side-by-side diff");
                    if cols[1].button("Reset panel sizes").clicked(){
                        let base=Config::default();
                        cfg.sidebar=base.sidebar;cfg.history=base.history;cfg.file_width=base.file_width;
                        cfg.commit_h=base.commit_h;cfg.detail_width=base.detail_width;cfg.stage_ratio=base.stage_ratio;
                    }
                });
                ui.separator();
                ui.strong("Repositories");
                ui.checkbox(&mut cfg.keep_repo_view, "Keep the same view when switching repositories")
                    .on_hover_text("Keep Local Changes or History and the selected Commit, Changes or File Tree tab. Each repository keeps its own draft and selection.");
                ui.checkbox(&mut cfg.restore,"Reopen the last workspace on startup");
                ui.checkbox(&mut cfg.watch,"Refresh when files change");
                ui.horizontal(|ui|{
                    ui.label("Check upstream");
                    ComboBox::from_id_salt("auto_fetch").selected_text(if cfg.fetch_minutes==0{"Off".to_string()}else{format!("Every {} min",cfg.fetch_minutes)}).show_ui(ui,|ui|{
                        for n in [0,2,5,10,15,30,60]{ui.selectable_value(&mut cfg.fetch_minutes,n,if n==0{"Off".into()}else{format!("Every {n} min")});}
                    });
                });
                ui.weak("Active tab only. Updates tracking refs without merging or prompting for sign-in.");
                ui.horizontal(|ui| {
                    ui.label("History limit");
                    ComboBox::from_id_salt("limit")
                        .width(120.)
                        .selected_text(cfg.limit.to_string())
                        .show_ui(ui, |ui| {
                            for n in [500, 1000, 5000, 10000, 20000, 50000, 100000] {
                                ui.selectable_value(&mut cfg.limit, n, n.to_string());
                            }
                        });
                    ui.weak("commits");
                });
                ui.separator();
                ui.label("Git executable");
                ui.add(
                    Label::new(RichText::new(redgit::git_exe().display().to_string()).monospace())
                        .wrap(),
                );
            });
        if old != (cfg.tree, cfg.watch, cfg.limit) {
            for tab in &mut self.tabs {
                if old.0 != cfg.tree {
                    tab.rebuild(cfg.tree);
                }
                if old.1 != cfg.watch {
                    tab.monitor = if cfg.watch && tab.ready {
                        Monitor::new(&tab.root, &tab.dir, ui.ctx().clone())
                    } else {
                        None
                    };
                    if cfg.watch && tab.ready {
                        tab.refresh(&self.pool);
                    }
                }
                if old.2 != cfg.limit {
                    tab.limit = cfg.limit;
                    if tab.ready {
                        tab.history(&self.pool);
                    }
                }
            }
        }
        done(ui)
    }

    fn workspace_window(&mut self, ui: &mut Ui) -> bool {
        let busy = self.tabs.iter().any(Tab::busy);
        let mut open = None;
        let p = self.palette;
        let current = self
            .tabs
            .iter()
            .filter(|t| !t.root.as_os_str().is_empty())
            .count()
            + self.workspace_queue.len();
        let h = (available(ui) - 100.).max(90.);
        ScrollArea::vertical().max_height(h).show(ui, |ui| {
            for (i, item) in self.cfg.workspaces.iter().enumerate() {
                let selected = i == self.workspace;
                let count = if selected {
                    current
                } else {
                    item.repositories.len()
                };
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 33.), Sense::hover());
                let response = hit(ui, rect, ("workspace", i), p, selected);
                clipped(
                    ui,
                    rect.shrink2(vec2(10., 0.))
                        .shrink2(vec2(0., 1.))
                        .with_max_x(rect.right() - 95.),
                    &item.name,
                    p.text,
                    selected,
                );
                text(
                    ui,
                    rect.right_center() - vec2(10., 0.),
                    Align2::RIGHT_CENTER,
                    &format!("{count} repos"),
                    12.,
                    p.muted,
                );
                if !busy && response.clicked() {
                    open = Some(i);
                }
            }
        });
        ui.separator();
        if busy {
            ui.colored_label(
                p.gold,
                "Finish running Git operations before switching workspaces.",
            );
        }
        let value = ui.add(
            TextEdit::singleline(&mut self.new_workspace)
                .hint_text("New workspace name")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(7, 6)),
        );
        let name = self.new_workspace.trim();
        let unique = !self
            .cfg
            .workspaces
            .iter()
            .any(|w| w.name.eq_ignore_ascii_case(name));
        let valid = !name.is_empty() && name.len() < 128 && unique && !busy;
        if !unique {
            ui.colored_label(p.red, "A workspace already uses that name.");
        }
        if ui
            .add_enabled(valid, Button::new("Create and switch"))
            .clicked()
            || (valid && value.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        {
            open = Some(self.cfg.workspaces.len());
            self.cfg.workspaces.push(Workspace {
                name: name.to_owned(),
                ..Default::default()
            });
            self.new_workspace.clear();
        }
        if let Some(i) = open {
            if i != self.workspace {
                self.cmds.push(Cmd::Switch(i));
            }
            return true;
        }
        false
    }
}

fn log_window(ui: &mut Ui, tab: &mut Tab, p: Palette) -> bool {
    ui.horizontal(|ui| {
        ui.strong(&tab.name);
        ui.weak(format!("{} recent operations", tab.log.len()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_enabled(!tab.log.is_empty(), Button::new("Clear"))
                .clicked()
            {
                tab.log.clear();
            }
            if ui
                .add_enabled(!tab.log.is_empty(), Button::new("Copy all"))
                .clicked()
            {
                ui.ctx().copy_text(
                    tab.log
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                );
            }
        });
    });
    if tab.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(&tab.progress);
        });
    }
    if tab.log.is_empty() && !tab.busy() {
        ui.weak("Completed Git operations for this tab will appear here.");
    }
    ScrollArea::vertical()
        .max_height((available(ui) - 40.).max(100.))
        .show(ui, |ui| {
            for entry in &tab.log {
                let (label, body) = entry.split_once('\n').unwrap_or((entry, ""));
                ui.separator();
                ui.colored_label(
                    if label.ends_with("Failed") {
                        p.red
                    } else {
                        p.green
                    },
                    label,
                );
                ui.add(
                    Label::new(RichText::new(body).monospace())
                        .wrap()
                        .selectable(true),
                );
            }
            if !tab.errors.is_empty() && !tab.log.iter().any(|entry| entry.ends_with(&tab.errors)) {
                ui.colored_label(p.red, &tab.errors);
            }
        });
    done(ui)
}

struct Stats {
    fingerprint: (usize, usize, u64, String),
    authors: Vec<(String, usize)>,
    months: Vec<(String, usize)>,
    merges: usize,
    contributors: usize,
}

impl Stats {
    fn for_tab(ui: &Ui, t: &Tab) -> Arc<Self> {
        let id = Id::new("redgit_stats_cache");
        let fingerprint = (
            t.id,
            t.commits.len(),
            t.seq[3],
            t.commits
                .first()
                .map(|c| c.sha.to_owned())
                .unwrap_or_default(),
        );
        if let Some(stats) = ui.data(|d| d.get_temp::<Arc<Self>>(id))
            && stats.fingerprint == fingerprint
        {
            return stats;
        }
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut monthly: HashMap<&str, usize> = HashMap::new();
        let mut merges = 0;
        for c in t.commits.iter().filter(|c| !c.is_stash()) {
            *counts.entry(&c.author).or_default() += 1;
            if let Some(month) = c.date.get(..7) {
                *monthly.entry(month).or_default() += 1;
            }
            if c.parents.len() > 1 {
                merges += 1;
            }
        }
        let contributors = counts.len();
        let mut authors: Vec<_> = counts.into_iter().collect();
        authors.sort_unstable_by_key(|(k, n)| (std::cmp::Reverse(*n), *k));
        let authors = authors
            .into_iter()
            .take(8)
            .map(|(k, n)| (k.to_owned(), n))
            .collect();
        let mut months: Vec<_> = monthly.into_iter().collect();
        months.sort_unstable_by_key(|(k, _)| *k);
        let months = months
            .into_iter()
            .rev()
            .take(10)
            .map(|(k, n)| (k.to_owned(), n))
            .collect();
        let result = Arc::new(Self {
            fingerprint,
            authors,
            months,
            merges,
            contributors,
        });
        ui.data_mut(|d| d.insert_temp(id, result.clone()));
        result
    }
}

fn bars(ui: &mut Ui, items: &[(String, usize)], p: Palette, color: Color32) {
    let max = items.iter().map(|item| item.1).max().unwrap_or(1);
    for (name, n) in items {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
        let left = r.left() + r.width() * 0.35;
        let span = r.right() - left - 65.;
        clipped(ui, r.with_max_x(left - 10.), name, p.text, false);
        let bg = box_at(left, r.center().y - 4., span, 8.);
        ui.painter().rect_filled(bg, 4, p.gap);
        ui.painter().rect_filled(
            bg.with_max_x(left + (span * (*n as f32 / max as f32)).max(3.)),
            4,
            color,
        );
        text(
            ui,
            r.right_center(),
            Align2::RIGHT_CENTER,
            &n.to_string(),
            13.,
            p.muted,
        );
        resp.on_hover_text(format!("{name}  ·  {n} commits"));
    }
}

fn stats_window(ui: &mut Ui, tab: &Tab, p: Palette) -> bool {
    let stats = Stats::for_tab(ui, tab);
    ui.horizontal(|ui| {
        ui.strong(&tab.name);
        ui.weak("Based on the currently loaded history");
    });
    ScrollArea::vertical()
        .max_height((available(ui) - 40.).max(100.))
        .show(ui, |ui| {
            ui.columns(3, |columns| {
                for (ui, (count, label)) in columns.iter_mut().zip([
                    (tab.commit_count, "Commits"),
                    (stats.contributors, "Authors"),
                    (stats.merges, "Merges"),
                ]) {
                    ui.label(RichText::new(count.to_string()).size(22.).color(p.blue));
                    ui.weak(label);
                }
            });
            if !stats.authors.is_empty() {
                ui.separator();
                ui.strong("Top authors");
                bars(ui, &stats.authors, p, p.blue);
                ui.separator();
                ui.strong("Recent active months");
                bars(ui, &stats.months, p, p.green);
            }
        });
    done(ui)
}

fn shortcuts_window(ui: &mut Ui, p: Palette) -> bool {
    let keys = [
        ("Repositories", ""),
        ("Open repository", "Ctrl+O"),
        ("Quick Launch", "Ctrl+P"),
        ("New tab", "Ctrl+T"),
        ("Close tab", "Ctrl+W"),
        ("Restore closed tab", "Ctrl+Shift+T"),
        ("Next tab", "Ctrl+Tab"),
        ("Previous tab", "Ctrl+Shift+Tab"),
        ("Quit RedGit", "Ctrl+Q"),
        ("Refresh", "F5"),
        ("History", ""),
        ("Local Changes / focus commit message", "Ctrl+1"),
        ("History", "Ctrl+2"),
        ("Go to HEAD", "Ctrl+0"),
        ("Stashes", "Ctrl+3"),
        ("Find", "Ctrl+F"),
        ("Search commits", "Ctrl+Shift+F"),
        ("Filter current branch", "Ctrl+Shift+A"),
        ("Tag HEAD", "Ctrl+Shift+G"),
        ("Changes", ""),
        ("Stage or unstage selection", "Space / Enter"),
        ("Stage all visible files", "Ctrl+Alt+Shift+S"),
        ("Unstage all visible files", "Ctrl+Shift+U"),
        ("Commit", "Ctrl+Enter"),
        ("Stage visible files and commit", "Ctrl+Alt+Enter"),
        ("Commit and open Push", "Ctrl+Shift+Enter"),
        ("Keyboard shortcuts", "F1"),
        ("Close dialog", "Esc"),
    ];
    ScrollArea::vertical()
        .max_height(available(ui))
        .show(ui, |ui| {
            for (action, keys) in keys {
                if keys.is_empty() {
                    ui.strong(action);
                    ui.separator();
                    continue;
                }
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
                let key = text(
                    ui,
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    keys,
                    12.5,
                    p.blue,
                );
                clipped(ui, r.with_max_x(key.left() - 6.), action, p.text, false);
            }
        });
    done(ui)
}
