use super::model::{Document, GAP, Kind};
use eframe::egui::{
    Align2, Color32 as Color, FontId, Painter, Rect, TextFormat, pos2, text::LayoutJob,
};
use std::ops::Range;

pub(super) struct Colors {
    pub fg: Color,
    pub faint: Color,
    pub border: Color,
    pub header: Color,
    pub accent: Color,
    pub green: Color,
    pub red: Color,
    pub plus: Color,
    pub minus: Color,
    emphasis_add: Color,
    emphasis_del: Color,
    gap: Color,
    keyword: Color,
    number: Color,
    search: Color,
    selection: Color,
    literal: Color,
}

impl Colors {
    pub fn new(dark: bool) -> Self {
        let c = |light: u32, dark_rgb: u32| {
            let [_, r, g, b] = if dark { dark_rgb } else { light }.to_be_bytes();
            Color::from_rgb(r, g, b)
        };
        Self {
            fg: c(0x1c3453, 0xe0e5ee),
            faint: c(0x61718b, 0x99adc4),
            border: c(0xd5ddeb, 0x414957),
            header: c(0xf4f6f9, 0x2b303a),
            accent: c(0x0064d9, 0x69b4ff),
            green: c(0x12763d, 0x62d69a),
            red: c(0xc6333c, 0xff8e90),
            plus: c(0xe0f8e8, 0x163e32),
            minus: c(0xffe5e5, 0x492933),
            emphasis_add: c(0xa5edbe, 0x225d45),
            emphasis_del: c(0xffbabb, 0x733443),
            gap: c(0xf3f5f8, 0x282c32),
            keyword: c(0x7942aa, 0xd7a4fa),
            literal: c(0x166047, 0xa4d998),
            number: c(0x965212, 0xf1b878),
            search: c(0xffdb78, 0x775600),
            selection: c(0x95cdff, 0x284c7b),
        }
    }
}

pub(super) const ROW: f32 = 18.;
pub(super) const CODE: f32 = 13.;
const SIGN: f32 = 15.;

#[derive(Clone, Copy)]
pub(super) struct Metrics {
    pub split: bool,
    pub advance: f32,
    pub gutter: f32,
    pub scroll: f32,
    pub visible: Rect,
}

impl Metrics {
    pub fn area(&self, right: bool) -> Rect {
        let mut area = self.visible;
        if self.split {
            if right {
                area.min.x = area.center().x;
            } else {
                area.max.x = area.center().x;
            }
        }
        area
    }
    pub fn indent(&self) -> f32 {
        self.gutter * (if self.split { 1. } else { 2. }) + SIGN
    }
    pub fn column(&self, x: f32, right: bool) -> usize {
        ((x - self.area(right).left() - self.indent() + self.scroll) / self.advance)
            .round()
            .max(0.) as usize
    }
}

pub(super) fn byte_at(text: &str, col: usize) -> usize {
    let mut n = 0;
    for (i, c) in text.char_indices() {
        if n >= col {
            return i;
        }
        n += if c == '\t' { 4 } else { 1 };
    }
    text.len()
}

pub(super) struct Renderer<'a> {
    pub doc: &'a Document,
    pub p: &'a Painter,
    pub colors: &'a Colors,
    pub metrics: Metrics,
    pub whitespace: bool,
    pub syntax: bool,
    pub query: &'a str,
}

impl Renderer<'_> {
    pub fn line(
        &self,
        index: usize,
        y: f32,
        right: bool,
        selection: Range<usize>,
        current_hit: bool,
    ) {
        let m = self.metrics;
        let p = self.p;
        let colors = &self.colors;
        let area = m.area(right);
        let row = Rect::from_x_y_ranges(area.x_range(), y..=y + ROW);
        if index == GAP {
            p.rect_filled(row, 0., colors.gap);
            return;
        }
        let line = &self.doc.lines[index];
        let content = Rect::from_min_max(pos2(row.left() + m.indent(), row.top()), row.max);
        let (bg, sign, fg) = match line.kind {
            Kind::Addition => (colors.plus, "+", colors.green),
            Kind::Removal => (colors.minus, "-", colors.red),
            _ => (Color::TRANSPARENT, "", colors.fg),
        };
        let column = |x: f32, number: u32| {
            if number > 0 {
                p.text(
                    pos2(x - 5., row.center().y),
                    Align2::RIGHT_CENTER,
                    number.to_string(),
                    FontId::monospace(12.),
                    colors.faint,
                );
            }
            p.vline(x, row.y_range(), (1., colors.border));
        };
        column(
            row.left() + m.gutter,
            if m.split && right { line.new } else { line.old },
        );
        if !m.split {
            column(row.left() + 2. * m.gutter, line.new);
        }
        if !content.is_positive() {
            return;
        }
        if !sign.is_empty() {
            p.rect_filled(content, 0., bg);
            p.text(
                pos2(content.left() - SIGN * 0.5, row.center().y),
                Align2::CENTER_CENTER,
                sign,
                FontId::monospace(CODE),
                fg,
            );
        }
        let text = self.doc.text(index);
        if text.is_empty() {
            return;
        }
        // Bound layout cost horizontally, including for minified JS and JSON.
        let first_col = (m.scroll / m.advance).floor() as usize;
        let end_col = first_col + (content.width() / m.advance).ceil() as usize + 3;
        let (visible, offset) = if text.len() > 4096 {
            let start = byte_at(text, first_col);
            let end = byte_at(text, end_col);
            (start..end, first_col as f32 * m.advance)
        } else {
            (0..text.len(), 0.)
        };
        if visible.is_empty() {
            return;
        }
        let emphasis = if line.kind == Kind::Addition {
            colors.emphasis_add
        } else {
            colors.emphasis_del
        };
        let mut job = LayoutJob::default();
        let mut matching = Vec::new();
        if !self.query.is_empty() {
            let query = self.query;
            matching.extend(
                text[visible.clone()]
                    .to_ascii_lowercase()
                    .match_indices(query)
                    .map(|(start, s)| {
                        let at = start + visible.start;
                        at..at + s.len()
                    }),
            );
        }
        let mut i = visible.start;
        let mut hit = 0;
        let mut token_end = 0;
        let mut token_fg = colors.fg;
        let plain = matches!(line.kind, Kind::Meta | Kind::Hunk);
        while i < visible.end {
            if i >= token_end {
                if self.syntax && !plain {
                    let (size, color) = token(&text[i..visible.end], colors);
                    token_end = i + size;
                    token_fg = color;
                } else {
                    token_end = visible.end;
                    token_fg = if plain { colors.faint } else { colors.fg };
                }
            }
            let mut stop = token_end;
            let mut bg = Color::TRANSPARENT;
            while hit < matching.len() && matching[hit].end <= i {
                hit += 1;
            }
            let mut layer = |range: &Range<usize>, color: Color| {
                if i < range.start {
                    stop = stop.min(range.start);
                } else if i < range.end {
                    stop = stop.min(range.end);
                    bg = color;
                }
            };
            layer(&line.emphasis, emphasis);
            if let Some(range) = matching.get(hit) {
                layer(range, colors.search);
            }
            layer(&selection, colors.selection);
            let part = &text[i..stop];
            let converted;
            let segment = if self.whitespace {
                converted = part.replace(' ', "·").replace('\t', "→   ");
                &converted
            } else if part.contains('\t') {
                converted = part.replace('\t', "    ");
                &converted
            } else {
                part
            };
            job.append(
                segment,
                0.,
                TextFormat {
                    font_id: FontId::monospace(CODE),
                    color: token_fg,
                    background: bg,
                    expand_bg: 0.,
                    ..Default::default()
                },
            );
            i = stop;
        }
        let galley = p.layout_job(job);
        let pos = pos2(
            content.left() - m.scroll + offset,
            row.center().y - galley.size().y / 2.,
        );
        p.with_clip_rect(content.intersect(p.clip_rect()))
            .galley(pos, galley, colors.fg);
        if current_hit {
            p.vline(row.left() + 1., row.y_range(), (2., colors.accent));
        }
    }
}

// Small line-local lexer keeps the common source formats readable without
// loading grammars or walking the whole file before the first frame.
fn token(input: &str, c: &Colors) -> (usize, Color) {
    let bytes = input.as_bytes();
    if input.starts_with("//") || input.starts_with("# ") || input.starts_with("-- ") {
        return (input.len(), c.faint);
    }
    match bytes[0] {
        quote @ (b'"' | b'\'') => {
            let mut escaped = false;
            for (idx, &ch) in bytes.iter().enumerate().skip(1) {
                if !escaped && ch == quote {
                    return (idx + 1, c.literal);
                }
                escaped = ch == b'\\' && !escaped;
            }
            (input.len(), c.literal)
        }
        b'0'..=b'9' => (
            bytes
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'.' || **b == b'_')
                .count(),
            c.number,
        ),
        b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
            let len = bytes
                .iter()
                .take_while(|b| b.is_ascii_alphanumeric() || **b == b'_')
                .count();
            let fg = match &input[..len] {
                "fn" | "pub" | "mod" | "let" | "var" | "const" | "class" | "static" | "while"
                | "else" | "if" | "break" | "return" | "new" | "match" | "enum" | "struct"
                | "trait" | "impl" | "for" | "async" | "await" | "mut" | "type" | "import"
                | "self" | "default" | "def" | "use" | "in" | "true" | "false" | "null"
                | "void" | "public" | "private" | "protected" | "switch" | "case" | "export"
                | "function" | "try" | "catch" | "from" | "interface" | "this" | "continue"
                | "yield" | "throw" | "as" | "using" | "namespace" => c.keyword,
                _ => c.fg,
            };
            (len, fg)
        }
        b' ' | b'\t' => (
            bytes.iter().take_while(|b| b.is_ascii_whitespace()).count(),
            c.fg,
        ),
        _ => (input.chars().next().unwrap().len_utf8(), c.fg),
    }
}
