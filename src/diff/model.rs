//! Index a Git patch once. Both layouts and the original bytes used by
//! 'git apply' share one allocation for all of the source text.
use std::ops::Range;

pub(super) const GAP: usize = usize::MAX;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    Hunk,
    Removal,
    Addition,
    Context,
    Meta,
}

#[derive(Debug)]
pub(super) struct Line {
    pub kind: Kind,
    pub old: u32,
    pub new: u32,
    text: Range<usize>,
    pub emphasis: Range<usize>,
    pub pair: usize,
}

#[derive(Debug)]
pub(super) struct Hunk {
    pub row: usize,
    bytes: Range<usize>,
}

#[derive(Default)]
pub(super) struct Document {
    raw: String,
    pub lines: Vec<Line>,
    pub pairs: Vec<[usize; 2]>,
    pub hunks: Vec<Hunk>,
    pub added: usize,
    pub removed: usize,
    pub cols: usize,
    pub numbers: usize,
    pub editable: bool,
    pub binary: bool,
}

fn starts(line: &str) -> Option<(u32, u32)> {
    let mut words = line.strip_prefix("@@ -")?.split_whitespace();
    let old = words.next()?.split(',').next()?.parse().ok()?;
    let new = words
        .next()?
        .strip_prefix('+')?
        .split(',')
        .next()?
        .parse()
        .ok()?;
    (words.next()? == "@@").then_some((old, new))
}

// A UTF-8 boundary is needed on *both* sides. Matching bytes alone is
// insufficient for a pair of characters with the same first UTF-8 byte.
fn changed(a: &str, b: &str) -> [Range<usize>; 2] {
    let from: usize = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let end: usize = a[from..]
        .chars()
        .rev()
        .zip(b[from..].chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(c, _)| c.len_utf8())
        .sum();
    [from..a.len() - end, from..b.len() - end]
}

impl Document {
    pub fn parse(patch: &str) -> Self {
        let mut doc = Self {
            raw: patch.to_owned(),
            ..Self::default()
        };
        let mut offset = 0;
        let mut old = 0u32;
        let mut new = 0u32;
        let mut files = 0;
        let mut has_old = false;
        let mut has_new = false;
        let mut unsupported = false;
        let mut max_number = 0;
        let mut header_end = 0;
        let mut body = false;
        for raw in patch.split_inclusive('\n') {
            let start = offset;
            offset += raw.len();
            let line = raw
                .trim_end_matches('\n')
                .strip_suffix('\r')
                .unwrap_or_else(|| raw.trim_end_matches('\n'));
            let end = start + line.len();
            if line.starts_with("diff --") {
                body = false;
                files += 1;
                if let Some(h) = doc.hunks.last_mut() {
                    h.bytes.end = start;
                }
            }
            let (kind, trim, left, right) = if let Some((a, b)) = starts(line) {
                if let Some(h) = doc.hunks.last_mut() {
                    h.bytes.end = h.bytes.end.min(start);
                }
                old = a;
                new = b;
                body = true;
                doc.hunks.push(Hunk {
                    row: doc.lines.len(),
                    bytes: start..patch.len(),
                });
                (Kind::Hunk, 0, 0, 0)
            } else if body {
                match line.as_bytes().first() {
                    Some(b'+') => {
                        doc.added += 1;
                        (Kind::Addition, 1, 0, new)
                    }
                    Some(b'-') => {
                        doc.removed += 1;
                        (Kind::Removal, 1, old, 0)
                    }
                    Some(b' ') => (Kind::Context, 1, old, new),
                    Some(b'\\') => (Kind::Meta, 0, 0, 0),
                    _ => {
                        unsupported = true;
                        (Kind::Meta, 0, 0, 0)
                    }
                }
            } else {
                if line.starts_with("Binary files ") || line == "GIT binary patch" {
                    doc.binary = true;
                }
                if line.starts_with("--- ") {
                    has_old = true;
                }
                if line.starts_with("+++ ") {
                    has_new = true;
                }
                if line.starts_with("rename ")
                    || line.starts_with("copy ")
                    || line.starts_with("old mode ")
                    || line.starts_with("new mode ")
                    || line.starts_with("diff --cc ")
                    || line.starts_with("diff --combined ")
                    || ((line.starts_with("index ") || line.contains("file mode "))
                        && (line.ends_with("160000") || line.ends_with("120000")))
                {
                    unsupported = true;
                }
                if files == 1 {
                    header_end = offset;
                }
                continue;
            };
            max_number = max_number.max(left).max(right);
            if right != 0 {
                new = new.saturating_add(1);
            }
            if left != 0 {
                old = old.saturating_add(1);
            }
            let text = start + trim..end;
            let content = &patch[text.clone()];
            let cols =
                content.len() + 3 * content.as_bytes().iter().filter(|b| **b == b'\t').count();
            doc.cols = doc.cols.max(cols);
            doc.lines.push(Line {
                kind,
                old: left,
                new: right,
                text,
                emphasis: 0..0,
                pair: 0,
            });
        }
        doc.numbers = max_number.to_string().len().max(2);
        doc.editable = files == 1
            && has_old
            && has_new
            && !doc.binary
            && !unsupported
            && !doc.hunks.is_empty()
            && !patch.contains('\u{FFFD}')
            && !patch.contains('\0')
            && patch.ends_with('\n')
            && doc.hunks[0].bytes.start == header_end;
        // Plain file contents, metadata-only changes, binary notices, and
        // merge conflict output remain readable, without any hunk actions.
        if doc.lines.is_empty() {
            let mut start = 0;
            for raw in patch.split_inclusive('\n') {
                let line = raw.trim_end_matches(['\n', '\r']);
                let kind = if files > 0 { Kind::Meta } else { Kind::Context };
                let nr = if kind == Kind::Meta {
                    0
                } else {
                    doc.lines.len() as u32 + 1
                };
                doc.lines.push(Line {
                    kind,
                    old: 0,
                    new: nr,
                    text: start..start + line.len(),
                    emphasis: 0..0,
                    pair: 0,
                });
                doc.cols = doc.cols.max(line.len());
                start += raw.len();
            }
            doc.numbers = doc.lines.len().to_string().len().max(2);
        }
        doc.align();
        doc
    }

    fn align(&mut self) {
        let mut i = 0;
        while i < self.lines.len() {
            let removed = i;
            while i < self.lines.len() && self.lines[i].kind == Kind::Removal {
                i += 1;
            }
            let added = i;
            while i < self.lines.len() && self.lines[i].kind == Kind::Addition {
                i += 1;
            }
            if i == removed {
                self.lines[i].pair = self.pairs.len();
                self.pairs.push([i, i]);
                i += 1;
                continue;
            }
            for n in 0..(added - removed).max(i - added) {
                let a = if removed + n < added {
                    removed + n
                } else {
                    GAP
                };
                let b = if added + n < i { added + n } else { GAP };
                if a != GAP && b != GAP {
                    let [l, r] = changed(self.text(a), self.text(b));
                    self.lines[a].emphasis = l;
                    self.lines[b].emphasis = r;
                }
                for idx in [a, b] {
                    if idx != GAP {
                        self.lines[idx].pair = self.pairs.len();
                    }
                }
                self.pairs.push([a, b]);
            }
        }
    }

    pub fn text(&self, idx: usize) -> &str {
        &self.raw[self.lines[idx].text.clone()]
    }
    pub fn row(&self, idx: usize, split: bool) -> usize {
        if split { self.lines[idx].pair } else { idx }
    }
    pub fn row_count(&self, split: bool) -> usize {
        if split {
            self.pairs.len()
        } else {
            self.lines.len()
        }
    }
    pub fn index(&self, row: usize, split: bool, right: bool) -> usize {
        if split {
            self.pairs[row][right as usize]
        } else {
            row
        }
    }
    pub fn hunk_row(&self, idx: usize, split: bool) -> usize {
        self.row(self.hunks[idx].row, split)
    }
    pub fn hunk_at(&self, row: usize, split: bool) -> usize {
        self.hunks
            .partition_point(|h| self.row(h.row, split) <= row)
            .saturating_sub(1)
    }
    pub fn patch(&self, idx: usize) -> Option<String> {
        if !self.editable {
            return None;
        }
        let h = self.hunks.get(idx)?;
        let mut patch = self.raw[..self.hunks[0].bytes.start].to_owned();
        patch.push_str(&self.raw[h.bytes.clone()]);
        Some(patch)
    }
    pub fn as_str(&self) -> &str {
        &self.raw
    }
}
