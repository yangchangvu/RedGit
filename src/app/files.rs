//! Changes and File Tree share one visible-row index. A row holds the file
//! index and, for a folder, its byte prefix. Paths stay owned by the snapshot.
use super::*;

/// Use one icon column and retain space for long asset names on narrow panes.
pub(super) fn tree_origin(row: Rect, depth: usize) -> f32 {
    let step = ((row.width() - 125.) / 11.).clamp(7., 14.).floor();
    let indent = (step * depth as f32).min((row.width() - 155.).max(0.));
    row.left() + 11. + indent
}

pub(super) fn tree_name(ui: &Ui, row: Rect, origin: f32, label: &str, fg: Color32) -> bool {
    let start = origin + 30.;
    let width = (row.right() - start - 7.).max(1.);
    let layout = |value: &str, space: f32| {
        let mut job =
            egui::text::LayoutJob::simple_singleline(value.into(), FontId::proportional(13.), fg);
        job.wrap.max_width = space;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        ui.painter().layout_job(job)
    };
    let mut title = layout(label, width);
    let truncated = title.elided;
    // Preserve distinguishing suffixes and file extensions, e.g. sprite_00026.png.
    if truncated && width >= 85. {
        let suffix_start = label
            .char_indices()
            .rev()
            .nth((width / 16.).clamp(4., 14.) as usize - 1)
            .map(|(i, _)| i);
        if let Some(i) = suffix_start
            && i > 0
        {
            let suffix = layout(&label[i..], width);
            let room = width - suffix.size().x;
            if room >= 36. && !suffix.elided {
                title = layout(&label[..i], room);
                let x = start + title.size().x;
                ui.painter()
                    .galley(pos2(x, row.center().y - suffix.size().y / 2.), suffix, fg);
            }
        }
    }
    ui.painter()
        .galley(pos2(start, row.center().y - title.size().y / 2.), title, fg);
    truncated
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum FolderClick {
    None,
    Select,
    Toggle,
}
pub(super) fn folder_click(r: &Response, chevron: f32, dir: &str, mods: Modifiers) -> FolderClick {
    if !r.clicked() {
        return FolderClick::None;
    }
    let on_arrow = r
        .interact_pointer_pos()
        .is_some_and(|pos| (pos.x - chevron).abs() <= 9.);
    let twice = double_click(r, ("dir", dir, on_arrow, mods.is_none()));
    if on_arrow || (twice && mods.is_none()) {
        FolderClick::Toggle
    } else {
        FolderClick::Select
    }
}

#[derive(Default)]
pub(super) struct List {
    key: Option<(u64, u64, bool, usize)>,
    query: String,
    flat: bool,
    rows: Vec<Row>,
    closed: BTreeSet<String>,
    filtered_closed: BTreeSet<String>,
    selected_dir: Option<String>,
    count: usize,
    text_find: String,
    hit: usize,
    hits: Vec<usize>,
    text_seq: u64,
}

struct Row {
    index: usize,
    depth: usize,
    prefix: usize,
}

impl List {
    fn rebuild<'a>(
        &mut self,
        key: (u64, u64, bool, usize),
        query: &str,
        path: impl Fn(usize) -> &'a str,
    ) {
        if self.key == Some(key) && self.query == query {
            return;
        }
        if self.key.is_some_and(|last| last != key) || self.query != query || self.flat {
            self.selected_dir = None;
            self.filtered_closed.clear();
        }
        self.key = Some(key);
        query.clone_into(&mut self.query);
        let filter = query.to_lowercase();
        self.rows.clear();
        self.count = 0;
        let mut previous = "";
        let mut hidden = "";
        // ls-tree and name-status both list a directory's children together.
        // During a search, unfold matching folders without changing saved state.
        for index in 0..key.3 {
            let name = path(index);
            if !filter.is_empty() && !name.to_lowercase().contains(&filter) {
                continue;
            }
            self.count += 1;
            let mut depth = 0;
            if !self.flat {
                if !hidden.is_empty() && name.starts_with(hidden) {
                    continue;
                }
                hidden = "";
                for (end, _) in name.match_indices('/') {
                    let dir = &name[..=end];
                    if !previous.starts_with(dir) {
                        self.rows.push(Row {
                            index,
                            depth,
                            prefix: end,
                        });
                    }
                    if self.folded(dir) {
                        hidden = dir;
                        break;
                    }
                    depth += 1;
                }
                previous = name;
                if !hidden.is_empty() {
                    continue;
                }
            }
            self.rows.push(Row {
                index,
                depth,
                prefix: 0,
            });
        }
    }

    fn folded(&self, dir: &str) -> bool {
        if self.query.is_empty() {
            self.closed.contains(dir)
        } else {
            self.filtered_closed.contains(dir)
        }
    }
    fn toggle(&mut self, dir: &str) {
        let closed = if self.query.is_empty() {
            &mut self.closed
        } else {
            &mut self.filtered_closed
        };
        if !closed.remove(dir) {
            closed.insert(dir.to_owned());
        }
        self.key = None;
    }
}

impl Tab {
    pub(super) fn detail_files(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        p: Palette,
        pool: &Pool,
        cfg: &mut Config,
        cmds: &mut Vec<Cmd>,
    ) {
        if area.height() < 30. || area.width() < 50. {
            return;
        }
        let is_tree = self.panel == Panel::Tree;
        let min = 145_f32.min(area.width() * 0.4);
        let max = (area.width() - 205.).max(min);
        let width = cfg.detail_width.clamp(min, max);
        let left = box_at(area.left(), area.top(), width, area.height());
        let right = box_at(
            left.right() + 1.,
            area.top(),
            area.width() - width - 1.,
            area.height(),
        );
        let head = box_at(left.left(), left.top(), width, 31.);
        let body = box_at(left.left(), head.bottom() + 1., width, left.height() - 57.);
        let foot = box_at(left.left(), body.bottom() + 1., width, 24.);
        let ready = if is_tree {
            !self.pending[5]
        } else {
            self.detail.is_some()
        };
        let revision = self.revision().to_owned();
        let changes = self
            .detail
            .as_ref()
            .map(|d| d.changes.as_slice())
            .unwrap_or_default();
        let count = if is_tree {
            self.tree.len()
        } else {
            changes.len()
        };
        let path = |i: usize| {
            if is_tree {
                self.tree[i].as_str()
            } else {
                changes[i].path.as_str()
            }
        };
        let list = &mut self.detail_list;
        let mut next = None;
        let mut fold = None;
        let mut select_dir = None;
        ui.painter().rect_filled(left, 0, p.soft);
        ui.painter()
            .hline(left.x_range(), head.bottom(), (1., p.line));
        ui.painter().hline(left.x_range(), foot.top(), (1., p.line));
        icon(
            ui,
            pos2(head.left() + 13., head.center().y),
            "\u{e721}",
            13.,
            p.muted,
        );
        let has_filter = !self.detail_filter.is_empty();
        let field = box_at(
            head.left() + 23.,
            head.top() + 4.,
            head.width() - if has_filter { 79. } else { 55. },
            23.,
        );
        let r = ui.put(
            field,
            TextEdit::singleline(&mut self.detail_filter)
                .id_salt("filter_files")
                .frame(false)
                .desired_width(field.width())
                .hint_text(if is_tree {
                    "Find a file"
                } else {
                    "Search Changes"
                }),
        );
        if (has_filter
            && glyph_button(
                ui,
                box_at(head.right() - 53., head.top() + 4., 22., 23.),
                "clear_find",
                "\u{e711}",
                "Clear filter",
                p,
            ))
            || (r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)))
        {
            self.detail_filter.clear();
        }
        if glyph_button(
            ui,
            box_at(head.right() - 28., head.top() + 3., 24., 25.),
            "detail_tree",
            if list.flat { "\u{e8fd}" } else { "\u{e8a9}" },
            if list.flat {
                "Tree view"
            } else {
                "Show full paths"
            },
            p,
        ) {
            list.flat = !list.flat;
            list.key = None;
        }
        let key = (self.seq[4], self.seq[5], is_tree, count);
        let reset =
            list.key.is_some_and(|previous| previous != key) || list.query != self.detail_filter;
        list.rebuild(key, &self.detail_filter, path);
        let active = self.file.as_ref().map(|f| f.path.as_str());
        let mut request = None;
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            request = list.rows.iter().find(|r| r.prefix == 0).map(|r| r.index);
        }
        let mut offset = None;
        if reset && let Some(name) = active {
            offset = list
                .rows
                .iter()
                .position(|r| r.prefix == 0 && path(r.index) == name)
                .map(|row| (row as f32 * 24. - body.height() / 2.).max(0.));
        }
        surface(ui, body, p.bg, "change_list", |ui| {
            if list.rows.is_empty() {
                let label = if !ready {
                    "Loading files…"
                } else if count > 0 {
                    "No matches"
                } else {
                    "No files"
                };
                text(
                    ui,
                    body.center(),
                    Align2::CENTER_CENTER,
                    label,
                    12.,
                    p.muted,
                );
                return;
            }
            let mut scroll = ScrollArea::vertical()
                .auto_shrink([false, false])
                .id_salt("files");
            if reset {
                scroll = scroll.vertical_scroll_offset(offset.unwrap_or(0.));
            }
            ui.spacing_mut().item_spacing.y = 0.;
            scroll.show_rows(ui, 24., list.rows.len(), |ui, visible| {
                for row in visible {
                    let item = &list.rows[row];
                    let full = path(item.index);
                    let folder = item.prefix > 0;
                    let name = if folder { &full[..item.prefix] } else { full };
                    let label = if list.flat {
                        full
                    } else {
                        name.rsplit('/').next().unwrap_or(name)
                    };
                    let (rect, _) = ui.allocate_exact_size(vec2(body.width(), 24.), Sense::hover());
                    let selected = if folder {
                        active.is_none() && list.selected_dir.as_deref() == Some(name)
                    } else {
                        active == Some(full)
                    };
                    let resp = hit(ui, rect, ("file_row", name, folder), p, selected);
                    let origin = tree_origin(rect, item.depth);
                    let y = rect.center().y;
                    if folder {
                        let dir = &full[..=item.prefix];
                        let closed = list.folded(dir);
                        icon(
                            ui,
                            pos2(origin, y),
                            if closed { "\u{e76c}" } else { "\u{e70d}" },
                            10.,
                            p.muted,
                        );
                        icon(
                            ui,
                            pos2(origin + 17., y),
                            if closed { "\u{e8b7}" } else { "\u{e838}" },
                            14.,
                            p.gold,
                        );
                        match folder_click(&resp, origin, dir, ui.input(|i| i.modifiers)) {
                            FolderClick::Select => select_dir = Some(name.to_owned()),
                            FolderClick::Toggle => fold = Some(dir.to_owned()),
                            FolderClick::None if resp.secondary_clicked() => {
                                select_dir = Some(name.to_owned())
                            }
                            _ => {}
                        }
                    } else {
                        let center = pos2(origin + 17., y);
                        if is_tree {
                            icon(ui, center, "\u{e8a5}", 13., p.muted);
                        } else {
                            let status = changes[item.index].index;
                            let color = match status {
                                'M' => p.gold,
                                'A' => p.green,
                                'D' => p.red,
                                _ => p.blue,
                            };
                            ui.painter().rect_filled(
                                Rect::from_center_size(center, vec2(16., 16.)),
                                3,
                                color.gamma_multiply(0.17),
                            );
                            initial(ui, center, &status.to_string(), 11., color);
                        }
                        if resp.clicked() {
                            request = Some(item.index);
                        }
                    }
                    let truncated = tree_name(ui, rect, origin, label, p.text);
                    resp.context_menu(|ui| {
                        if !folder {
                            if ui.button("File history").clicked() {
                                cmds.push(Cmd::FileHistory(full.to_owned()));
                                ui.close();
                            }
                            if ui.button("Blame").clicked() {
                                let sha = if !is_tree && changes[item.index].index == 'D' {
                                    format!("{revision}^1")
                                } else {
                                    revision.clone()
                                };
                                cmds.push(Cmd::Blame(sha, full.to_owned()));
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui.button("Copy relative path").clicked() {
                            ui.ctx().copy_text(name.into());
                            ui.close();
                        }
                        if ui.button("Copy full path").clicked() {
                            ui.ctx()
                                .copy_text(self.root.join(name).to_string_lossy().into_owned());
                            ui.close();
                        }
                    });
                    if !folder && !is_tree && !changes[item.index].old.is_empty() {
                        resp.on_hover_text(format!("{} → {full}", changes[item.index].old));
                    } else if truncated || !list.flat && !folder {
                        resp.on_hover_text(name);
                    }
                }
            });
        });
        if let Some(dir) = fold {
            list.toggle(&dir);
        }
        let unit = if is_tree { "files" } else { "changed file(s)" };
        let summary = if list.count == count {
            format!("{count} {unit}")
        } else {
            format!("{} of {count} {unit}", list.count)
        };
        text(
            ui,
            foot.left_center() + vec2(9., 0.),
            Align2::LEFT_CENTER,
            &summary,
            12.,
            p.muted,
        );
        if let Some(i) = request {
            list.selected_dir = None;
            next = Some(if is_tree {
                File {
                    mode: "tree".into(),
                    sha: revision.clone(),
                    path: path(i).to_owned(),
                    old: String::new(),
                }
            } else {
                File::new(
                    if self.page == Page::Stash {
                        "stash"
                    } else {
                        "history"
                    },
                    &revision,
                    &changes[i],
                )
            });
        }
        if let Some(dir) = select_dir {
            list.selected_dir = Some(dir);
            self.clear_file();
        }
        if let Some(file) = next {
            self.show_file(pool, file);
        }
        self.preview_ui(ui, right, p, cfg, cmds);
        ui.painter()
            .vline(left.right(), left.y_range(), (1., p.line));
        let gutter = box_at(left.right() - 2., area.top(), 5., area.height());
        split(
            ui,
            gutter,
            "detail_width",
            true,
            &mut cfg.detail_width,
            min,
            max,
            1.,
            p,
        );
    }

    pub(super) fn preview_ui(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        p: Palette,
        cfg: &mut Config,
        cmds: &mut Vec<Cmd>,
    ) {
        if !area.is_positive() {
            return;
        }
        let mode = self.file.as_ref().map(|f| f.mode.as_str()).unwrap_or("");
        let path = self.file.as_ref().map(|f| f.path.as_str()).unwrap_or("");
        let busy = self.busy();
        surface(ui, area, p.bg, "file_preview", |ui| match &mut self.view {
            Some(Preview::Diff(view, _)) => {
                if let Some((patch, operation)) = view.show(ui, &mut cfg.split) {
                    if self.pending[6] {
                        self.errors = "Refreshing this diff. Try again after it updates.".into();
                    } else if busy {
                        self.errors = "Wait for the current Git operation to finish.".to_owned();
                    } else {
                        let job = Job::patch(patch, &operation);
                        if operation == "discard" {
                            cmds.push(Cmd::Confirm(
                                format!(
                                    "Discard the selected hunk in {path}? This cannot be undone."
                                ),
                                job,
                            ));
                        } else {
                            cmds.push(Cmd::Run(job));
                        }
                    }
                }
            }
            Some(Preview::Image(image)) => image.show(ui),
            Some(Preview::Text(lines)) => {
                self.detail_list
                    .text_preview(ui, area, p, lines, path, mode, self.seq[6])
            }
            None if !self.failed_diff.is_empty() => {
                ui.centered_and_justified(|ui| {
                    ui.add(
                        Label::new(RichText::new(&self.failed_diff).color(p.red))
                            .wrap()
                            .selectable(true),
                    )
                });
            }
            None if self.pending[6] => {
                if self
                    .preview_started
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(160))
                {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                    return;
                }
                ui.put(
                    Rect::from_center_size(area.center(), vec2(20., 20.)),
                    Spinner::new().color(p.muted),
                );
            }
            None => {
                let center = area.center();
                if area.height() > 80. {
                    icon(ui, center - vec2(0., 11.), "\u{e8a5}", 32., p.muted);
                }
                let selection;
                let label = if self.page == Page::Local && !self.selected.is_empty() {
                    let count = self.selected.len();
                    selection = format!(
                        "{} {} selected",
                        count,
                        if count == 1 { "file" } else { "files" }
                    );
                    selection.as_str()
                } else if self.panel == Panel::Tree && self.page != Page::Local {
                    "Select a file to view its contents"
                } else {
                    "Select a file to view changes"
                };
                text(
                    ui,
                    center + vec2(0., if area.height() > 80. { 26. } else { 0. }),
                    Align2::CENTER_CENTER,
                    label,
                    13.,
                    p.blue,
                );
            }
        });
    }
}

impl List {
    #[allow(clippy::too_many_arguments)]
    fn text_preview(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        p: Palette,
        lines: &[String],
        path: &str,
        mode: &str,
        seq: u64,
    ) {
        let head = box_at(area.left(), area.top(), area.width(), 31.);
        ui.painter().rect_filled(head, 0, p.soft);
        ui.painter()
            .hline(head.x_range(), head.bottom(), (1., p.line));
        let new_file = self.text_seq != seq;
        let mut jump = None;
        let mut search_changed = false;
        let mut advance = false;
        let mut reverse = false;
        let mut start = head.right() - 30.;
        if glyph_button(
            ui,
            box_at(start, head.top() + 3., 25., 25.),
            "copy_text",
            "\u{e8c8}",
            "Copy contents",
            p,
        ) {
            ui.ctx().copy_text(lines.join("\n"));
        }
        if head.width() > 200. {
            if !self.text_find.is_empty() && head.width() > 280. {
                start -= 24.;
                if glyph_button(
                    ui,
                    box_at(start, head.top() + 3., 24., 25.),
                    "next_text",
                    "\u{e70d}",
                    "Next match",
                    p,
                ) {
                    advance = true;
                }
                start -= 24.;
                if glyph_button(
                    ui,
                    box_at(start, head.top() + 3., 24., 25.),
                    "prev_text",
                    "\u{e70e}",
                    "Previous match",
                    p,
                ) {
                    advance = true;
                    reverse = true;
                }
                start -= 54.;
                let count = self.hits.len();
                let tooltip = format!("{}/{}", if count > 0 { self.hit + 1 } else { 0 }, count);
                text(
                    ui,
                    pos2(start + 27., head.center().y),
                    Align2::CENTER_CENTER,
                    &tooltip,
                    11.,
                    p.muted,
                );
            }
            let width = (head.width() * 0.3).min(185.);
            start -= width + 4.;
            let search = ui.put(
                box_at(start, head.top() + 4., width, 23.),
                TextEdit::singleline(&mut self.text_find)
                    .id_salt("find_snapshot")
                    .hint_text("Find in file"),
            );
            if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
                search.request_focus();
            }
            search_changed = search.changed();
            if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                advance = true;
                reverse = ui.input(|i| i.modifiers.shift);
                search.request_focus();
            }
            if search.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                self.text_find.clear();
                search_changed = true;
            }
        }
        let title = if mode == "blame" {
            format!("Blame  ·  {path}")
        } else {
            path.to_owned()
        };
        let bounds = box_at(head.left() + 9., head.top(), start - head.left() - 16., 31.);
        clipped(ui, bounds, &title, p.text, false);
        if new_file || search_changed {
            self.text_seq = seq;
            self.hit = 0;
            self.hits.clear();
            if !self.text_find.is_empty() {
                let query = self.text_find.to_lowercase();
                self.hits.extend(
                    lines
                        .iter()
                        .enumerate()
                        .filter(|(_, value)| value.to_lowercase().contains(&query))
                        .map(|(i, _)| i),
                );
            }
            jump = Some(self.hits.first().copied().unwrap_or(0));
        }
        if advance && !self.hits.is_empty() {
            let total = self.hits.len();
            self.hit = if reverse {
                (self.hit + total - 1) % total
            } else {
                (self.hit + 1) % total
            };
            jump = Some(self.hits[self.hit]);
        }
        let body = box_at(
            area.left(),
            head.bottom() + 1.,
            area.width(),
            area.height() - 32.,
        );
        if !body.is_positive() {
            return;
        }
        surface(ui, body, p.bg, "snapshot_text", |ui| {
            if lines.is_empty() {
                text(
                    ui,
                    body.center(),
                    Align2::CENTER_CENTER,
                    "Empty file",
                    13.,
                    p.muted,
                );
                return;
            }
            let mut scroll = ScrollArea::both()
                .auto_shrink([false, false])
                .id_salt("text_preview");
            if let Some(row) = jump {
                scroll =
                    scroll.vertical_scroll_offset((row as f32 * 18. - body.height() / 2.).max(0.));
            }
            if new_file {
                scroll = scroll.horizontal_scroll_offset(0.);
            }
            ui.spacing_mut().item_spacing.y = 0.;
            let col = lines.len().to_string().len() as f32 * 8. + 18.;
            scroll.show_rows(ui, 18., lines.len(), |ui, visible| {
                for i in visible {
                    let text = &lines[i];
                    let code = if text.len() > 16384 {
                        format!("{} …", &text[..text.floor_char_boundary(16384)])
                    } else {
                        text.replace('\t', "    ")
                    };
                    let (rect, _) = ui.allocate_exact_size(
                        vec2((col + 12. + code.len() as f32 * 8.).max(body.width()), 18.),
                        Sense::hover(),
                    );
                    if self.hits.binary_search(&i).is_ok() {
                        ui.painter().rect_filled(
                            rect,
                            0,
                            if self.hits.get(self.hit) == Some(&i) {
                                p.select
                            } else {
                                p.soft
                            },
                        );
                    }
                    let x = rect.left() + col;
                    ui.painter().vline(x, rect.y_range(), (1., p.line));
                    ui.painter().text(
                        pos2(x - 6., rect.center().y),
                        Align2::RIGHT_CENTER,
                        (i + 1).to_string(),
                        FontId::monospace(12.),
                        p.muted,
                    );
                    let label = box_at(x + 6., rect.top(), rect.width() - col - 6., 18.);
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(label)
                            .id_salt(("source_line", i))
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    child
                        .add(
                            Label::new(RichText::new(code).monospace())
                                .extend()
                                .selectable(true),
                        )
                        .context_menu(|ui| {
                            if ui.button("Copy line").clicked() {
                                ui.ctx().copy_text(lines[i].clone());
                                ui.close();
                            }
                        });
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_and_snapshot_folders_select_without_expanding() {
        for panel in [Panel::Changes, Panel::Tree] {
            let ctx = Context::default();
            crate::style::fonts(&ctx);
            let pool = Pool::new(ctx.clone());
            let mut cfg = Config {
                detail_width: 156.,
                ..Default::default()
            };
            let path = "assets/Game_08_HeyMonster_Audio_UI/ui_2d/effects_vfx/common/yanhuo_00026/yanhuo_00026.png";
            let mut tab = Tab {
                panel,
                sha: "test".into(),
                tree: vec![path.into()],
                detail: Some(Arc::new(Detail {
                    changes: vec![Change {
                        path: path.into(),
                        index: 'D',
                        ..Default::default()
                    }],
                    ..Default::default()
                })),
                ..Default::default()
            };
            let mut frame = |tab: &mut Tab, events: Vec<Event>| {
                let screen = box_at(0., 0., 440., 300.);
                let mut cmds = Vec::new();
                let _ = ctx.run(
                    RawInput {
                        events,
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                            tab.detail_files(
                                ui,
                                screen,
                                Palette::new(false),
                                &pool,
                                &mut cfg,
                                &mut cmds,
                            );
                        });
                    },
                );
                assert!(cmds.is_empty());
            };
            frame(&mut tab, vec![]);
            let mut click = |tab: &mut Tab, x: f32| {
                let pos = pos2(x, 44.);
                frame(tab, vec![Event::PointerMoved(pos)]);
                for pressed in [true, false] {
                    frame(
                        tab,
                        vec![Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                }
                frame(tab, vec![]);
            };
            click(&mut tab, 70.);
            assert_eq!(tab.detail_list.selected_dir.as_deref(), Some("assets"));
            assert_eq!(tab.detail_list.rows.len(), 7);
            click(&mut tab, 70.);
            assert_eq!(tab.detail_list.rows.len(), 1);
            click(&mut tab, 11.);
            assert_eq!(tab.detail_list.rows.len(), 7);
            assert_eq!(tab.detail_list.selected_dir.as_deref(), Some("assets"));
            assert!(tab.file.is_none());
        }
    }
    #[test]
    fn tree_folding_and_incremental_filter() {
        let files = [
            "a/file.rs",
            "a/tests/b.txt",
            "a/tests/c.txt",
            "a2/file.rs",
            "β/z.md",
        ];
        let path = |i: usize| files[i];
        let mut l = List::default();
        let key = (0, 1, true, files.len());
        l.rebuild(key, "", path);
        assert_eq!(l.rows.len(), 9);
        l.toggle("a/");
        l.rebuild(key, "", path);
        assert_eq!(l.rows.len(), 5);
        l.rebuild(key, "TXT", path);
        assert_eq!(l.rows.len(), 4);
        assert_eq!(l.count, 2);
        l.rebuild(key, "", path);
        assert_eq!(l.rows.len(), 5);
        assert_eq!(l.rows.last().unwrap().index, 4);
    }
}
