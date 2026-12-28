use super::history::action_menu;
use super::*;
fn menu_cmd(ui: &mut Ui, label: &str, cmds: &mut Vec<Cmd>, c: Cmd) {
    let button = if let Some((text, key)) = label.rsplit_once("  ")
        && (key.starts_with("Ctrl+") || key.starts_with('F') && key[1..].parse::<u8>().is_ok())
    {
        Button::new(text.trim_end()).shortcut_text(key)
    } else {
        Button::new(label)
    };
    if ui.add(button).clicked() {
        ui.close();
        cmds.push(c)
    }
}
fn tools_menu(ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    menu_cmd(ui, "Git operations", cmds, Cmd::Log);
    menu_cmd(ui, "Statistics", cmds, Cmd::Stats);
    ui.separator();
    action_menu(
        ui,
        cmds,
        &[
            Action::ApplyPatch,
            Action::FormatPatch,
            Action::Archive,
            Action::Bisect,
            Action::Lfs,
            Action::GarbageCollect,
        ],
        "",
    );
    ui.separator();
    action_menu(
        ui,
        cmds,
        &[
            Action::AddRemote,
            Action::AddWorktree,
            Action::AddSubmodule,
            Action::UpdateSubmodules,
        ],
        "",
    );
}
fn title_action(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    label: &str,
    glyph: &str,
    p: Palette,
) -> Response {
    let resp = hit(ui, rect, id, p, false);
    let ink = if resp.hovered() || resp.has_focus() {
        p.blue
    } else {
        p.text
    };
    icon(ui, rect.left_center() + vec2(14., 0.), glyph, 13., ink);
    clipped(
        ui,
        box_at(
            rect.left() + 27.,
            rect.top(),
            rect.width() - 31.,
            rect.height(),
        ),
        label,
        ink,
        false,
    );
    resp
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ToolbarBadge {
    Count(usize),
    Dot,
}

fn format_badge(n: usize) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

fn toolbar_badge(idx: usize, refs: &Refs) -> Option<(ToolbarBadge, String)> {
    match idx {
        // Pull: show exact behind commit count
        2 if refs.behind > 0 => Some((
            ToolbarBadge::Count(refs.behind),
            format!(
                "Pull  ·  {} commit{} behind upstream",
                refs.behind,
                if refs.behind == 1 { "" } else { "s" }
            ),
        )),
        // Push: show exact ahead commit count, or dot if local branch isn't published to remote yet
        3 if refs.ahead > 0 => Some((
            ToolbarBadge::Count(refs.ahead),
            format!(
                "Push  ·  {} commit{} ahead of upstream",
                refs.ahead,
                if refs.ahead == 1 { "" } else { "s" }
            ),
        )),
        3 if refs.upstream.is_empty()
            && !refs.remotes.is_empty()
            && !refs.branch.is_empty()
            && refs.branch != "HEAD" =>
        {
            Some((
                ToolbarBadge::Dot,
                format!("Push  ·  Publish '{}' to remote", refs.branch),
            ))
        }
        // Stash: show saved stash count
        4 if !refs.stashes.is_empty() => Some((
            ToolbarBadge::Count(refs.stashes.len()),
            format!(
                "Stash  ·  {} saved stash{}",
                refs.stashes.len(),
                if refs.stashes.len() == 1 { "" } else { "es" }
            ),
        )),
        _ => None,
    }
}

fn paint_toolbar_badge(
    ui: &Ui,
    btn: Rect,
    lift: f32,
    idx: usize,
    badge: &ToolbarBadge,
    p: Palette,
) {
    let paint = ui.painter();
    let cy = btn.top() + 8.5 - lift;
    match *badge {
        ToolbarBadge::Count(n) => {
            let label = format_badge(n);
            let (fill, ink, border) = match idx {
                2 => (p.blue, Color32::WHITE, p.soft),
                3 => (p.green, Color32::WHITE, p.soft),
                _ => (p.select, p.text, p.soft),
            };
            let g = paint.layout_no_wrap(label, bold(9.5), ink);
            let h = 14.5;
            let w = (g.size().x + 7.5).max(h);
            let cx = (btn.center().x + 12.5).min(btn.right() - w * 0.5 - 1.5);
            let pill = Rect::from_center_size(pos2(cx, cy), vec2(w, h));
            paint.rect(
                pill,
                h * 0.5,
                fill,
                Stroke::new(1.3_f32, border),
                StrokeKind::Outside,
            );
            paint.galley(pill.center() - g.size() * 0.5, g, ink);
        }
        ToolbarBadge::Dot => {
            let fill = if idx == 3 { p.gold } else { p.blue };
            let center = pos2((btn.center().x + 10.5).min(btn.right() - 6.), cy);
            paint.circle(center, 3.6, fill, Stroke::new(1.3_f32, p.soft));
        }
    }
}

impl App {
    pub(super) fn chrome(&mut self, ui: &mut Ui, r: Rect) {
        let p = self.palette;
        let cfg = &mut self.cfg;
        let t = &self.tabs[self.active];
        let cmds = &mut self.cmds;
        let y = r.top();
        let x = r.left();
        let end = r.right();
        let menu_rect = box_at(x + 7., y, 365., 26.);
        let mut bar = ui.new_child(
            UiBuilder::new()
                .max_rect(menu_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        // Resolve the active root before drawing any popup. This also handles
        // moving left, when the new menu precedes the old one in paint order.
        let key = ui.id().with("root-menu-layout");
        if ui.is_enabled()
            && egui::Popup::is_any_open(ui.ctx())
            && let Some(last) = ui.data(|d| d.get_temp::<[(Rect, Id); 5]>(key))
            && last
                .iter()
                .any(|(_, id)| egui::Popup::is_id_open(ui.ctx(), *id))
            && let Some((_, id)) = last
                .iter()
                .find(|(rect, _)| ui.rect_contains_pointer(*rect))
            && !egui::Popup::is_id_open(ui.ctx(), *id)
            && !ui.input(|i| i.pointer.any_click() || i.key_pressed(Key::Escape))
        {
            egui::Popup::open_id(ui.ctx(), *id);
            ui.ctx().request_repaint();
        }
        let mut roots = [(Rect::NOTHING, Id::NULL); 5];
        MenuBar::new().ui(&mut bar, |ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            let v = ui.visuals_mut();
            v.override_text_color = Some(p.text);
            for widget in [
                &mut v.widgets.hovered,
                &mut v.widgets.active,
                &mut v.widgets.open,
            ] {
                widget.weak_bg_fill = p.select;
                widget.bg_fill = p.select;
                widget.bg_stroke = Stroke::NONE;
                widget.corner_radius = 6.into();
                widget.expansion = 0.;
            }
            ui.spacing_mut().button_padding = vec2(10., 2.);
            ui.spacing_mut().interact_size.y = 25.;
            let mut root_menu = |index: usize, title: &str, body: &mut dyn FnMut(&mut Ui)| {
                let response = ui.menu_button(title, body).response;
                roots[index] = (response.rect, egui::Popup::default_response_id(&response));
            };
            root_menu(0, "File", &mut |ui| {
                menu_cmd(
                    ui,
                    "New tab                           Ctrl+T",
                    cmds,
                    Cmd::New,
                );
                menu_cmd(ui, "Open repository…        Ctrl+O", cmds, Cmd::Open);
                action_menu(ui, cmds, &[Action::Clone, Action::Init], "");
                ui.menu_button("Open recent", |ui| {
                    for path in &cfg.recent {
                        menu_cmd(ui, &path.to_string_lossy(), cmds, Cmd::Path(path.clone()))
                    }
                });
                menu_cmd(ui, "Import from Fork", cmds, Cmd::ImportFork);
                ui.separator();
                menu_cmd(ui, "Accounts…", cmds, Cmd::Accounts);
                menu_cmd(ui, "Preferences…", cmds, Cmd::Preferences);
                ui.separator();
                menu_cmd(
                    ui,
                    "Close tab                      Ctrl+W",
                    cmds,
                    Cmd::Close(self.active),
                );
                if ui
                    .add(Button::new("Quit").shortcut_text("Ctrl+Q"))
                    .clicked()
                {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close)
                }
            });
            root_menu(1, "View", &mut |ui| {
                menu_cmd(
                    ui,
                    "Local Changes        Ctrl+1",
                    cmds,
                    Cmd::Page(Page::Local),
                );
                menu_cmd(
                    ui,
                    "History            Ctrl+2",
                    cmds,
                    Cmd::Page(Page::History),
                );
                menu_cmd(ui, "Stashes                    Ctrl+3", cmds, Cmd::Stashes);
                menu_cmd(ui, "Hidden files", cmds, Cmd::ShowHidden);
                menu_cmd(ui, "Refresh                     F5", cmds, Cmd::Refresh);
            });
            root_menu(2, "Repository", &mut |ui| {
                ui.add_enabled_ui(t.ready, |ui| {
                    action_menu(
                        ui,
                        cmds,
                        &[
                            Action::Fetch,
                            Action::Pull,
                            Action::Push,
                            Action::Stash,
                            Action::Branch,
                            Action::Tag,
                            Action::Checkout,
                            Action::Merge,
                            Action::Rebase,
                            Action::Reset,
                        ],
                        "",
                    );
                    menu_cmd(ui, "Interactive rebase…", cmds, Cmd::InteractiveRebase);
                    ui.separator();
                    ui.menu_button("Tools", |ui| tools_menu(ui, cmds));
                });
            });
            root_menu(3, "Window", &mut |ui| {
                menu_cmd(ui, "Workspaces", cmds, Cmd::Workspace);
                menu_cmd(ui, "Reopen closed tab", cmds, Cmd::Restore);
                ui.separator();
                for (i, t) in self.tabs.iter().enumerate() {
                    menu_cmd(ui, &t.name, cmds, Cmd::Activate(i))
                }
            });
            root_menu(4, "Help", &mut |ui| {
                menu_cmd(ui, "Keyboard shortcuts       F1", cmds, Cmd::Help);
                menu_cmd(ui, "Check for Updates…", cmds, Cmd::Update);
                if ui.button("RedGit on GitHub").clicked() {
                    ui.ctx()
                        .open_url(OpenUrl::new_tab("https://github.com/yangchangvu/RedGit"));
                    ui.close()
                }
                ui.separator();
                ui.weak(format!("RedGit {}", env!("CARGO_PKG_VERSION")));
            });
        });
        ui.data_mut(|d| d.insert_temp(key, roots));
        let drag = box_at(x + 372., y + 1., r.width() - 740., 31.);
        let title = ui.interact(drag, ui.id().with("title"), Sense::click_and_drag());
        let maximized = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
        if title.drag_started() {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag)
        }
        if double_click(&title, "title") {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!maximized))
        }
        let title_galley =
            ui.painter()
                .layout_no_wrap("RedGit".into(), FontId::proportional(13.), p.text);
        let ver_text = concat!("v", env!("CARGO_PKG_VERSION"));
        let ver_galley =
            ui.painter()
                .layout_no_wrap(ver_text.into(), FontId::proportional(11.), p.muted);
        let pill_w = ver_galley.size().x + 10.;
        let pill_h = 17.;
        let gap = 6.;
        let total_w = title_galley.size().x + gap + pill_w;
        let start_x = r.center().x - total_w * 0.5;
        let cy = y + 16.;
        ui.painter().galley(
            pos2(start_x, cy - title_galley.size().y * 0.5),
            title_galley,
            p.text,
        );
        let pill = Rect::from_min_size(
            pos2(start_x + total_w - pill_w, cy - pill_h * 0.5),
            vec2(pill_w, pill_h),
        );
        ui.painter().rect_filled(pill, 4, p.hover);
        ui.painter()
            .galley(pill.center() - ver_galley.size() * 0.5, ver_galley, p.muted);
        let space = box_at(end - 364., y + 4., 100., 24.);
        if title_action(
            ui,
            space,
            "workspace",
            &cfg.workspaces[self.workspace].name,
            "\u{e8b6}",
            p,
        )
        .clicked()
        {
            cmds.push(Cmd::Workspace);
        }
        let ap = box_at(end - 261., y + 4., 114., 24.);
        if title_action(ui, ap, "preferences", "Preferences", "\u{e713}", p).clicked() {
            cmds.push(Cmd::Preferences);
        }
        for (idx, glyph) in [
            "\u{e921}",
            if maximized { "\u{e923}" } else { "\u{e922}" },
            "\u{e8bb}",
        ]
        .iter()
        .enumerate()
        {
            let rect = box_at(end - 139. + idx as f32 * 45., y + 3., 42., 26.);
            let resp = hit(ui, rect, ("titlebar", idx), p, false);
            let close = idx == 2 && resp.hovered();
            if close {
                ui.painter().rect_filled(rect, 7, rgb(0xc42b1c));
            }
            icon(
                ui,
                rect.center(),
                glyph,
                10.,
                if close { Color32::WHITE } else { p.text },
            );
            if resp.clicked() {
                ui.ctx().send_viewport_cmd(match idx {
                    0 => ViewportCommand::Minimized(true),
                    1 => ViewportCommand::Maximized(!maximized),
                    _ => ViewportCommand::Close,
                })
            }
        }
        let tool = box_at(x + 5., y + 33., r.width() - 10., 48.);
        ui.painter().rect_filled(tool, 9, p.soft);

        let narrow = r.width() < 1100.;
        let mut xx = x + 9.;
        let name = t
            .profile
            .as_ref()
            .map(|v| v.name.as_str())
            .unwrap_or(&t.refs.name);
        let name = if name.is_empty() { "Account" } else { name };
        for (idx, (label, glyph)) in [
            ("Quick Launch", "\u{e721}"),
            ("Fetch", "\u{e896}"),
            ("Pull", "\u{e74e}"),
            ("Push", "\u{e74a}"),
            ("Stash", "\u{e7b8}"),
            ("Branch", "\u{e8ad}"),
            ("Folder", "\u{e8da}"),
            ("Open in", "\u{e8a7}"),
            ("Console", "\u{e756}"),
            ("Tools", "\u{e712}"),
            (name, "\u{e77b}"),
        ]
        .into_iter()
        .enumerate()
        {
            let w = if idx == 0 {
                if narrow { 86. } else { 107. }
            } else if idx == 10 {
                88.
            } else if narrow {
                51.
            } else {
                64.
            };
            if idx == 6 {
                xx = end - 4. * w - 98.
            }
            let btn = box_at(xx + 2., y + 36., w - 4., 43.);
            if (1..=5).contains(&idx) {
                self.toolbar_buttons[idx - 1] = btn;
            }
            let enabled = t.ready || idx == 0 || idx == 10;
            let resp = hit(ui, btn, ("toolbar", idx), p, false);
            let badge = if t.ready {
                toolbar_badge(idx, &t.refs)
            } else {
                None
            };
            let col = if !enabled {
                p.muted.gamma_multiply(0.4)
            } else if resp.hovered() {
                p.blue
            } else if matches!(idx, 2 | 3) && badge.is_some() {
                p.text
            } else {
                p.muted
            };
            // Hover changes color, never the icon's alignment with its neighbors.
            let lift = 0.;
            icon(
                ui,
                pos2(btn.center().x, btn.top() + 14. - lift),
                glyph,
                16.,
                col,
            );
            if let Some((ref kind, _)) = badge {
                paint_toolbar_badge(ui, btn, lift, idx, kind, p);
            }
            let mut label_job = egui::text::LayoutJob::simple_singleline(
                label.into(),
                FontId::proportional(if narrow { 11.25 } else { 12. }),
                col,
            );
            label_job.wrap.max_width = btn.width() - 3.;
            label_job.wrap.max_rows = 1;
            label_job.wrap.break_anywhere = true;
            let g = ui.painter().layout_job(label_job);
            ui.painter().with_clip_rect(btn).galley(
                pos2(
                    btn.center().x - g.size().x / 2.,
                    btn.top() + 32. - g.size().y / 2.,
                ),
                g,
                col,
            );
            if idx == 9 && enabled {
                egui::Popup::menu(&resp).show(|ui| tools_menu(ui, cmds));
            }
            if resp.clicked() && enabled {
                match idx {
                    0 => cmds.push(Cmd::Quick),
                    1..=5 => cmds.push(Cmd::Action(
                        [
                            Action::Fetch,
                            Action::Pull,
                            Action::Push,
                            Action::Stash,
                            Action::Branch,
                        ][idx - 1],
                        "".into(),
                    )),
                    6 => cmds.push(Cmd::Folder),
                    7 => cmds.push(Cmd::Editor),
                    8 => cmds.push(Cmd::Console),
                    10 => cmds.push(Cmd::Accounts),
                    _ => {}
                }
            }
            if idx == 1 && enabled {
                if self.check.as_ref().is_some_and(|check| check.owner == t.id) {
                    resp.on_hover_text("Checking upstream in the background…");
                } else {
                    resp.on_hover_text(t.fetch_tip(cfg.fetch_minutes));
                }
            } else if idx == 10 {
                resp.on_hover_text(&t.refs.email);
            } else if let Some((_, tip)) = badge {
                resp.on_hover_text(tip);
            }
            xx += w;
            if idx == 0 || idx == 9 {
                ui.painter()
                    .vline(xx + 3., y + 43.0..=y + 71., Stroke::new(1_f32, p.line));
                xx += 7.;
            }
        }
        let room = (r.width() - 2. * (self.toolbar_buttons[4].right() - x + 8.)).clamp(162., 382.);
        let mid = Rect::from_center_size(tool.center(), vec2(room.min(245.), 40.));
        let full = Rect::from_center_size(tool.center(), vec2(room, 40.));
        self.progress_rect = mid;
        let t = &mut self.tabs[self.active];
        let (dock, alpha) = t.activity.dock(ui.ctx(), mid, full, cfg.motion);
        if t.ready && alpha < 1. {
            let mut child = ui.new_child(UiBuilder::new().id_salt("repository-pill").max_rect(mid));
            child.set_opacity(1. - alpha);
            if alpha > 0. || t.busy() {
                child.disable();
                child.set_opacity(1. - alpha);
            }
            let ui = &mut child;
            ui.painter().rect_filled(mid, 13, p.gap.gamma_multiply(0.8));
            let hover = ui
                .interact(mid, ui.id().with("central"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if hover.hovered() {
                ui.painter().rect_filled(mid, 13, p.hover);
            }
            if hover.clicked() {
                cmds.push(Cmd::Quick)
            }
            let left = mid.left() + 6.;
            let width = mid.width() - 12.;
            let title_rect = box_at(left, mid.top() + 1., width, 19.);
            let mut title_job =
                egui::text::LayoutJob::simple_singleline(t.name.clone(), bold(12.5), p.text);
            title_job.wrap.max_width = width;
            title_job.wrap.max_rows = 1;
            title_job.wrap.break_anywhere = true;
            let title = ui.painter().layout_job(title_job);
            let paint = ui.painter().with_clip_rect(mid);
            paint.galley(title_rect.center() - title.size() / 2., title, p.text);
            let label = if t.refs.ahead + t.refs.behind > 0 {
                format!("{}  ↑{} ↓{}", t.refs.branch, t.refs.ahead, t.refs.behind)
            } else {
                t.refs.branch.clone()
            };
            paint.text(
                pos2(mid.center().x, mid.top() + 29.),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(11.5),
                p.muted,
            );
        }
        if alpha > 0. {
            let mut status = ui.new_child(UiBuilder::new().id_salt("progress-pill").max_rect(dock));
            if alpha < 0.65 {
                status.disable();
            }
            status.set_opacity(alpha);
            if let Some(cancel) = &t.cancel {
                t.activity
                    .show(&mut status, dock, p, cancel, cfg.motion, t.id);
            } else {
                t.activity.result_pill(&mut status, dock, p, t.id);
            }
        }
        if !t.busy() {
            t.activity.completed(ui, dock, p, t.id);
        }
        let tabbar = box_at(x + 10., y + 84., r.width() - 55., 26.);
        let tab_width = ((tabbar.width() - 3. * self.tabs.len() as f32)
            / self.tabs.len().max(1) as f32)
            .clamp(129., 250.);
        let plus_x = (tabbar.left() + self.tabs.len() as f32 * (tab_width + 3.) + 2.)
            .min(tabbar.right() + 4.);
        surface(ui, tabbar, Color32::TRANSPARENT, "tabs", |ui| {
            ScrollArea::horizontal()
                .auto_shrink([false, false])
                .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing = vec2(3., 0.);
                        let w = tab_width;
                        for (i, tab) in self.tabs.iter().enumerate() {
                            let (rect, _) = ui.allocate_exact_size(vec2(w, 24.), Sense::hover());
                            let body = box_at(rect.left(), rect.top(), w - 23., 24.);
                            let resp = hit(ui, body, ("tab", tab.id), p, false);
                            if i == self.active {
                                ui.painter().rect_filled(rect, 7, p.bg);
                                let key = ui.id().with("tab_scroll");
                                if ui.data_mut(|d| d.get_temp::<usize>(key)) != Some(tab.id) {
                                    ui.scroll_to_rect(rect, None);
                                    ui.data_mut(|d| d.insert_temp(key, tab.id));
                                }
                            }
                            let mut name_area = body.shrink2(vec2(6., 0.));
                            if tab.busy() {
                                let compact = w < 194.;
                                let status = tab.activity.tab_status(ui.ctx(), compact);
                                let g = ui.painter().layout_no_wrap(status, bold(11.), p.blue);
                                let pill = box_at(
                                    body.right() - g.size().x - 12.,
                                    rect.top() + 3.,
                                    g.size().x + 10.,
                                    18.,
                                );
                                ui.painter().rect_filled(pill, 5, p.select);
                                ui.painter()
                                    .galley(pill.center() - g.size() / 2., g, p.blue);
                                name_area.max.x = pill.left() - 5.;
                            }
                            let mark = if !tab.errors.is_empty() {
                                "!  "
                            } else if !tab.changes.is_empty() {
                                "●  "
                            } else {
                                ""
                            };
                            let color = if tab.errors.is_empty() { p.text } else { p.red };
                            let mut job = egui::text::LayoutJob::simple_singleline(
                                format!("{mark}{}", tab.name),
                                FontId::proportional(12.5),
                                color,
                            );
                            job.wrap.max_width = name_area.width().max(1.);
                            job.wrap.max_rows = 1;
                            job.wrap.break_anywhere = true;
                            let galley = ui.painter().layout_job(job);
                            ui.painter()
                                .with_clip_rect(ui.clip_rect().intersect(name_area))
                                .galley(name_area.center() - galley.size() / 2., galley, color);
                            if resp.clicked() {
                                cmds.push(Cmd::Activate(i))
                            }
                            if resp.middle_clicked()
                                || glyph_button(
                                    ui,
                                    box_at(rect.right() - 22., rect.top() + 2., 20., 20.),
                                    &format!("close_{}", tab.id),
                                    "\u{e711}",
                                    "Close tab",
                                    p,
                                )
                            {
                                cmds.push(Cmd::Close(i))
                            }
                            resp.on_hover_text(tab.root.to_string_lossy());
                        }
                    });
                });
        });
        let plus = box_at(plus_x, tabbar.top(), 26., 24.);
        let new_tab = ui
            .interact(plus, ui.id().with("new_tab"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let hot = new_tab.hovered() || new_tab.has_focus();
        let bg = if new_tab.is_pointer_button_down_on() {
            p.select
        } else if hot {
            p.bg
        } else {
            p.soft
        };
        ui.painter().rect_filled(plus, 7, bg);
        let c = plus.center();
        let pen = Stroke::new(1.5_f32, if hot { p.blue } else { p.muted });
        ui.painter()
            .line_segment([c - vec2(5., 0.), c + vec2(5., 0.)], pen);
        ui.painter()
            .line_segment([c - vec2(0., 5.), c + vec2(0., 5.)], pen);
        if new_tab.on_hover_text("New tab   Ctrl+T").clicked() {
            cmds.push(Cmd::New)
        }
    }
    pub(super) fn welcome(&mut self, ui: &mut Ui, r: Rect) {
        let p = self.palette;
        let rect = box_at(
            r.center().x - 322.,
            r.top() + (r.height() * 0.14).min(78.),
            644.,
            r.height() * 0.82,
        );
        // Keep the keyboard ring, border and hover expansion inside the parent.
        // The layout stays aligned with the title, but painting gets a gutter.
        let clip = ui.clip_rect().intersect(r);
        surface(ui, rect, p.bg, "welcome", |ui| {
            ui.set_clip_rect(rect.expand(6.).intersect(clip));
            ui.horizontal(|ui| {
                icon(ui, ui.cursor().min + vec2(18., 21.), "\u{e8ad}", 27., p.red);
                ui.add_space(39.);
                ui.label(RichText::new("RedGit").size(30.).strong());
            });
            ui.add_space(9.);
            ui.label(
                RichText::new("Open a repository or drop a working folder here.")
                    .color(p.muted)
                    .size(15.),
            );
            ui.add_space(17.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                for (label, cmd, w, tip) in [
                    (
                        "Open repository",
                        Cmd::Open,
                        154.,
                        "Open a local Git checkout  ·  Ctrl+O",
                    ),
                    (
                        "Clone…",
                        Cmd::Action(Action::Clone, "".into()),
                        111.,
                        "Clone a URL into a new folder",
                    ),
                    (
                        "Initialize…",
                        Cmd::Action(Action::Init, "".into()),
                        119.,
                        "Start a Git repository in a folder",
                    ),
                    (
                        "Import from Fork",
                        Cmd::ImportFork,
                        151.,
                        "Add local repositories to Recent",
                    ),
                ] {
                    let primary = matches!(cmd, Cmd::Open);
                    let (bg, ink, border) = if primary {
                        let accent = rgb(0x1565be);
                        (accent, Color32::WHITE, accent)
                    } else {
                        (p.soft, p.text, p.line)
                    };
                    let btn = Button::new(RichText::new(label).font(bold(13.)).color(ink))
                        .min_size(vec2(w, 35.))
                        .corner_radius(6)
                        .stroke(Stroke::new(1_f32, border))
                        .fill(bg);
                    let response = ui.add(btn).on_hover_text(tip);
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_stroke(
                            response.rect.expand(2.),
                            8,
                            (1.5, p.blue.gamma_multiply(0.65)),
                            StrokeKind::Outside,
                        );
                    }
                    if response.clicked() {
                        if matches!(cmd, Cmd::Action(..)) {
                            self.dialog_anchor = response.rect;
                        }
                        self.cmds.push(cmd)
                    }
                }
            });
            ui.add_space(22.);
            if !self.cfg.recent.is_empty() {
                ui.label(RichText::new("Recent repositories").size(15.).strong());
                ui.separator();
                ScrollArea::vertical().show(ui, |ui| {
                    for path in &self.cfg.recent {
                        let (row, res) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                        if res.hovered() {
                            ui.painter().rect_filled(row, 4, p.hover);
                        }
                        icon(
                            ui,
                            row.left_center() + vec2(15., 0.),
                            "\u{e8b7}",
                            14.,
                            p.muted,
                        );
                        clipped(
                            ui,
                            box_at(row.left() + 32., row.top(), 176., 32.),
                            &repo_name(path),
                            p.text,
                            true,
                        );
                        clipped(
                            ui,
                            box_at(row.left() + 210., row.top(), row.width() - 218., 32.),
                            &path.to_string_lossy(),
                            p.muted,
                            false,
                        );
                        if res.clicked() {
                            self.cmds.push(Cmd::Path(path.clone()))
                        }
                    }
                });
            }
        });
    }
}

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
            text(
                ui,
                a.left_center() + vec2(36., 0.),
                Align2::LEFT_CENTER,
                label,
                13.,
                p.text,
            );
            let count = match page {
                Page::Local => self.changes.len().saturating_sub(self.hidden_count),
                Page::History => self.commit_count,
            };
            if count > 0 {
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
        let entry = box_at(left + 4., top + 95., w - 8., 25.);
        ui.put(
            entry,
            TextEdit::singleline(&mut self.sidebar_filter)
                .hint_text("Filter…")
                .desired_width(entry.width())
                .margin(Margin::symmetric(7, 4)),
        );
        let list = box_at(left, top + 128., w, r.height() - 132.);
        let filter = self.sidebar_filter.to_lowercase();
        let mut branch = None;
        let mut stash = None;
        surface(ui, list, p.soft, "refs", |ui| {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (i, (title, glyph, items)) in [
                        ("Branches", "\u{e8ad}", &self.refs.branches),
                        ("Remotes", "\u{e753}", &self.refs.remote_branches),
                        ("Tags", "\u{e8ec}", &self.refs.tags),
                        ("Submodules", "\u{e74c}", &self.refs.submodules),
                        ("Worktrees", "\u{e8b7}", &self.refs.worktrees),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if i == 3 {
                            stash = super::stashes::sidebar(
                                ui,
                                &self.refs.stashes,
                                &mut self.stashes_closed,
                                &mut self.reveal_stash,
                                if self.page == Page::History {
                                    &self.sha
                                } else {
                                    ""
                                },
                                &filter,
                                cfg.compact,
                                p,
                                cmds,
                            );
                        }
                        let (a, _) = ui.allocate_exact_size(
                            vec2(ui.available_width(), if cfg.compact { 25. } else { 31. }),
                            Sense::hover(),
                        );
                        let opened = self.expanded[i] || !filter.is_empty();
                        let response = hit(
                            ui,
                            box_at(a.left(), a.top(), a.width() - 26., a.height()),
                            title,
                            p,
                            false,
                        );
                        if response.clicked() {
                            self.expanded[i] = !self.expanded[i]
                        }
                        icon(
                            ui,
                            a.left_center() + vec2(10., 0.),
                            if opened { "\u{e70d}" } else { "\u{e76c}" },
                            10.,
                            p.muted,
                        );
                        icon(ui, a.left_center() + vec2(30., 0.), glyph, 13., p.muted);
                        let count = if i == 1 {
                            self.refs.remotes.len()
                        } else {
                            items.len()
                        };
                        let label = if cfg.compact {
                            title.into()
                        } else {
                            format!("{title} ({count})")
                        };
                        text(
                            ui,
                            a.left_center() + vec2(46., 0.),
                            Align2::LEFT_CENTER,
                            &label,
                            13.,
                            p.text,
                        );
                        let action = [
                            Action::Branch,
                            Action::AddRemote,
                            Action::Tag,
                            Action::AddSubmodule,
                            Action::AddWorktree,
                        ][i];
                        if (!cfg.compact || ui.rect_contains_pointer(a))
                            && glyph_button(
                                ui,
                                box_at(a.right() - 25., a.center().y - 11., 23., 22.),
                                &format!("plus{i}"),
                                "\u{e710}",
                                action.label(),
                                p,
                            )
                        {
                            cmds.push(Cmd::Action(action, "".into()))
                        }
                        if !opened {
                            continue;
                        }
                        if i == 1 {
                            for remote in &self.refs.remotes {
                                let resp = ui.add_sized(
                                    [a.width(), 24.],
                                    Button::new(format!("    {remote}")).frame(false),
                                );
                                resp.context_menu(|ui| {
                                    action_menu(
                                        ui,
                                        cmds,
                                        &[Action::EditRemote, Action::RemoveRemote],
                                        remote,
                                    )
                                });
                            }
                        }
                        for name in items {
                            if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                                continue;
                            }
                            let (row, _) = ui.allocate_exact_size(
                                vec2(a.width(), if cfg.compact { 22. } else { 25. }),
                                Sense::hover(),
                            );
                            if !ui.is_rect_visible(row) {
                                continue;
                            }
                            let current = i == 0 && *name == self.refs.branch;
                            let full = match i {
                                0 => format!("refs/heads/{name}"),
                                1 => format!("refs/remotes/{name}"),
                                2 => format!("refs/tags/{name}"),
                                _ => name.clone(),
                            };
                            let resp = hit(ui, row, (i, name), p, full == self.branch_filter)
                                .on_hover_text(name);
                            icon(
                                ui,
                                row.left_center() + vec2(23., 0.),
                                if current { "\u{e73e}" } else { glyph },
                                12.,
                                if current { p.green } else { p.muted },
                            );
                            let label = if i == 4 {
                                repo_name(Path::new(name))
                            } else {
                                name.clone()
                            };
                            clipped(
                                ui,
                                box_at(
                                    row.left() + 37.,
                                    row.top(),
                                    row.width() - 40.,
                                    row.height(),
                                ),
                                &label,
                                p.text,
                                current,
                            );
                            if double_click(&resp, name) && i <= 2 {
                                cmds.push(Cmd::Action(Action::Checkout, name.clone()))
                            } else if resp.clicked() {
                                if i <= 2 {
                                    branch = Some(if full == self.branch_filter {
                                        String::new()
                                    } else {
                                        full
                                    })
                                } else {
                                    cmds.push(Cmd::Path(self.root.join(name)))
                                }
                            }
                            resp.context_menu(|ui| {
                                ui.spacing_mut().item_spacing = vec2(4., 3.);
                                if ui.button("Copy name").clicked() {
                                    ui.ctx().copy_text(name.clone());
                                    ui.close()
                                }
                                let items: &[Action] = match i {
                                    0 => &[
                                        Action::Checkout,
                                        Action::Branch,
                                        Action::Merge,
                                        Action::Rebase,
                                        Action::RenameBranch,
                                        Action::DeleteBranch,
                                        Action::AddWorktree,
                                    ],
                                    1 => &[
                                        Action::Checkout,
                                        Action::Branch,
                                        Action::Merge,
                                        Action::Rebase,
                                    ],
                                    2 => &[Action::Checkout, Action::Branch, Action::DeleteTag],
                                    3 => &[Action::UpdateSubmodules],
                                    _ => &[Action::RemoveWorktree],
                                };
                                action_menu(ui, cmds, items, name);
                            });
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
}

#[cfg(test)]
mod toolbar_badge_tests {
    use super::*;

    #[test]
    fn toolbar_badges_reflect_git_state() {
        assert_eq!(format_badge(1), "1");
        assert_eq!(format_badge(99), "99");
        assert_eq!(format_badge(120), "99+");

        let mut refs = Refs {
            branch: "feature/badges".into(),
            remotes: vec!["origin".into()],
            ..Default::default()
        };
        assert_eq!(toolbar_badge(1, &refs), None);
        assert_eq!(toolbar_badge(2, &refs), None);
        assert_eq!(
            toolbar_badge(3, &refs).map(|(b, _)| b),
            Some(ToolbarBadge::Dot)
        );
        assert_eq!(toolbar_badge(4, &refs), None);

        refs.remote_branches.push("origin/main".into());
        refs.upstream = "origin/feature/badges".into();
        refs.behind = 3;
        refs.ahead = 2;
        refs.stashes.push(Commit::default());
        assert_eq!(toolbar_badge(1, &refs), None);
        assert_eq!(
            toolbar_badge(2, &refs).map(|(b, _)| b),
            Some(ToolbarBadge::Count(3))
        );
        assert_eq!(
            toolbar_badge(3, &refs).map(|(b, _)| b),
            Some(ToolbarBadge::Count(2))
        );
        assert_eq!(
            toolbar_badge(4, &refs).map(|(b, _)| b),
            Some(ToolbarBadge::Count(1))
        );
    }
}
