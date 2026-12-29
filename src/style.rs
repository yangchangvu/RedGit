use eframe::egui::{self, *};
pub fn fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let dir =
        std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:/Windows".into()))
            .join("Fonts");
    for (name, filename, family) in [
        ("Segoe UI", "segoeui.ttf", FontFamily::Proportional),
        ("Consolas", "consola.ttf", FontFamily::Monospace),
        ("Symbols", "segmdl2.ttf", FontFamily::Name("icons".into())),
        ("Semibold", "seguisb.ttf", FontFamily::Name("bold".into())),
    ] {
        let mut list = fonts.families[&FontFamily::Proportional].clone();
        if let Ok(data) = std::fs::read(dir.join(filename)) {
            fonts
                .font_data
                .insert(name.into(), FontData::from_owned(data).into());
            list.insert(0, name.into());
        }
        fonts.families.insert(family, list);
    }
    // Keep the OS fonts as fallbacks for scripts outside the bundled family.
    for (key, bytes, family) in [
        (
            "BeVietnamPro",
            include_bytes!("../assets/fonts/BeVietnamPro-Regular.ttf").as_slice(),
            FontFamily::Proportional,
        ),
        (
            "BeVietnamPro-SemiBold",
            include_bytes!("../assets/fonts/BeVietnamPro-SemiBold.ttf").as_slice(),
            FontFamily::Name("bold".into()),
        ),
    ] {
        fonts
            .font_data
            .insert(key.into(), FontData::from_static(bytes).into());
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, key.to_owned());
    }
    ctx.set_fonts(fonts);
}
pub fn setup(ctx: &Context, dark: bool, motion: bool) {
    // RedGit resolves Follow system itself. Pin egui to the same style slot
    // before setting visuals so a light system cannot reset dark popups.
    ctx.set_theme(if dark { Theme::Dark } else { Theme::Light });
    let p = Palette::new(dark);
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.window_fill = p.bg;
    v.panel_fill = p.bg;
    v.extreme_bg_color = p.gap;
    v.text_edit_bg_color = Some(p.input);
    v.text_cursor.stroke.color = p.blue;
    v.faint_bg_color = p.soft;
    v.override_text_color = Some(p.text);
    v.selection.bg_fill = p.select;
    v.weak_text_color = Some(p.muted);
    v.selection.stroke = Stroke::new(1_f32, p.text);
    v.hyperlink_color = p.blue;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1_f32, p.line);
    v.widgets.inactive.weak_bg_fill = p.gap;
    v.widgets.inactive.bg_fill = p.soft;
    v.widgets.inactive.bg_stroke = Stroke::new(1_f32, p.line);
    v.widgets.hovered.weak_bg_fill = p.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1_f32, p.blue);
    v.widgets.active.weak_bg_fill = p.select;
    v.widgets.open.weak_bg_fill = p.select;
    // Solid scrollbars use the foreground stroke as their handle, leaving
    // button fills and the explicit text and input colors independent.
    v.widgets.inactive.fg_stroke.color = p.muted.lerp_to_gamma(p.bg, 0.28);
    v.widgets.hovered.fg_stroke.color = p.muted;
    v.widgets.active.fg_stroke.color = p.blue;
    for widget in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
    ] {
        widget.corner_radius = 4.into();
    }
    v.window_corner_radius = 5.into();
    v.menu_corner_radius = 5.into();
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        for (style, size) in [
            (TextStyle::Body, 13.),
            (TextStyle::Button, 13.),
            (TextStyle::Small, 11.5),
            (TextStyle::Heading, 16.),
        ] {
            s.text_styles.insert(style, FontId::proportional(size));
        }
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.));
        s.spacing.item_spacing = vec2(5., 3.);
        s.spacing.button_padding = vec2(7., 3.);
        s.spacing.interact_size = vec2(32., 22.);
        s.animation_time = if motion { 0.175 } else { 0. };
        // Use the same non-overlapping lane for both axes, only on overflow.
        s.spacing.scroll = style::ScrollStyle {
            bar_width: 8.,
            bar_inner_margin: 2.,
            bar_outer_margin: 3.,
            handle_min_length: 34.,
            foreground_color: true,
            ..style::ScrollStyle::solid()
        };
    });
}
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub soft: Color32,
    pub input: Color32,
    pub gap: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub hover: Color32,
    pub select: Color32,
    pub active: Color32,
    pub blue: Color32,
    pub green: Color32,
    pub red: Color32,
    pub gold: Color32,
}
pub fn rgb(c: u32) -> Color32 {
    Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let c = |l, d| rgb(if dark { d } else { l });
        Self {
            bg: c(0xffffff, 0x20242b),
            soft: c(0xf6f8fb, 0x252b34),
            input: c(0xffffff, 0x191f28),
            gap: c(0xe8edf4, 0x161a21),
            text: c(0x19283d, 0xe2e6ee),
            muted: c(0x556579, 0xa8b5c9),
            line: c(0xd5dce6, 0x393f49),
            hover: c(0xe7eff9, 0x313d4d),
            select: c(0xd5e5f8, 0x274668),
            active: c(0xc9e1fc, 0x244c76),
            blue: c(0x096ac9, 0x70b7ff),
            green: c(0x15823f, 0x60d593),
            red: c(0xc83540, 0xff8588),
            gold: c(0xb46a08, 0xf5bc65),
        }
    }
}
pub fn text(ui: &Ui, pos: Pos2, align: Align2, s: &str, size: f32, c: Color32) -> Rect {
    ui.painter()
        .text(pos, align, s, FontId::proportional(size), c)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Center a single glyph by its ink, independent of baseline and descenders.
pub fn initial(ui: &Ui, center: Pos2, label: &str, size: f32, color: Color32) {
    let glyph = label
        .trim()
        .chars()
        .next()
        .and_then(|c| c.to_uppercase().next())
        .unwrap_or('?');
    let g = ui
        .painter()
        .layout_no_wrap(glyph.to_string(), bold(size), color);
    paint_centered(ui, center, g, color);
}
fn paint_centered(ui: &Ui, center: Pos2, g: std::sync::Arc<Galley>, color: Color32) {
    let bounds = if g.mesh_bounds.is_finite() {
        g.mesh_bounds
    } else {
        g.rect
    };
    let pos = center - bounds.center().to_vec2();
    let scale = ui.ctx().pixels_per_point();
    ui.painter().galley(
        pos2(
            (pos.x * scale).round() / scale,
            (pos.y * scale).round() / scale,
        ),
        g,
        color,
    );
}
pub fn avatar(ui: &Ui, center: Pos2, author: &str, email: &str, radius: f32) {
    let colors = [
        0x32659c, 0x8c4f8d, 0x00766f, 0x956011, 0x6251af, 0xa74762, 0x226c85,
    ];
    let key = if email.is_empty() { author } else { email };
    let seed = key
        .bytes()
        .fold(17usize, |a, b| a.wrapping_mul(31).wrapping_add(b as usize));
    let color = rgb(colors[seed % colors.len()]);
    ui.painter().circle_filled(center, radius, color);
    initial(
        ui,
        center,
        author,
        if radius > 12. { 21. } else { 10.5 },
        Color32::WHITE,
    );
}
pub fn icon(ui: &Ui, pos: Pos2, ch: &str, size: f32, c: Color32) {
    let pt = |x: f32, y: f32| pos + vec2(x, y) * (size / 16.);
    let stroke = Stroke::new(1.45_f32, c);
    let paint = ui.painter();
    let line = |x, y, u, v| {
        paint.line_segment([pt(x, y), pt(u, v)], stroke);
    };
    let path = |points: Vec<Pos2>| {
        paint.add(Shape::line(points, stroke));
    };
    match ch {
        "\u{e8ad}" => {
            line(-4., -4., -4., 4.);
            path(vec![pt(-4., 1.5), pt(1., 1.5), pt(4., -1.), pt(4., -4.)]);
            for (x, y) in [(-4., -5.), (-4., 5.), (4., -5.)] {
                paint.circle_stroke(pt(x, y), size * 0.115, stroke);
            }
            return;
        }
        "\u{e74e}" | "\u{e74a}" | "\u{e896}" => {
            let d = if ch == "\u{e74a}" { -1. } else { 1. };
            line(0., -7. * d, 0., 2. * d);
            path(vec![pt(-3.6, -d), pt(0., 2.7 * d), pt(3.6, -d)]);
            let sy = if d > 0. { 5.5 } else { 6. };
            if ch == "\u{e896}" {
                path(vec![pt(-6.5, 1.), pt(-6.5, sy), pt(6.5, sy), pt(6.5, 1.)]);
            } else {
                paint.rect_filled(
                    Rect::from_two_pos(pt(-6.5, sy - 1.7), pt(6.5, sy + 1.)),
                    0.5,
                    c,
                );
            }
            return;
        }
        "\u{e7b8}" => {
            for y in [-3., 0.5, 4.] {
                path(vec![pt(-7., y), pt(0., y + 3.), pt(7., y)]);
            }
            path(vec![pt(-7., -3.), pt(0., -6.), pt(7., -3.)]);
            return;
        }
        "\u{e8b7}" | "\u{e838}" | "\u{e8da}" => {
            path(vec![
                pt(-6.9, 5.2),
                pt(-6.9, -5.),
                pt(-1.4, -5.),
                pt(0.8, -3.),
                pt(6., -3.),
                pt(6., -1.),
            ]);
            path(vec![
                pt(-6.9, 5.2),
                pt(-4.9, -1.),
                pt(7.5, -1.),
                pt(5.4, 5.2),
                pt(-6.9, 5.2),
            ]);
            return;
        }
        "\u{e8a5}" => {
            for k in [-4., 0., 4.] {
                line(-1., k, 6., k);
                paint.circle_filled(pt(-5., k), 1.45, c);
            }
            return;
        }
        "\u{e77b}" => {
            paint.circle_filled(pt(0., -3.8), size * 0.235, c);
            paint.add(Shape::convex_polygon(
                vec![
                    pt(-6.5, 6.5),
                    pt(-5.4, 3.),
                    pt(-2., 1.),
                    pt(2., 1.),
                    pt(5.4, 3.),
                    pt(6.5, 6.5),
                ],
                c,
                Stroke::NONE,
            ));
            return;
        }
        _ => {}
    }
    let glyph = ui.painter().layout_no_wrap(
        ch.to_string(),
        FontId::new(size, FontFamily::Name("icons".into())),
        c,
    );
    paint_centered(ui, pos, glyph, c);
}
pub fn clipped(ui: &Ui, rect: Rect, label: &str, color: Color32, bold: bool) -> Rect {
    let family = if bold {
        FontFamily::Name("bold".into())
    } else {
        FontFamily::Proportional
    };
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.replace(['\n', '\r'], " "),
        FontId::new(13., family),
        color,
    );
    job.wrap.max_width = rect.width().max(1.);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.painter().layout_job(job);
    let pos = rect.left_center() - vec2(0., galley.size().y * 0.5);
    let size = if galley.elided {
        vec2(rect.width() + 1., galley.size().y)
    } else {
        galley.size()
    };
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(rect))
        .galley(pos, galley, color);
    Rect::from_min_size(pos, size)
}
pub fn surface<R>(
    ui: &mut Ui,
    rect: Rect,
    fill: Color32,
    id: impl std::hash::Hash,
    draw: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.painter().rect_filled(rect, 8, fill);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    draw(&mut child)
}
pub fn hit(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash,
    p: Palette,
    selected: bool,
) -> Response {
    let id = ui.make_persistent_id(id);
    let r = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let amt = ui
        .ctx()
        .animate_bool(id.with("hover"), r.hovered() || r.has_focus());
    if selected || amt > 0. {
        ui.painter().rect_filled(
            rect,
            4,
            if selected {
                p.select
            } else {
                p.hover.gamma_multiply(amt)
            },
        );
    }
    r
}
#[allow(clippy::too_many_arguments)]
pub fn split(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    horizontal: bool,
    value: &mut f32,
    min: f32,
    max: f32,
    scale: f32,
    p: Palette,
) {
    let r = ui
        .interact(rect, ui.make_persistent_id(id), Sense::drag())
        .on_hover_cursor(if horizontal {
            CursorIcon::ResizeHorizontal
        } else {
            CursorIcon::ResizeVertical
        });
    if r.hovered() || r.dragged() {
        ui.painter().rect_filled(rect.shrink(1.), 2, p.active);
    }
    if r.dragged() {
        *value = (*value
            + if horizontal {
                r.drag_delta().x / scale
            } else {
                r.drag_delta().y / scale
            })
        .clamp(min, max.max(min));
    }
}
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w.max(0.), h.max(0.)))
}
/// Shared search surface for the sidebar, history, repository manager and launcher.
pub fn search_box(
    ui: &mut Ui,
    rect: Rect,
    id: &str,
    value: &mut String,
    hint: &str,
    p: Palette,
) -> Response {
    let icon_width = if rect.height() <= 26. { 24. } else { 29. };
    let clear = if value.is_empty() { 5. } else { 24. };
    let pad = ((rect.height() - 18.) * 0.5).floor().max(1.) as i8;
    ui.painter().rect_filled(rect, 5, p.input);
    icon(
        ui,
        rect.left_center() + vec2(icon_width * 0.52, 0.),
        "\u{e721}",
        13.,
        p.muted,
    );
    let field = box_at(
        rect.left() + icon_width,
        rect.top(),
        rect.width() - icon_width - clear,
        rect.height(),
    );
    let mut response = ui.put(
        field,
        TextEdit::singleline(value)
            .id_salt(id)
            .frame(false)
            .desired_width(field.width())
            .margin(Margin::symmetric(0, pad))
            .text_color(p.text)
            .hint_text(RichText::new(hint).color(p.muted)),
    );
    if !value.is_empty() {
        let cancel = Rect::from_center_size(rect.right_center() - vec2(13., 0.), vec2(20., 20.));
        let button = hit(ui, cancel, (id, "clear"), p, false);
        icon(ui, cancel.center(), "\u{e711}", 10., p.muted);
        if button.on_hover_text("Clear").clicked() {
            value.clear();
            response.mark_changed();
            response.request_focus();
        }
    }
    ui.painter().rect_stroke(
        rect,
        5,
        (1., if response.has_focus() { p.blue } else { p.line }),
        StrokeKind::Inside,
    );
    response
}

pub fn glyph_button(ui: &mut Ui, rect: Rect, id: &str, code: &str, tip: &str, p: Palette) -> bool {
    let r = hit(ui, rect, id, p, false);
    icon(ui, rect.center(), code, 13., p.muted);
    r.on_hover_text(tip).clicked()
}

// Track the clicked row as well as the interval. Fast clicks on different rows
// must never turn a selection into a stage or checkout.
pub fn double_click(response: &Response, key: impl std::hash::Hash) -> bool {
    if !response.clicked() {
        return false;
    }
    let slot = Id::new("redgit_last_click");
    let target = response.id.with(key);
    let Some(point) = response.interact_pointer_pos() else {
        return false;
    };
    let double = response.double_clicked();
    let now = response.ctx.input(|i| i.time);
    response.ctx.data_mut(|d| {
        let previous = d.get_temp::<(Id, Pos2, f64)>(slot);
        d.insert_temp(slot, (target, point, now));
        double
            && previous.is_some_and(|(id, pos, t)| {
                id == target && point.distance(pos) <= 5. && now > t && now - t <= 0.5
            })
    })
}
