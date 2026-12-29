//! Editable Git ref picker. Store only row indices in temporary popup state;
//! repository data and the chosen value remain owned by the dialog.
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Frame, Id, Key, Margin, Modifiers, Popup,
    PopupCloseBehavior, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo,
    WidgetType, pos2,
    text::{CCursor, CCursorRange},
    vec2,
};

const FIELD: f32 = 29.;
const ROW: f32 = 27.;

#[derive(Default, Clone)]
struct List {
    original: String,
    filter: String,
    matches: Vec<usize>,
    source: (usize, usize),
    cursor: Option<usize>,
    offset: f32,
}

impl List {
    fn refresh(&mut self, candidates: &[String], query: &str) {
        let source = (candidates.as_ptr() as usize, candidates.len());
        if self.filter == query && self.source == source {
            return;
        }
        self.source = source;
        self.filter = query.into();
        self.matches.clear();
        if !query.is_empty() {
            let needle = query.to_lowercase();
            for (i, item) in candidates.iter().enumerate() {
                let matched = if item.is_ascii() && needle.is_ascii() {
                    item.as_bytes()
                        .windows(needle.len())
                        .any(|s| s.eq_ignore_ascii_case(needle.as_bytes()))
                } else {
                    item.to_lowercase().contains(&needle)
                };
                if matched {
                    self.matches.push(i);
                }
            }
        }
    }
    fn count(&self, candidates: &[String]) -> usize {
        if self.filter.is_empty() {
            candidates.len()
        } else {
            self.matches.len()
        }
    }
    fn item<'a>(&self, candidates: &'a [String], i: usize) -> Option<&'a str> {
        let index = if self.filter.is_empty() {
            i
        } else {
            *self.matches.get(i)?
        };
        candidates.get(index).map(String::as_str)
    }
    fn navigate(&mut self, down: bool, count: usize) {
        if count == 0 {
            self.cursor = None;
            return;
        }
        self.cursor = Some(match (self.cursor, down) {
            (None, true) => 0,
            (None, false) | (Some(0), false) => count - 1,
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => i - 1,
        });
    }
}

fn select_all(edit: &egui::Response, text: &str) {
    edit.request_focus();
    if let Some(mut state) = TextEdit::load_state(&edit.ctx, edit.id) {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(text.chars().count()),
        )));
        TextEdit::store_state(&edit.ctx, edit.id, state);
    }
}

fn glyph_button(ui: &Ui, id: Id, rect: Rect, label: &str, arrow: Option<bool>) -> bool {
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), label));
    let hot = response.hovered() || response.has_focus();
    let paint = ui.painter();
    if hot {
        paint.rect_filled(
            rect.shrink(2.),
            4,
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let stroke = Stroke::new(
        1.5_f32,
        if hot {
            ui.visuals().hyperlink_color
        } else {
            ui.visuals().weak_text_color()
        },
    );
    let p = |x, y| rect.center() + vec2(x, y);
    if let Some(open) = arrow {
        let y = if open { 2. } else { -2. };
        paint.line_segment([p(-4., y), p(0., -y)], stroke);
        paint.line_segment([p(0., -y), p(4., y)], stroke);
    } else {
        paint.line_segment([p(-3., -3.), p(3., 3.)], stroke);
        paint.line_segment([p(3., -3.), p(-3., 3.)], stroke);
    }
    response.on_hover_text(label).clicked()
}

fn branch_icon(ui: &Ui, center: egui::Pos2, color: Color32) {
    let p = |x, y| center + vec2(x, y);
    let stroke = Stroke::new(1.35_f32, color);
    let g = ui.painter();
    g.line_segment([p(-3.5, -3.5), p(-3.5, 3.5)], stroke);
    g.line_segment([p(-3.5, 1.5), p(3.5, -1.5)], stroke);
    g.line_segment([p(3.5, -1.5), p(3.5, -3.5)], stroke);
    for (x, y) in [(-3.5, -5.), (-3.5, 5.), (3.5, -5.)] {
        g.circle_stroke(p(x, y), 1.7, stroke);
    }
}

fn row(ui: &mut Ui, name: &str, focused: bool, current: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    let hot = response.hovered() || response.has_focus();
    let v = ui.visuals();
    let paint = ui.painter();
    if hot || focused {
        paint.rect_filled(
            rect.shrink(1.),
            4,
            if focused {
                v.selection.bg_fill
            } else {
                v.widgets.hovered.weak_bg_fill
            },
        );
    }
    let color = if current {
        v.hyperlink_color
    } else {
        v.text_color()
    };
    let mut job =
        egui::text::LayoutJob::simple_singleline(name.into(), FontId::proportional(13.), color);
    job.wrap.max_width = (rect.width() - 39.).max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = paint.layout_job(job);
    let clipped = galley.elided;
    paint.galley(
        rect.left_center() + vec2(9., -galley.size().y / 2.),
        galley,
        color,
    );
    if current {
        let c = rect.right_center() - vec2(15., 0.);
        let stroke = Stroke::new(1.65_f32, v.hyperlink_color);
        paint.line_segment([c + vec2(-5., 0.), c + vec2(-1.5, 3.5)], stroke);
        paint.line_segment([c + vec2(-1.5, 3.5), c + vec2(5., -4.)], stroke);
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::SelectableLabel, true, name));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if clipped {
        response.on_hover_text(name).clicked()
    } else {
        response.clicked()
    }
}

fn options(
    ui: &mut Ui,
    list: &mut List,
    candidates: &[String],
    selected: &str,
    height: f32,
    jump: bool,
) -> Option<String> {
    ui.spacing_mut().item_spacing.y = 0.;
    let n = list.count(candidates);
    if n == 0 {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let label = if selected.is_empty() {
            "No branches available"
        } else {
            "No matching branches"
        };
        ui.painter().text(
            rect.left_center() + vec2(8., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(13.),
            ui.visuals().weak_text_color(),
        );
        return None;
    }
    let mut scroll = ScrollArea::vertical()
        .id_salt("branches")
        .max_height(height)
        .auto_shrink([false, true]);
    if jump {
        let top = list.cursor.unwrap_or(0) as f32 * ROW;
        let offset = list.offset.clamp((top + ROW - height).max(0.), top);
        scroll = scroll.vertical_scroll_offset(offset);
    }
    let mut chosen = None;
    let shown = scroll.show_rows(ui, ROW, n, |ui, range| {
        for i in range {
            if let Some(name) = list.item(candidates, i)
                && row(ui, name, list.cursor == Some(i), name == selected)
            {
                chosen = Some(name.to_owned());
            }
        }
    });
    list.offset = shown.state.offset.y;
    chosen
}

/// Escape restores the pre-edit value. With an open list, Enter confirms the
/// keyboard-highlighted branch or keeps free text until the next dialog Enter.
pub(super) fn branch_picker(
    ui: &mut Ui,
    id: &str,
    label: &str,
    selected: &mut String,
    candidates: &[String],
    hint: &str,
    focus: &mut bool,
) -> bool {
    let base = ui.make_persistent_id(("branch-picker", id));
    let edit_id = base.with("edit");
    let popup_id = base.with("popup");
    let was_open = Popup::is_id_open(ui.ctx(), popup_id);
    let had_focus = ui.memory(|m| m.has_focus(edit_id));
    let enabled = ui.is_enabled() && !ui.is_sizing_pass();
    let consume = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let down = enabled && (was_open || had_focus) && consume(Key::ArrowDown);
    let up = enabled && (was_open || had_focus) && consume(Key::ArrowUp);
    let escape = enabled && was_open && consume(Key::Escape);
    let enter = enabled && was_open && consume(Key::Enter);
    let tab = was_open && ui.input(|i| i.key_pressed(Key::Tab));
    let label_response = ui.label(label);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FIELD), Sense::hover());
    let paint = ui.painter().clone();
    let v = ui.visuals();
    let muted = v.weak_text_color();
    let accent = v.hyperlink_color;
    let line = v.widgets.inactive.bg_stroke.color;
    paint.rect_filled(rect, 5, v.text_edit_bg_color());
    branch_icon(
        ui,
        rect.left_center() + vec2(14., 0.),
        if was_open { accent } else { muted },
    );
    let arrow_rect = Rect::from_min_max(pos2(rect.right() - 29., rect.top()), rect.max);
    let clear_rect = Rect::from_min_size(arrow_rect.min - vec2(22., 0.), vec2(22., FIELD));
    let input = Rect::from_min_max(
        rect.min + vec2(24., 1.),
        pos2(clear_rect.left(), rect.bottom() - 1.),
    );
    let previous = selected.clone();
    let edit = ui
        .place(
            input,
            TextEdit::singleline(selected)
                .id(edit_id)
                .frame(false)
                .margin(Margin::symmetric(1, 0))
                .hint_text(hint)
                .vertical_align(Align::Center)
                .desired_width(input.width())
                .min_size(input.size()),
        )
        .labelled_by(label_response.id);
    let clear =
        !selected.is_empty() && glyph_button(ui, base.with("clear"), clear_rect, "Clear", None);
    let arrow = glyph_button(
        ui,
        base.with("toggle"),
        arrow_rect,
        "Choose branch",
        Some(was_open),
    );
    paint.vline(
        arrow_rect.left(),
        rect.top() + 5. ..=rect.bottom() - 5.,
        Stroke::new(1_f32, line),
    );
    if enabled && std::mem::take(focus) {
        select_all(&edit, selected);
    }
    if clear {
        selected.clear();
        edit.request_focus();
    }
    let opening = !was_open && (arrow || edit.clicked() || edit.changed() || up || down || clear);
    if opening && enabled && ui.is_rect_visible(rect) {
        Popup::open_id(ui.ctx(), popup_id);
        if arrow || (edit.clicked() && !had_focus) {
            select_all(&edit, selected);
        }
    }
    let active = edit.has_focus() || was_open || opening;
    paint.rect_stroke(
        rect,
        5,
        Stroke::new(
            if active { 1.5_f32 } else { 1. },
            if active { accent } else { line },
        ),
        StrokeKind::Inside,
    );
    if !Popup::is_id_open(ui.ctx(), popup_id) {
        return false;
    }
    let mut list = ui
        .data_mut(|d| d.remove_temp::<List>(base))
        .unwrap_or_default();
    if !enabled || tab || !ui.is_rect_visible(rect) || (arrow && was_open) || escape {
        if escape {
            *selected = list.original;
            select_all(&edit, selected);
        }
        Popup::close_id(ui.ctx(), popup_id);
        return true;
    }
    let changed = edit.changed() || clear;
    let jump = opening || changed || down || up;
    if opening {
        list = List {
            original: previous,
            ..Default::default()
        };
    }
    let query = if changed {
        selected.trim()
    } else {
        list.filter.as_str()
    }
    .to_owned();
    list.refresh(candidates, &query);
    let count = list.count(candidates);
    if changed {
        list.cursor = None;
        list.offset = 0.;
    } else if opening {
        list.cursor = candidates.iter().position(|s| s == selected);
    }
    if down || up {
        list.navigate(down, count);
    }
    if enter {
        if let Some(i) = list.cursor
            && let Some(value) = list.item(candidates, i)
        {
            *selected = value.to_owned();
        }
        Popup::close_id(ui.ctx(), popup_id);
        select_all(&edit, selected);
        return true;
    }

    let screen = ui.ctx().content_rect();
    let room = (screen.bottom() - rect.bottom()).max(rect.top() - screen.top());
    let height = (((room - 17.) / ROW).floor().clamp(1., 8.)) * ROW;
    let width = rect.width().max(195.).min(screen.width() - 15.);
    let popup = Popup::new(popup_id, ui.ctx().clone(), rect, ui.layer_id())
        .open_memory(None)
        .gap(3.)
        .width(width)
        .frame(Frame::popup(ui.style()).inner_margin(4).corner_radius(6))
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            ui.set_width(width - 10.);
            options(ui, &mut list, candidates, selected, height, jump)
        });
    if let Some(response) = popup {
        if let Some(value) = response.inner {
            *selected = value;
            Popup::close_id(ui.ctx(), popup_id);
            select_all(&edit, selected);
            return true;
        }
        if response.response.clicked_elsewhere()
            && !ui.input(|i| {
                i.pointer
                    .interact_pos()
                    .is_some_and(|pos| rect.contains(pos))
            })
        {
            Popup::close_id(ui.ctx(), popup_id);
            return true;
        }
    }
    ui.data_mut(|d| d.insert_temp(base, list));
    opening || clear || changed || up || down || edit.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modal, PointerButton, Pos2, RawInput};

    struct Test {
        ctx: Context,
        selected: String,
        candidates: Vec<String>,
        focus: bool,
        base: Id,
    }
    impl Test {
        fn new() -> Self {
            let mut t = Self {
                ctx: Context::default(),
                selected: "main".into(),
                candidates: vec!["main".into(), "feature/one".into(), "feature/two".into()],
                focus: true,
                base: Id::NULL,
            };
            for _ in 0..4 {
                t.frame(vec![]);
            }
            t
        }
        fn frame(&mut self, events: Vec<Event>) -> bool {
            let mut handled = false;
            let _ = self.ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(860., 540.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    let modal = Modal::new(Id::new("picker-test")).show(ctx, |ui| {
                        ui.set_width(408.);
                        ScrollArea::vertical().max_height(108.).show(ui, |ui| {
                            ui.columns(2, |cols| {
                                cols[0].label("Remote");
                                cols[0].label("origin");
                                let ui = &mut cols[1];
                                self.base = ui.make_persistent_id(("branch-picker", "test"));
                                handled |= branch_picker(
                                    ui,
                                    "test",
                                    "Branch",
                                    &mut self.selected,
                                    &self.candidates,
                                    "Select a branch",
                                    &mut self.focus,
                                );
                            });
                        });
                    });
                    if handled {
                        assert!(!modal.should_close());
                    }
                },
            );
            handled
        }
        fn key(&mut self, key: Key) -> bool {
            let handled = self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }]);
            self.frame(vec![Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Default::default(),
            }]);
            handled
        }
        fn pos(&self, widget: &str) -> Pos2 {
            self.ctx
                .read_response(self.base.with(widget))
                .expect(widget)
                .rect
                .center()
        }
        fn click(&mut self, pos: Pos2) -> bool {
            self.frame(vec![Event::PointerMoved(pos)]);
            let mut handled = false;
            for pressed in [true, false] {
                handled |= self.frame(vec![Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Primary,
                    modifiers: Default::default(),
                }]);
            }
            for _ in 0..3 {
                self.frame(vec![]);
            }
            handled
        }
    }

    #[test]
    fn keyboard_selects_without_submitting_then_accepts_a_custom_name() {
        let mut t = Test::new();
        assert!(!Popup::is_any_open(&t.ctx));
        assert!(t.key(Key::ArrowDown));
        assert!(Popup::is_any_open(&t.ctx));
        assert!(t.key(Key::Enter));
        assert_eq!(t.selected, "feature/one");
        assert!(!Popup::is_any_open(&t.ctx));
        assert!(t.frame(vec![Event::Text("topic/mới".into())]));
        assert_eq!(t.selected, "topic/mới");
        assert!(Popup::is_any_open(&t.ctx));
        assert!(t.key(Key::Enter));
        assert!(!Popup::is_any_open(&t.ctx));
        assert_eq!(t.selected, "topic/mới");
        assert!(!t.key(Key::Enter));
    }

    #[test]
    fn menu_click_selects_outside_modal_scroll_clip_and_clear_can_be_undone() {
        let mut t = Test::new();
        assert!(t.click(t.pos("toggle")));
        assert!(Popup::is_any_open(&t.ctx));
        let popup = t.ctx.read_response(t.base.with("popup")).unwrap().rect;
        assert!(t.click(popup.left_top() + vec2(43., 5. + ROW * 2.5)));
        assert_eq!(t.selected, "feature/two");
        assert!(!Popup::is_any_open(&t.ctx));
        assert!(t.click(t.pos("clear")));
        assert!(t.selected.is_empty());
        assert!(Popup::is_any_open(&t.ctx));
        assert!(t.key(Key::Escape));
        assert_eq!(t.selected, "feature/two");
        assert!(!Popup::is_any_open(&t.ctx));
    }

    #[test]
    fn filter_many_and_wrap_around() {
        let mut t = Test::new();
        t.candidates = (0..12_000)
            .map(|n| format!("feature/team-{n:05}"))
            .collect();
        assert!(t.click(t.pos("toggle")));
        assert!(t.frame(vec![Event::Text("TEAM-1199".into())]));
        assert!(t.key(Key::ArrowUp));
        assert!(t.key(Key::Enter));
        assert_eq!(t.selected, "feature/team-11999");
        assert!(t.key(Key::ArrowDown));
        assert!(t.key(Key::Enter));
        assert_eq!(t.selected, "feature/team-00000");
    }
}
