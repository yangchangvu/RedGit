use super::Popup;
use super::*;
use std::collections::HashMap;

fn overlay_close_button(ui: &mut Ui) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "Close"));
    let dark = ui.visuals().dark_mode;
    let hot = response.hovered() || response.has_focus();
    let pressed = response.is_pointer_button_down_on();
    let amt = ui.ctx().animate_bool(response.id.with("hover"), hot);
    let paint = ui.painter();
    let (danger_bg, danger_border, danger_fg) = if dark {
        (
            Color32::from_rgba_unmultiplied(235, 87, 94, if pressed { 66 } else { 42 }),
            Color32::from_rgba_unmultiplied(255, 128, 134, 110),
            Color32::from_rgb(255, 148, 152),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(200, 48, 56, if pressed { 44 } else { 26 }),
            Color32::from_rgba_unmultiplied(200, 48, 56, 85),
            Color32::from_rgb(196, 43, 28),
        )
    };
    let idle_fill = if dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 10)
    } else {
        Color32::from_rgba_unmultiplied(25, 40, 61, 10)
    };
    let idle_stroke = ui
        .visuals()
        .widgets
        .inactive
        .bg_stroke
        .color
        .gamma_multiply(0.55);
    let fill = if amt > 0. {
        idle_fill.lerp_to_gamma(danger_bg, amt)
    } else {
        idle_fill
    };
    let border = if response.has_focus() {
        ui.visuals().hyperlink_color
    } else if amt > 0. {
        idle_stroke.lerp_to_gamma(danger_border, amt)
    } else {
        idle_stroke
    };
    paint.rect(
        rect,
        6,
        fill,
        Stroke::new(if response.has_focus() { 1.5 } else { 1.0_f32 }, border),
        StrokeKind::Inside,
    );
    let fg = ui.visuals().weak_text_color().lerp_to_gamma(danger_fg, amt);
    let c = rect.center();
    let r = 4.25;
    let stroke = Stroke::new(1.6_f32, fg);
    paint.line_segment([c + vec2(-r, -r), c + vec2(r, r)], stroke);
    paint.line_segment([c + vec2(r, -r), c + vec2(-r, r)], stroke);
    let clicked = response.clicked();
    response.on_hover_text("Close  ·  Esc");
    clicked
}

fn overlay(
    ctx: &Context,
    title: &'static str,
    width: f32,
    content: impl FnOnce(&mut Ui) -> bool,
) -> bool {
    let modal = Modal::new(Id::new(("redgit_overlay", title)))
        .frame(
            Frame::popup(&ctx.style())
                .corner_radius(11)
                .inner_margin(17),
        )
        .backdrop_color(Color32::from_black_alpha(76))
        .show(ctx, |ui| {
            ui.set_width(width.min((ctx.content_rect().width() - 55.).max(240.)));
            ui.spacing_mut().item_spacing = vec2(7., 6.);
            ui.spacing_mut().button_padding = vec2(10., 4.);
            let mut close = false;
            ui.horizontal(|ui| {
                ui.heading(title);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close = overlay_close_button(ui);
                });
            });
            ui.separator();
            close || content(ui)
        });
    modal.should_close() || modal.inner
}

fn available(ui: &Ui) -> f32 {
    (ui.ctx().content_rect().height() - 165.).clamp(120., 550.)
}

fn primary(ui: &mut Ui, title: &str, fill: Color32) -> bool {
    let resp = ui
        .add(
            Button::new(RichText::new(title).strong().color(Color32::WHITE))
                .fill(fill)
                .stroke(Stroke::NONE)
                .corner_radius(6)
                .min_size(vec2(82., 28.)),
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
            if dialog.closed {
                self.dialog = None;
                self.dialog_anchor = Rect::NOTHING;
                ctx.request_repaint();
            }
            return;
        }
        if let Some((question, job)) = &self.confirm {
            let mut run = false;
            let close = overlay(ctx, "Confirm Git operation", 404., |ui| {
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
                    run = primary(ui, &job.title, color);
                    ui.button("Cancel").clicked() || run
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
            return;
        };
        let (title, width) = match view {
            Popup::Update => ("Check for Updates", 410.),
            Popup::Preferences => ("Preferences", 430.),
            Popup::Workspace => ("Workspaces", 438.),
            Popup::Quick => ("Quick Launch", 562.),
            Popup::Help => ("Keyboard shortcuts", 445.),
            Popup::Stats => ("Repository statistics", 512.),
            Popup::Rebase => ("Interactive rebase", 672.),
            Popup::Log => ("Git operations", 625.),
            Popup::Accounts => return,
        };
        let close = overlay(ctx, title, width, |ui| match view {
            Popup::Update => self.updater.show(
                ui,
                self.tabs.iter().any(Tab::busy),
                self.tabs
                    .iter()
                    .any(|t| !t.description.is_empty() || !t.message.is_empty()),
            ),
            Popup::Quick => self.quick_window(ui),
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
            Popup::Accounts => false,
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
            if view == Popup::Quick {
                self.query.clear();
                self.focus_query = true;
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
                let mut reduce = !cfg.motion;
                if ui.checkbox(&mut reduce, "Reduce motion").changed() {
                    cfg.motion = !reduce;
                }
                ui.checkbox(&mut cfg.compact, "Compact sidebar");
                ui.checkbox(&mut cfg.right, "Show commit details on the right");
                ui.checkbox(&mut cfg.split, "Side-by-side diff");
                ui.checkbox(&mut cfg.tree, "Group changed files in a tree");
                ui.separator();
                ui.strong("Repositories");
                ui.checkbox(&mut cfg.restore, "Reopen the last workspace on startup");
                ui.checkbox(&mut cfg.watch, "Refresh when files change");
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
                if ui.button("Reset panel sizes").clicked() {
                    let base = Config::default();
                    cfg.sidebar = base.sidebar;
                    cfg.history = base.history;
                    cfg.file_width = base.file_width;
                    cfg.commit_h = base.commit_h;
                    cfg.detail_width = base.detail_width;
                    cfg.stage_ratio = base.stage_ratio;
                }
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

    fn quick_window(&mut self, ui: &mut Ui) -> bool {
        let p = self.palette;
        let state = ui.make_persistent_id("quick-row");
        let mut selected = ui.data(|d| d.get_temp::<usize>(state)).unwrap_or(0);
        let mut reposition = false;
        let edit = ui.add(
            TextEdit::singleline(&mut self.query)
                .hint_text("Find tabs, repositories or commands")
                .desired_width(f32::INFINITY)
                .margin(Margin::symmetric(9, 7)),
        );
        if self.focus_query || edit.changed() {
            self.focus_query = false;
            selected = 0;
            reposition = true;
        }
        edit.request_focus();
        let needle = self.query.trim().to_lowercase();
        let words: Vec<_> = needle.split_whitespace().collect();
        let mut options = Vec::<(String, String, Cmd)>::new();
        let mut add = |name: &str, label: &str, cmd: Cmd| {
            if !words.is_empty() {
                let item = format!("{name} {label}").to_lowercase();
                if !words.iter().all(|w| item.contains(w)) {
                    return;
                }
            }
            options.push((name.to_string(), label.to_string(), cmd));
        };
        for (idx, t) in self.tabs.iter().enumerate() {
            if t.ready {
                add(
                    &t.name,
                    if idx == self.active {
                        "Current tab"
                    } else {
                        "Switch tab"
                    },
                    Cmd::Activate(idx),
                );
            }
        }
        add("Open repository", "Ctrl+O", Cmd::Open);
        add(
            "Clone repository",
            "Git",
            Cmd::Action(Action::Clone, String::new()),
        );
        add(
            "Initialize repository",
            "Git",
            Cmd::Action(Action::Init, String::new()),
        );
        if self.tabs[self.active].ready {
            add("Local Changes", "Ctrl+1", Cmd::Page(Page::Local));
            add("All Commits", "Ctrl+2", Cmd::Page(Page::History));
            add("Stashes", "Ctrl+3", Cmd::Page(Page::Stash));
            add("Refresh", "F5", Cmd::Refresh);
            add("Show in folder", "Repository", Cmd::Folder);
            add("Open in console", "Repository", Cmd::Console);
            add("Git accounts", "Repository", Cmd::Accounts);
            add("Repository statistics", "History", Cmd::Stats);
            add("Git operations", "Log", Cmd::Log);
            add("Interactive rebase", "Git", Cmd::InteractiveRebase);
            for action in [
                Action::Fetch,
                Action::Pull,
                Action::Push,
                Action::Stash,
                Action::Branch,
                Action::Tag,
                Action::Checkout,
                Action::Rebase,
                Action::Merge,
                Action::ApplyPatch,
                Action::FormatPatch,
                Action::Archive,
                Action::AddRemote,
                Action::AddWorktree,
                Action::UpdateSubmodules,
                Action::AddSubmodule,
                Action::Lfs,
                Action::Bisect,
                Action::GarbageCollect,
            ] {
                add(action.label(), "Git", Cmd::Action(action, String::new()));
            }
        }
        add("Workspaces", "Window", Cmd::Workspace);
        add("Preferences", "Settings", Cmd::Preferences);
        add("Keyboard shortcuts", "F1", Cmd::Help);
        for path in &self.cfg.recent {
            if !self.tabs.iter().any(|t| &t.root == path) {
                add(&path.to_string_lossy(), "Recent", Cmd::Path(path.clone()));
            }
        }
        if options.is_empty() {
            ui.weak("No matching repositories or commands");
            return false;
        }
        let n = options.len();
        selected = selected.min(n - 1);
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
            selected = (selected + 1) % n;
            reposition = true;
        }
        if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
            selected = (selected + n - 1) % n;
            reposition = true;
        }
        let mut chosen = ui.input(|i| i.key_pressed(Key::Enter)).then_some(selected);
        let mut list = ScrollArea::vertical()
            .max_height(available(ui).min(353.))
            .id_salt("quick-options");
        if reposition {
            list = list.vertical_scroll_offset((selected.saturating_sub(5)) as f32 * 33.);
        }
        list.show_rows(ui, 27., n, |ui, range| {
            for idx in range {
                let (name, kind, _) = &options[idx];
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 27.), Sense::hover());
                let response = hit(ui, r, ("opt", idx), p, selected == idx);
                clipped(
                    ui,
                    r.shrink2(vec2(8., 0.)).with_max_x(r.right() - 100.),
                    name,
                    p.text,
                    false,
                );
                text(
                    ui,
                    r.right_center() - vec2(9., 0.),
                    Align2::RIGHT_CENTER,
                    kind,
                    12.,
                    p.muted,
                );
                if response.clicked() {
                    chosen = Some(idx);
                }
            }
        });
        ui.data_mut(|d| d.insert_temp(state, selected));
        if let Some(i) = chosen {
            self.cmds.push(options.swap_remove(i).2);
            true
        } else {
            false
        }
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
        for c in &t.commits {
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
                    (tab.commits.len(), "Commits"),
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
        ("All Commits", "Ctrl+2"),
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
