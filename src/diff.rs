//! Shared read-only and working-copy diff viewer. A single scroll surface
//! keeps both sides in lockstep. Only rows inside the viewport produce text.
mod model;
mod paint;

use eframe::egui::{
    self, Align, Align2, FontId, Key, Layout, Rect, RichText, Sense, Ui, pos2, vec2,
};
use model::{Document, GAP};
use paint::{CODE, Colors, Metrics, ROW, Renderer, byte_at};
use std::ops::Range;

#[derive(Default, Clone, Copy)]
struct Selection {
    start: (usize, usize),
    end: (usize, usize),
    right: bool,
}

impl Selection {
    fn bytes(&self, row: usize, right: bool, len: usize) -> Range<usize> {
        let (a, b) = (self.start.min(self.end), self.start.max(self.end));
        if self.right != right || row < a.0 || row > b.0 {
            return 0..0;
        }
        let start = if row == a.0 { a.1.min(len) } else { 0 };
        let end = if row == b.0 { b.1.min(len) } else { len };
        start..end
    }
    fn copy(&self, doc: &Document, split: bool) -> String {
        let mut result = String::new();
        let mut first = true;
        let (a, b) = (self.start.min(self.end), self.start.max(self.end));
        for r in a.0..=b.0 {
            let idx = doc.index(r, split, self.right);
            if idx != GAP {
                if !first {
                    result.push('\n');
                }
                first = false;
                let line = doc.text(idx);
                result.push_str(&line[self.bytes(r, self.right, line.len())]);
            }
        }
        result
    }
}

#[derive(Default)]
pub struct DiffView {
    doc: Document,
    path: String,
    mode: String,
    split: bool,
    whitespace: bool,
    plain: bool,
    current: usize,
    jump: Option<usize>,
    reset_x: bool,
    find: bool,
    focus_search: bool,
    query: String,
    lowered: String,
    matches: Vec<usize>,
    hit: usize,
    selection: Selection,
    pending: Option<&'static str>,
}

impl DiffView {
    pub fn same_content(&self, other: &Self) -> bool {
        self.path == other.path
            && self.mode == other.mode
            && self.doc.as_str() == other.doc.as_str()
    }
    pub fn set(&mut self, path: &str, raw: &str, mode: &str) {
        if self.path == path && self.mode == mode && self.doc.as_str() == raw {
            return;
        }
        self.doc = Document::parse(raw);
        path.clone_into(&mut self.path);
        mode.clone_into(&mut self.mode);
        self.current = 0;
        self.jump = Some(0);
        self.reset_x = true;
        self.selection = Selection::default();
        self.pending = None;
        self.update_search();
    }

    /// May also be routed here by a global keyboard shortcut.
    pub fn open_search(&mut self) {
        self.find = true;
        self.focus_search = true;
        self.update_search();
    }

    fn update_search(&mut self) {
        self.lowered = self.query.to_ascii_lowercase();
        self.matches.clear();
        self.hit = 0;
        if !self.find || self.lowered.is_empty() {
            return;
        }
        let mut buf = String::new();
        for i in 0..self.doc.lines.len() {
            buf.clear();
            buf.push_str(self.doc.text(i));
            buf.make_ascii_lowercase();
            if buf.contains(&self.lowered) {
                self.matches.push(i);
            }
        }
        self.goto_hit();
    }

    fn goto_hit(&mut self) {
        if let Some(&idx) = self.matches.get(self.hit) {
            let row = self.doc.row(idx, self.split);
            self.jump = Some(row.saturating_sub(2));
            self.current = self.doc.hunk_at(row, self.split);
            self.reset_x = true;
        }
    }

    fn step_hit(&mut self, backwards: bool) {
        let n = self.matches.len();
        if n > 0 {
            self.hit = if backwards {
                (self.hit + n - 1) % n
            } else {
                (self.hit + 1) % n
            };
            self.goto_hit();
        }
    }
    fn goto_hunk(&mut self, hunk: usize) {
        if hunk < self.doc.hunks.len() {
            self.current = hunk;
            self.jump = Some(self.doc.hunk_row(hunk, self.split));
            self.reset_x = true;
        }
    }
    fn split(&mut self, split: bool) {
        if self.split != split {
            self.split = split;
            self.selection = Selection::default();
            self.goto_hunk(self.current);
        }
    }
    fn action(&self) -> Option<(&'static str, &'static str)> {
        if !self.doc.editable {
            return None;
        }
        match self.mode.as_str() {
            "unstaged" => Some(("Stage hunk", "stage")),
            "staged" => Some(("Unstage hunk", "unstage")),
            _ => None,
        }
    }

    /// A patch request is returned to the owner of the repository tab.
    /// Discard requires confirmation there before passing the patch to Git.
    pub fn show(&mut self, ui: &mut Ui, side_by_side: &mut bool) -> Option<(String, String)> {
        let colors = Colors::new(ui.visuals().dark_mode);
        self.split(*side_by_side);
        let active = ui.rect_contains_pointer(ui.available_rect_before_wrap());

        if active && ui.input(|i| i.key_pressed(Key::F7)) {
            let next = if ui.input(|i| i.modifiers.shift) {
                self.current.saturating_sub(1)
            } else {
                self.current + 1
            };
            self.goto_hunk(next);
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            self.header(ui, &colors);
            if self.find {
                self.search_bar(ui, &colors);
            }
            if ui.available_height() >= 1. && ui.available_width() >= 1. {
                if self.doc.lines.is_empty() {
                    ui.centered_and_justified(|ui| ui.weak("No textual changes"));
                } else {
                    self.body(ui, &colors);
                }
            }
        });
        *side_by_side = self.split;
        self.pending.take().and_then(|mode| {
            self.doc
                .patch(self.current)
                .map(|patch| (patch, mode.to_owned()))
        })
    }

    fn header(&mut self, ui: &mut Ui, c: &Colors) {
        let width = ui.available_width();
        let (area, _) = ui.allocate_exact_size(vec2(width, 31.), Sense::hover());
        ui.painter().rect_filled(area, 0., c.header);
        ui.painter()
            .hline(area.x_range(), area.max.y - 0.5, (1., c.border));
        let clip = ui.clip_rect().intersect(area);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(area.shrink2(vec2(5., 0.)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                ui.set_clip_rect(clip);
                ui.spacing_mut().item_spacing.x = 2.;
                if tool(ui, Icon::Find, "Find in diff (Ctrl+F)", self.find, c) {
                    if self.find {
                        self.find = false;
                    } else {
                        self.open_search();
                    }
                }
                if tool(
                    ui,
                    Icon::Split,
                    if self.split {
                        "Unified diff"
                    } else {
                        "Side-by-side diff"
                    },
                    self.split,
                    c,
                ) {
                    self.split(!self.split);
                }
                if width > 355. {
                    if tool(ui, Icon::Space, "Show whitespace", self.whitespace, c) {
                        self.whitespace = !self.whitespace;
                    }
                    if tool(ui, Icon::Syntax, "Syntax highlighting", !self.plain, c) {
                        self.plain = !self.plain;
                    }
                }
                if width > 485. && tool(ui, Icon::Copy, "Copy patch", false, c) {
                    ui.ctx().copy_text(self.doc.as_str().to_owned());
                }
                let n = self.doc.hunks.len();
                if n > 0 && width > 225. {
                    if width > 465. && tool(ui, Icon::Last, "Last hunk", false, c) {
                        self.goto_hunk(n - 1);
                    }
                    if tool(ui, Icon::Down, "Next hunk (F7)", false, c) {
                        self.goto_hunk((self.current + 1) % n);
                    }
                    ui.label(
                        RichText::new(format!("{}/{n}", self.current + 1))
                            .size(11.)
                            .color(c.faint),
                    );
                    if tool(ui, Icon::Up, "Previous hunk (Shift+F7)", false, c) {
                        self.goto_hunk((self.current + n - 1) % n);
                    }
                    if width > 465. && tool(ui, Icon::First, "First hunk", false, c) {
                        self.goto_hunk(0);
                    }
                }
                if let Some((label, mode)) = self.action()
                    && ui.available_width() > 175.
                {
                    if mode == "stage"
                        && ui.available_width() > 265.
                        && ui
                            .add(egui::Button::new(
                                RichText::new("Discard").size(11.5).color(c.red),
                            ))
                            .on_hover_text("Discard this hunk…")
                            .clicked()
                    {
                        self.pending = Some("discard");
                    }
                    if ui
                        .add(egui::Button::new(
                            RichText::new(label).size(11.5).color(c.accent),
                        ))
                        .clicked()
                    {
                        self.pending = Some(mode);
                    }
                }
                let title = ui.available_rect_before_wrap();
                if title.width() < 8. {
                    return;
                }
                let p = ui.painter().with_clip_rect(title.intersect(clip));
                let center = area.center().y;
                let mut x = title.left() + 3.;
                p.rect_filled(
                    Rect::from_min_size(pos2(x, center - 6.), vec2(9., 12.)),
                    1.,
                    c.faint,
                );
                for dy in [0., 3.] {
                    p.hline(x + 2.0..=x + 7.0, center + dy, (1., c.header));
                }
                x += 15.;
                for (count, sign, color) in [
                    (self.doc.added, "+", c.green),
                    (self.doc.removed, "-", c.red),
                ] {
                    if count > 0 && title.width() > 125. {
                        let label = p.text(
                            pos2(x, center),
                            Align2::LEFT_CENTER,
                            format!("{sign}{count}"),
                            FontId::proportional(11.),
                            color,
                        );
                        x = label.right() + 4.;
                    }
                }
                let available = (title.right() - x - 4.).max(0.);
                let layout = |name: &str| {
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        name.to_owned(),
                        FontId::proportional(12.),
                        c.fg,
                    );
                    job.wrap.max_width = available;
                    job.wrap.max_rows = 1;
                    job.wrap.break_anywhere = true;
                    p.layout_job(job)
                };
                let mut title_text = layout(&self.path);
                if title_text.elided
                    && let Some((_, filename)) = self.path.rsplit_once('/')
                {
                    title_text = layout(filename);
                }
                p.galley(
                    pos2(x, center - title_text.size().y * 0.5),
                    title_text,
                    c.fg,
                );
                ui.interact(title, ui.id().with("file"), Sense::click())
                    .on_hover_text(&self.path)
                    .context_menu(|ui| {
                        if ui.button("Copy path").clicked() {
                            ui.ctx().copy_text(self.path.clone());
                            ui.close();
                        }
                        if ui.button("Copy patch").clicked() {
                            ui.ctx().copy_text(self.doc.as_str().to_owned());
                            ui.close();
                        }
                    });
            },
        );
    }

    fn search_bar(&mut self, ui: &mut Ui, c: &Colors) {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 30.),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                let narrow = ui.available_width() < 270.;
                ui.add_space(6.);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .desired_width(
                            (ui.available_width() - if narrow { 110. } else { 180. })
                                .clamp(40., 300.),
                        )
                        .hint_text("Find in diff"),
                );
                if self.focus_search {
                    edit.request_focus();
                    self.focus_search = false;
                }
                if edit.changed() {
                    self.update_search();
                }
                let n = self.matches.len();
                let counter = if n == 0 {
                    "No matches".into()
                } else {
                    format!("{} / {n}", self.hit + 1)
                };
                if !narrow {
                    ui.label(RichText::new(counter).size(11.).color(c.faint));
                }
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if enter || ui.input(|i| i.key_pressed(Key::F3)) {
                    self.step_hit(ui.input(|i| i.modifiers.shift));
                    edit.request_focus();
                }
                if tool(ui, Icon::Up, "Previous matching line", false, c) {
                    self.step_hit(true);
                }
                if tool(ui, Icon::Down, "Next matching line", false, c) {
                    self.step_hit(false);
                }
                if ui.small_button("×").on_hover_text("Close search").clicked()
                    || ui.input(|i| i.key_pressed(Key::Escape))
                {
                    self.find = false;
                    edit.surrender_focus();
                }
            },
        );
    }

    fn body(&mut self, ui: &mut Ui, c: &Colors) {
        let mut scroll = egui::ScrollArea::both()
            .id_salt("patch")
            .min_scrolled_height(1.)
            .min_scrolled_width(1.)
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: false,
                ..Default::default()
            });
        if let Some(row) = self.jump.take() {
            scroll = scroll.vertical_scroll_offset(row as f32 * ROW);
        }
        if std::mem::take(&mut self.reset_x) {
            scroll = scroll.horizontal_scroll_offset(0.);
        }
        scroll.show_viewport(ui, |ui, vp| {
            let n = self.doc.row_count(self.split);
            let advance = ui
                .fonts_mut(|fonts| fonts.glyph_width(&FontId::monospace(CODE), '0'))
                .max(1.);
            let mut m = Metrics {
                split: self.split,
                advance,
                gutter: (advance * self.doc.numbers as f32 + 10.).ceil(),
                scroll: vp.left(),
                visible: vp.translate(ui.min_rect().min.to_vec2()),
            };
            // Only the document contributes to scroll extent. The viewport is
            // rounded differently at fractional DPI and changes while bars animate.
            let width = m.indent()
                + self.doc.cols as f32 * advance
                + 14.
                + if m.split { vp.width() / 2. } else { 0. };
            let size = vec2(width, n as f32 * ROW);
            ui.set_min_size(size);
            let rect = Rect::from_min_size(ui.min_rect().min, size.max(vp.size()));
            let resp = ui.interact(rect, ui.id().with("diff_text"), Sense::click_and_drag());
            m.visible = vp.translate(rect.min.to_vec2());
            let resp = resp.on_hover_and_drag_cursor(egui::CursorIcon::Text);
            if (resp.clicked() || resp.secondary_clicked() || resp.drag_started() || resp.dragged())
                && let Some(pos) = resp.interact_pointer_pos()
            {
                resp.request_focus();
                let row = (((pos.y - rect.top()) / ROW).floor() as usize).min(n - 1);
                let selecting = resp.dragged() || resp.drag_started();
                let right = if selecting && !resp.drag_started() {
                    self.selection.right
                } else {
                    m.split && pos.x >= m.visible.center().x
                };
                let idx = self.doc.index(row, m.split, right);
                let text = if idx != GAP { self.doc.text(idx) } else { "" };
                let col = byte_at(text, m.column(pos.x, right));
                if !resp.dragged() {
                    self.current = self.doc.hunk_at(row, m.split);
                }
                if resp.double_clicked() {
                    self.selection = Selection {
                        start: (row, 0),
                        end: (row, text.len()),
                        right,
                    };
                } else if resp.drag_started() {
                    let source = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
                    let first = (((source.y - rect.top()) / ROW).floor() as usize).min(n - 1);
                    let idx = self.doc.index(first, m.split, right);
                    let first_col = if idx != GAP {
                        byte_at(self.doc.text(idx), m.column(source.x, right))
                    } else {
                        0
                    };
                    self.selection = Selection {
                        start: (first, first_col),
                        end: (row, col),
                        right,
                    };
                    self.current = self.doc.hunk_at(first, m.split);
                } else if selecting
                    || (resp.clicked()
                        && ui.input(|i| i.modifiers.shift)
                        && self.selection.right == right)
                {
                    self.selection.end = (row, col);
                } else if resp.clicked() {
                    self.selection = Selection {
                        start: (row, col),
                        end: (row, col),
                        right,
                    };
                }
                if selecting && (pos.y < m.visible.top() || pos.y > m.visible.bottom()) {
                    let dy = if pos.y < m.visible.top() { ROW } else { -ROW };
                    ui.scroll_with_delta(vec2(0., dy));
                    ui.ctx().request_repaint();
                }
            }
            if resp.has_focus() {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
                    self.selection.start = (0, 0);
                    self.selection.end = (n - 1, usize::MAX);
                }
                if ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
                    ui.ctx()
                        .copy_text(self.selection.copy(&self.doc, self.split));
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::PageDown)) {
                    ui.scroll_with_delta(vec2(0., -vp.height()));
                }
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::PageUp)) {
                    ui.scroll_with_delta(vec2(0., vp.height()));
                }
            }
            resp.context_menu(|ui| {
                if let Some((label, mode)) = self.action() {
                    if ui.button(label).clicked() {
                        self.pending = Some(mode);
                        ui.close();
                    }
                    if mode == "stage" && ui.button("Discard hunk…").clicked() {
                        self.pending = Some("discard");
                        ui.close();
                    }
                    ui.separator();
                }
                if self.selection.start != self.selection.end
                    && ui.button("Copy selection").clicked()
                {
                    ui.ctx()
                        .copy_text(self.selection.copy(&self.doc, self.split));
                    ui.close();
                }
                if ui.button("Copy patch").clicked() {
                    ui.ctx().copy_text(self.doc.as_str().to_owned());
                    ui.close();
                }
                if ui.button("Find in diff").clicked() {
                    self.open_search();
                    ui.close();
                }
                if ui.button("Copy path").clicked() {
                    ui.ctx().copy_text(self.path.clone());
                    ui.close();
                }
            });
            let p = ui
                .painter()
                .with_clip_rect(m.visible.intersect(ui.clip_rect()));
            let renderer = Renderer {
                doc: &self.doc,
                p: &p,
                colors: c,
                metrics: m,
                whitespace: self.whitespace,
                syntax: !self.plain,
                query: if self.find { &self.lowered } else { "" },
            };
            let start = ((vp.top() / ROW).floor() as usize).min(n);
            let end = ((vp.bottom() / ROW).ceil() as usize).min(n);
            // If the selected hunk has scrolled entirely out of view, the
            // next action should target a visible hunk, never a hidden one.
            if self.doc.hunks.len() > 1 && self.pending.is_none() && !resp.dragged() && start < end
            {
                let first = self.doc.hunk_at(start, m.split);
                let last = self.doc.hunk_at(end - 1, m.split);
                if self.current < first || self.current > last {
                    self.current = first;
                    ui.ctx().request_repaint();
                }
            }
            let hit = if self.find {
                self.matches.get(self.hit).copied()
            } else {
                None
            };
            for row in start..end {
                let y = rect.top() + row as f32 * ROW;
                for right in [false, true] {
                    if right && !m.split {
                        break;
                    }
                    let idx = self.doc.index(row, m.split, right);
                    let len = if idx == GAP {
                        0
                    } else {
                        self.doc.text(idx).len()
                    };
                    renderer.line(
                        idx,
                        y,
                        right,
                        self.selection.bytes(row, right, len),
                        hit == Some(idx),
                    );
                }
            }
            if m.split {
                p.vline(m.visible.center().x, m.visible.y_range(), (2., c.border));
            }
            if self.doc.hunks.len() > 1 {
                let here = self.doc.hunk_row(self.current, m.split);
                let following = if self.current + 1 < self.doc.hunks.len() {
                    self.doc.hunk_row(self.current + 1, m.split)
                } else {
                    n
                };
                p.vline(
                    m.visible.left() + 1.,
                    rect.top() + here as f32 * ROW..=rect.top() + following as f32 * ROW,
                    (2., c.accent),
                );
            }
        });
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Find,
    Split,
    Space,
    Syntax,
    Copy,
    Up,
    Down,
    First,
    Last,
}

fn tool(ui: &mut Ui, icon: Icon, title: &str, selected: bool, c: &Colors) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(23., 23.), Sense::click());
    let p = ui.painter();
    let center = rect.center();
    let color = if selected { c.accent } else { c.faint };
    let amt = ui
        .ctx()
        .animate_bool(resp.id.with("diff-hover"), resp.hovered());
    if selected {
        p.rect_filled(rect, 3., c.accent.gamma_multiply(0.09));
    }
    if amt > 0. {
        p.rect_filled(rect, 3., c.border.gamma_multiply(amt));
    }
    let line = |x: f32, y: f32, x2: f32, y2: f32| {
        p.line_segment([center + vec2(x, y), center + vec2(x2, y2)], (1.5, color));
    };
    let square = |x: f32, y: f32, w: f32, h: f32| {
        p.rect_stroke(
            Rect::from_min_size(center + vec2(x, y), vec2(w, h)),
            1.,
            (1., color),
            egui::StrokeKind::Inside,
        );
    };
    match icon {
        Icon::Find => {
            p.circle_stroke(center + vec2(-1.5, -1.5), 4.5, (1.4, color));
            line(2., 2., 5.5, 5.5);
        }
        Icon::Split => {
            square(-6., -5., 12., 10.);
            line(0., -5., 0., 4.);
        }
        Icon::Copy => {
            square(-2., -3., 8., 9.);
            line(-5., 3., -5., -6.);
            line(-5., -6., 3., -6.);
        }
        Icon::Space | Icon::Syntax => {
            p.text(
                center,
                Align2::CENTER_CENTER,
                if matches!(icon, Icon::Space) {
                    "¶"
                } else {
                    "A"
                },
                FontId::proportional(14.),
                color,
            );
        }
        _ => {
            let d = if matches!(icon, Icon::Up | Icon::First) {
                -1.
            } else {
                1.
            };
            let edge = matches!(icon, Icon::First | Icon::Last);
            let y = if edge { -d } else { 0. };
            line(-5., y - d * 2., 0., y + d * 2.5);
            line(0., y + d * 2.5, 5., y - d * 2.);
            if edge {
                line(-5., d * 5., 5., d * 5.);
            }
        }
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(title)
        .clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = "diff --git a/code b/code\nindex 88...99 100644\n--- a/code\n+++ b/code\n";
    const FIRST: &str = "@@ -1,2 +1,3 @@ fn run()\n fixed\r\n-trước 🧡\r\n+trước 💙\r\n+third\r\n";
    const SECOND: &str =
        "@@ -20 +21 @@\n-old\n\\ No newline at end of file\n+new\n\\ No newline at end of file\n";
    #[test]
    fn hunk_round_trip_and_split_alignment() {
        let text = format!("{HEADER}{FIRST}{SECOND}");
        let d = Document::parse(&text);
        assert_eq!(d.patch(0), Some(format!("{HEADER}{FIRST}")));
        assert_eq!(d.patch(1), Some(format!("{HEADER}{SECOND}")));
        assert!(d.patch(2).is_none());
        assert_eq!(d.hunk_row(1, false), 5);
        assert_eq!(d.hunk_row(1, true), 4);
        assert_eq!(d.hunk_at(4, true), 1);
        assert_eq!(d.hunk_at(4, false), 0);
        assert_eq!(d.removed, 2);
        assert_eq!(d.added, 3);
        assert_eq!(d.pairs[2], [2, 3]);
        assert_eq!(d.pairs[3], [GAP, 4]);
        assert_eq!(d.lines[6].old, 20);
        assert_eq!(d.lines[8].new, 21);
        assert_eq!(&d.text(2)[d.lines[2].emphasis.clone()], "🧡");
        assert_eq!(&d.text(3)[d.lines[3].emphasis.clone()], "💙");
    }
    #[test]
    fn unsafe_or_nonlocal_patch_does_not_enable_hunk_actions() {
        for prefix in [
            "old mode 100644\nnew mode 100755\n",
            "rename from a\nrename to b\n",
            "index aa..bb 160000\n",
        ] {
            assert!(!Document::parse(&format!("{HEADER}{prefix}{FIRST}")).editable);
        }
        let patch = format!("{HEADER}{FIRST}");
        assert!(!Document::parse(&format!("{patch}{patch}")).editable);
        assert!(!Document::parse(&patch.replace("fixed", "\u{FFFD}")).editable);
        assert!(!Document::parse(&format!("{HEADER}Binary files a/a and b/a differ\n")).editable);
        let mut v = DiffView::default();
        v.set("code", &patch, "history");
        assert_eq!(v.action(), None);
        v.set("code", &patch, "staged");
        assert_eq!(v.action(), Some(("Unstage hunk", "unstage")));
    }
    #[test]
    fn side_selection_and_find() {
        let mut view = DiffView::default();
        view.set("code", &format!("{HEADER}{FIRST}{SECOND}"), "unstaged");
        let mut selection = Selection {
            start: (3, 5),
            end: (1, 1),
            right: true,
        };
        assert_eq!(selection.copy(&view.doc, true), "ixed\ntrước 💙\nthird");
        selection.right = false;
        assert_eq!(selection.copy(&view.doc, true), "ixed\ntrước 🧡");
        view.split(true);
        view.query = "NeW".into();
        view.open_search();
        assert_eq!(view.matches, vec![7, 8, 9]); // also matches both "No newline" annotations
        assert_eq!(view.current, 1);
        assert_eq!(byte_at("\t💙r", 5), 5);
    }
    #[test]
    fn diff_scrollbars_settle_at_fractional_scale() {
        for scale in [1., 1.25, 1.5, 1.75] {
            let ctx = egui::Context::default();
            let track = egui::Color32::from_rgb(12, 34, 56);
            ctx.style_mut(|s| {
                s.visuals.extreme_bg_color = track;
                s.spacing.scroll = egui::style::ScrollStyle::solid();
                s.animation_time = 0.175;
            });
            let mut time = 0.;
            let mut v = DiffView::default();
            for (columns, rows, expected) in [
                (200, 60, 2),
                (12, 4, 0),
                (12, 60, 1),
                (200, 4, 1),
                (12, 4, 0),
            ] {
                let patch = format!(
                    "@@ -0,0 +1,{rows} @@\n{}",
                    format!("+{}\n", "x".repeat(columns)).repeat(rows)
                );
                v.set("preview.txt", &patch, "history");
                for frame in 0..35 {
                    time += 1. / 60.;
                    let mut input = egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(734.75, 344.75))),
                        ..Default::default()
                    };
                    input
                        .viewports
                        .get_mut(&egui::ViewportId::ROOT)
                        .unwrap()
                        .native_pixels_per_point = Some(scale);
                    let out = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                v.show(ui, &mut false);
                            });
                    });
                    if frame >= 23 {
                        let bars = out
                            .shapes
                            .iter()
                            .filter(|s| matches!(&s.shape,egui::Shape::Rect(r) if r.fill == track))
                            .count();
                        assert_eq!(
                            bars, expected,
                            "scale {scale}, {columns}x{rows}, frame {frame}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn switching_large_patches_in_narrow_panes() {
        let ctx = egui::Context::default();
        let mut v = DiffView::default();
        let mut elapsed = Vec::new();
        let mut frames = Vec::new();
        let bulk = "+let rendered = \"RedGit\";\n".repeat(32_000);
        for i in 0..15 {
            let path = format!("src/views/detail/file-with-a-long-name-{i}.rs");
            let raw = format!("{HEADER}@@ -1 +1,32002 @@\n old\n{bulk}+{i}\n");
            let now = std::time::Instant::now();
            v.set(&path, &raw, "unstaged");
            assert_eq!(v.doc.text(v.doc.lines.len() - 1), i.to_string());
            if i >= 3 {
                elapsed.push(now.elapsed().as_micros());
            }
            let now = std::time::Instant::now();
            let mut split = i % 2 == 1;
            let width = [202., 319., 390.][i % 3];
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width + 16., 310.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let limit = ui.available_width();
                        assert!(v.show(ui, &mut split).is_none());
                        assert!(
                            ui.min_rect().width() <= limit + 1.0,
                            "pane overflow {} > {}",
                            ui.min_rect().width(),
                            limit
                        );
                    });
                },
            );
            assert!(output.shapes.len() < 550);
            if i >= 3 {
                frames.push(now.elapsed().as_micros());
            }
        }
        elapsed.sort_unstable();
        frames.sort_unstable();
        println!(
            "synthetic 32k-line patches, 12 switches, median indexing {} us, egui layout {} us (excludes Git and GPU)",
            (elapsed[5] + elapsed[6]) / 2,
            (frames[5] + frames[6]) / 2
        );
    }

    #[test]
    fn visible_rows_only_and_valid_utf8() {
        let ctx = egui::Context::default();
        let mut v = DiffView::default();
        v.set(
            "code",
            &format!(
                "{HEADER}{FIRST}{SECOND}{}",
                "+pub const x = \"điện 🪴\";\n".repeat(12000)
            ),
            "unstaged",
        );
        v.query = "điện".into();
        v.open_search();
        for mut split in [true, false] {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(800., 440.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        assert_eq!(v.show(ui, &mut split), None);
                    });
                },
            );
            assert!(output.shapes.len() < 600);
        }
    }
}

#[test]
fn apply_just_second_hunk_to_real_index() {
    use crate::{actions::Job, engine};
    use std::{fs, path::PathBuf, process::Command, sync::atomic::AtomicBool};
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let dir = std::env::temp_dir().join(format!("redgit-hunks-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let sandbox = Scratch(dir);
    let root = &sandbox.0;
    let env = [
        ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
        ("GIT_CONFIG_GLOBAL".to_string(), String::new()),
    ];
    let git = |args: &[&str]| {
        let result = Command::new(crate::read_git_exe())
            .current_dir(root)
            .args(args)
            .envs(env.iter().map(|(k, v)| (k, v)))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).unwrap()
    };
    git(&["init", "--template=", "-b", "main", "."]);
    git(&["config", "core.autocrlf", "false"]);
    let path = "ngày mới.txt";
    let file = root.join(path);
    let base = (0..48).map(|i| format!("LINE {i}\n")).collect::<String>();
    let first = base.replace("LINE 3\n", "change one\nextra line\n");
    let both = first.replace("LINE 41\n", "change two\n");
    fs::write(&file, &base).unwrap();
    git(&["add", "--", path]);
    fs::write(&file, &both).unwrap();
    let raw = engine::diff(root, "unstaged", "", path, "").unwrap();
    let doc = Document::parse(&raw);
    assert_eq!(doc.hunks.len(), 2);
    let apply = |action| {
        Job::patch(doc.patch(1).unwrap(), action)
            .run(root, &AtomicBool::new(false), |_| {}, &env)
            .unwrap();
    };
    apply("stage");
    assert_eq!(
        git(&["show", &format!(":{path}")]),
        base.replace("LINE 41\n", "change two\n")
    );
    apply("unstage");
    assert_eq!(git(&["show", &format!(":{path}")]), base);
    apply("discard");
    assert_eq!(fs::read_to_string(file).unwrap(), first);
}
