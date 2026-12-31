//! Resolve standard or diff3 conflict markers in a temporary editor.
//! Marker-free text goes to a separate read-only review before staging.
use super::*;
use std::{fs, io::Write as _, ops::Range};

use redgit::actions::read_resolution_file as read_checked;

pub(super) struct Resolver {
    root: PathBuf,
    path: String,
    review: Option<super::conflict_review::Review>,
    suggestions: Option<std::sync::mpsc::Receiver<Vec<Option<String>>>>,
    original: String,
    chunks: Vec<Chunk>,
    active: usize,
    confirming: bool,
    error: String,
}

struct Chunk {
    range: Range<usize>,
    line: usize,
    left_name: String,
    right_name: String,
    left: String,
    base: Option<String>,
    right: String,
    result: String,
    resolved: bool,
    combined: Option<String>,
    crlf: bool,
}

fn marker(line: &str) -> Option<(u8, usize, &str)> {
    let line = line.trim_end_matches(['\n', '\r']);
    let c = *line.as_bytes().first()?;
    if !matches!(c, b'<' | b'|' | b'=' | b'>') {
        return None;
    }
    let n = line.as_bytes().iter().take_while(|&&b| b == c).count();
    if n < 7 || (line.len() > n && !line[n..].starts_with(' ')) {
        return None;
    }
    if c == b'=' && line.len() != n {
        return None;
    }
    Some((c, n, line[n..].trim()))
}

fn parse(input: &str) -> Result<Vec<Chunk>, String> {
    let mut chunks = vec![];
    let start = input
        .strip_prefix('\u{feff}')
        .map_or(0, |s| input.len() - s.len());
    let mut lines = input[start..].split_inclusive('\n').enumerate();
    let mut offset = start;
    while let Some((number, line)) = lines.next() {
        let begin = offset;
        offset += line.len();
        let Some((b'<', n, left_name)) = marker(line) else {
            if marker(line).is_some() {
                return Err(format!("Unmatched conflict marker at line {}.", number + 1));
            }
            continue;
        };
        let mut current = offset;
        let mut left = None;
        let mut base = None;
        let mut separator = false;
        let mut complete = false;
        for (_, segment) in lines.by_ref() {
            let loc = offset;
            offset += segment.len();
            let Some((kind, size, label)) = marker(segment) else {
                continue;
            };
            if size != n {
                continue;
            }
            let source = &input[current..loc];
            match kind {
                b'|' if left.is_none() && !separator => left = Some(source),
                b'=' if !separator => {
                    if left.is_some() {
                        base = Some(source.to_owned());
                    } else {
                        left = Some(source);
                    }
                    separator = true;
                }
                b'>' if separator => {
                    chunks.push(Chunk {
                        range: begin..offset,
                        line: number + 1,
                        left_name: left_name.into(),
                        right_name: label.into(),
                        left: left.unwrap_or_default().into(),
                        base,
                        right: source.into(),
                        result: String::new(),
                        resolved: false,
                        combined: None,
                        crlf: line.ends_with("\r\n"),
                    });
                    complete = true;
                    break;
                }
                _ => {
                    return Err(format!(
                        "Nested or malformed conflict near line {}.",
                        number + 1
                    ));
                }
            }
            current = offset;
        }
        if !complete {
            return Err(format!("Incomplete conflict near line {}.", number + 1));
        }
    }
    Ok(chunks)
}

// Only suggest replacements with a one-to-one line mapping across all
// three index entries. Never concatenate competing edits to the same line.
fn combine(base: &[&str], left: &[&str], right: &[&str]) -> Option<String> {
    if left.len() != right.len() || base.len() != left.len() || base.len() < 2 {
        return None;
    }
    let (mut used_left, mut used_right) = (false, false);
    let mut result = String::new();
    for ((base, left), right) in base.iter().zip(left).zip(right) {
        let line = if left == right {
            left
        } else if left == base {
            used_right = true;
            right
        } else if right == base {
            used_left = true;
            left
        } else {
            return None;
        };
        result.push_str(line);
    }
    (used_left && used_right).then_some(result)
}

pub(super) fn suggestions(root: &Path, path: &str, text: &str) -> Option<Vec<Option<String>>> {
    let versions = redgit::engine::conflict_inputs(root, path).ok()?;
    let [base, ours, theirs] = versions
        .each_ref()
        .map(|v| v.split_inclusive('\n').collect::<Vec<_>>());
    if base.len() != ours.len() || base.len() != theirs.len() {
        return None;
    }
    let normalized = text.replace("\r\n", "\n");
    let chunks = parse(&normalized).ok()?;
    let mut extra = 0;
    let mut results = Vec::new();
    for h in chunks {
        let left: Vec<_> = h.left.split_inclusive('\n').collect();
        let right: Vec<_> = h.right.split_inclusive('\n').collect();
        if left.len() != right.len() {
            return None;
        }
        let start = h.line.checked_sub(1 + extra)?;
        let range = start..start + left.len();
        if ours.get(range.clone())? != left || theirs.get(range.clone())? != right {
            return None;
        }
        extra += normalized[h.range].lines().count() - left.len();
        results.push(combine(&base[range], &left, &right));
    }
    Some(results)
}

impl Resolver {
    pub(super) fn open(root: &Path, path: &str) -> Result<Self, String> {
        let (_, mut original, _) = read_checked(root, path)?;
        let chunks = parse(&original)?;
        let review = chunks.is_empty().then(|| {
            super::conflict_review::Review::begin(
                root.into(),
                path.into(),
                std::mem::take(&mut original),
            )
        });
        let suggestions = chunks
            .iter()
            .any(|h| h.left.lines().count() > 1 && h.right.lines().count() > 1)
            .then(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                let (root, path, text) = (root.to_owned(), path.to_owned(), original.clone());
                std::thread::spawn(move || {
                    if let Some(values) = suggestions(&root, &path, &text) {
                        let _ = tx.send(values);
                    }
                });
                rx
            });
        Ok(Self {
            suggestions,
            review,
            root: root.into(),
            path: path.into(),
            original,
            chunks,
            active: 0,
            confirming: false,
            error: String::new(),
        })
    }
    fn composed(&self) -> Result<String, String> {
        let mut out = String::with_capacity(self.original.len());
        let mut cursor = 0;
        for h in &self.chunks {
            if !h.resolved {
                return Err(format!("Resolve the conflict at line {} first.", h.line));
            }
            if h.result.contains('\0')
                || h.result
                    .lines()
                    .any(|l| matches!(marker(l), Some((b'<' | b'>', _, _))))
            {
                return Err(format!(
                    "Remove the remaining markers or invalid characters at line {}.",
                    h.line
                ));
            }
            out.push_str(&self.original[cursor..h.range.start]);
            if h.crlf {
                out.push_str(&h.result.replace("\r\n", "\n").replace('\n', "\r\n"));
            } else {
                out.push_str(&h.result);
            }
            if !h.result.is_empty()
                && !h.result.ends_with('\n')
                && h.range.end < self.original.len()
            {
                out.push_str(if h.crlf { "\r\n" } else { "\n" });
            }
            cursor = h.range.end;
        }
        out.push_str(&self.original[cursor..]);
        Ok(out)
    }
    fn save(&self) -> Result<(), String> {
        if !self.confirming {
            return Err("Confirm the replacement first.".into());
        }
        let data = self.composed()?;
        let (file, current, perms) = read_checked(&self.root, &self.path)?;
        let stale = "The file changed on disk. Close and reopen the resolver to review the latest contents.";
        if current != self.original {
            return Err(stale.into());
        }
        let tmp = file.with_file_name(format!(
            ".redgit-resolution-{}-{}.tmp",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let mut stream = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        let replace = || -> Result<(), String> {
            stream.set_permissions(perms).map_err(|e| e.to_string())?;
            stream
                .write_all(data.as_bytes())
                .map_err(|e| e.to_string())?;
            stream.sync_all().map_err(|e| e.to_string())?;
            drop(stream);
            let (verified, current, _) = read_checked(&self.root, &self.path)?;
            if verified != file || current != self.original {
                return Err(stale.into());
            }
            fs::rename(&tmp, file).map_err(|e| e.to_string())
        };
        let result = replace();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }

    fn editor(&mut self, ui: &mut Ui, ctx: &Context) -> bool {
        let p = Palette::new(ui.visuals().dark_mode);
        let mut close = false;
        ui.set_width((ctx.content_rect().width() - 64.).clamp(290., 1050.));
        ui.spacing_mut().item_spacing = vec2(6., 6.);
        ui.horizontal(|ui| {
            ui.add(Label::new(RichText::new(&self.path).color(p.muted)).truncate())
                .on_hover_text(&self.path);
        });
        ui.separator();
        if self.confirming {
            ui.label(
                "Save the edited result to the working folder? You can review it before staging.",
            );
            ui.horizontal(|ui| {
                if ui.button("Back to editor").clicked() {
                    self.confirming = false;
                }
                let save_only = ui.button("Save only").clicked();
                let review = ui.button("Save & review…").clicked();
                if save_only || review {
                    match self.save() {
                        Ok(()) if review => {
                            self.confirming = false;
                            match Self::open(&self.root, &self.path) {
                                Ok(updated) => *self = updated,
                                Err(e) => self.error = e,
                            }
                        }
                        Ok(()) => close = true,
                        Err(e) => {
                            self.error = e;
                            self.confirming = false;
                        }
                    }
                }
            });
            return close;
        }
        if let Some(rx) = &self.suggestions {
            match rx.try_recv() {
                Ok(suggestions) => {
                    for (chunk, suggestion) in self.chunks.iter_mut().zip(suggestions) {
                        chunk.combined = suggestion;
                    }
                    self.suggestions = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(60))
                }
                Err(_) => self.suggestions = None,
            }
        }
        let all = self.chunks.len();
        let count = self.chunks.iter().filter(|v| v.resolved).count();
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.active > 0, Button::new("Previous"))
                .clicked()
            {
                self.active -= 1;
            }
            ui.strong(format!("Conflict {} of {all}", self.active + 1));
            if ui
                .add_enabled(self.active + 1 < all, Button::new("Next"))
                .clicked()
            {
                self.active += 1;
            }
            ui.weak(format!("{count} resolved"));
        });
        let height = ((ctx.content_rect().height() - 360.) / 2.).clamp(58., 290.);
        let h = &mut self.chunks[self.active];
        ui.push_id(self.active, |ui| {
            ui.columns(2, |cols| {
                for (i, (title, name, code, fg)) in [
                    ("Left", &h.left_name, &h.left, p.blue),
                    ("Right", &h.right_name, &h.right, p.green),
                ]
                .into_iter()
                .enumerate()
                {
                    let pane = &mut cols[i];
                    pane.add(
                        Label::new(
                            RichText::new(format!("{title}   {name}"))
                                .color(fg)
                                .strong(),
                        )
                        .truncate(),
                    );
                    Frame::new()
                        .fill(p.soft)
                        .stroke((1., p.line))
                        .inner_margin(6)
                        .show(pane, |ui| {
                            ScrollArea::both()
                                .id_salt(("choose", i))
                                .max_height(height)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add(
                                        Label::new(RichText::new(code.as_str()).monospace())
                                            .selectable(true)
                                            .extend(),
                                    );
                                });
                        });
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (title, choice) in [
                    ("Accept left", 0),
                    ("Accept right", 1),
                    ("Append both", 2),
                    ("Use base", 3),
                    ("Remove both", 4),
                    ("Combine edits", 5),
                ] {
                    if choice == 5 && h.combined.is_none() {
                        continue;
                    }
                    if choice == 3 && h.base.is_none() {
                        continue;
                    }
                    if ui.button(title).clicked() {
                        h.result = match choice {
                            0 => h.left.clone(),
                            1 => h.right.clone(),
                            2 => format!("{}{}", h.left, h.right),
                            3 => h.base.clone().unwrap_or_default(),
                            5 => h.combined.clone().unwrap_or_default(),
                            _ => String::new(),
                        };
                        h.result = h.result.replace("\r\n", "\n");
                        h.resolved = true;
                        self.error.clear();
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.strong(format!("Result at line {}", h.line));
                if h.resolved {
                    ui.colored_label(p.green, "Resolved");
                } else {
                    ui.weak("Choose a side or type a result");
                }
            });
            ScrollArea::both()
                .id_salt("editor")
                .auto_shrink([false, false])
                .max_height(height)
                .show(ui, |ui| {
                    let edit = ui.add(
                        TextEdit::multiline(&mut h.result)
                            .code_editor()
                            .desired_width(ui.available_width())
                            .desired_rows((height / 17.) as usize),
                    );
                    if edit.changed() {
                        h.resolved = true;
                        self.error.clear();
                    }
                });
        });
        if !self.error.is_empty() {
            ui.colored_label(p.red, &self.error);
        }
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                close = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        self.chunks.iter().all(|h| h.resolved),
                        Button::new("Save resolution…"),
                    )
                    .clicked()
                {
                    match self.composed() {
                        Ok(_) => self.confirming = true,
                        Err(e) => self.error = e,
                    }
                }
                ui.weak("Review before staging");
            });
        });
        close
    }
    pub(super) fn take_resolution(&mut self, root: &Path) -> Option<Job> {
        if root != self.root {
            return None;
        }
        self.review.as_mut()?.submit.take()
    }

    pub(super) fn show(&mut self, ctx: &Context) -> bool {
        if let Some(review) = &mut self.review {
            return super::Dialog::overlay(ctx, "Review conflict", 840., false, |ui| {
                review.show(ui, ctx, &self.path)
            });
        }
        let closed = super::Dialog::overlay(ctx, "Resolve conflicts", 1050., false, |ui| {
            self.editor(ui, ctx)
        });
        // A click outside must not silently discard manual edits.
        if ctx.input(|i| i.key_pressed(Key::Escape)) && self.confirming {
            self.confirming = false;
        }
        closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    const DIFF3: &str =
        "<<<<<<< HEAD\r\nmột\r\n||||||| base\r\nold\r\n=======\r\nhai\r\n>>>>>>> feature\r\n";
    const SIMPLE: &str = "<<<<<<< HEAD\nleft\n=======\nright\n>>>>>>> branch\n";
    #[test]
    fn parse_diff3_labels_and_incomplete_sections() {
        let file = format!("intro\r\n{DIFF3}between\n{SIMPLE}end");
        let h = parse(&file).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].line, 2);
        assert_eq!(h[0].base.as_deref(), Some("old\r\n"));
        assert_eq!(h[0].left, "một\r\n");
        assert_eq!(h[0].right, "hai\r\n");
        assert_eq!(&file[h[0].range.clone()], DIFF3);
        assert_eq!(&file[h[1].range.clone()], SIMPLE);
        assert!(parse("<<<<<<< ONE\n=======\n").is_err());
        assert!(parse("plain text").unwrap().is_empty());
        assert!(parse("saved\n>>>>>>> incoming").is_err());
        assert!(parse(&format!("<<<<<<< HEAD\n{SIMPLE}=======\n>>>>>>> nested")).is_err());
    }

    #[test]
    fn combine_only_disjoint_line_edits() {
        let base = ["skin: 0\n", "animation: 0\n"];
        let local = ["skin: 1\n", "animation: 0\n"];
        let remote = ["skin: 0\n", "animation: 2\n"];
        assert_eq!(
            combine(&base, &local, &remote).unwrap(),
            "skin: 1\nanimation: 2\n"
        );
        assert!(combine(&base, &local, &["skin: 3\n", "animation: 2\n"]).is_none());
        assert!(combine(&base, &local, &remote[..1]).is_none());
        assert!(combine(&base, &base, &local).is_none());
    }
    #[test]
    fn editor_fits_small_windows_even_with_long_code() {
        let ctx = Context::default();
        let original = SIMPLE.replace("left", &"word".repeat(500));
        let mut resolver = Resolver {
            review: None,
            suggestions: None,
            root: PathBuf::new(),
            path: "src/foo.txt".into(),
            chunks: parse(&original).unwrap(),
            original,
            active: 0,
            confirming: false,
            error: String::new(),
        };
        let screen = Rect::from_min_size(pos2(0., 0.), vec2(900., 600.));
        for _ in 0..3 {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    assert!(!resolver.show(ctx));
                },
            );
        }
        let modal = ctx
            .memory(|m| m.area_rect(Id::new(("redgit_overlay", "Resolve conflicts"))))
            .unwrap();
        assert!(screen.contains_rect(modal), "{modal:?}");
    }
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn refuses_stale_files_and_preserves_index_bom_and_eols() {
        let dir = std::env::temp_dir().join(format!("redgit-conflict-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let temp = Scratch(dir);
        let root = &temp.0;
        let name = "x.txt";
        let path = root.join(name);
        let input = format!("\u{feff}{DIFF3}between\n{SIMPLE}after");
        let git = |args: &[&str]| {
            let mut cmd = Command::new(redgit::read_git_exe());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x08000000);
            }
            let out = cmd
                .current_dir(root)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", root.join("no-global"))
                .args(["-c", "core.autocrlf=false"])
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{args:?} {:?}: {}",
                out.status,
                String::from_utf8_lossy(&out.stderr)
            );
            out.stdout
        };
        git(&["init", "--template=", "-b", "main", "."]);
        fs::write(&path, &input).unwrap();
        git(&["add", "--", name]);
        let mut r = Resolver::open(root, name).unwrap();
        assert!(r.composed().is_err());
        r.chunks[0].result = "manual".to_owned();
        r.chunks[0].resolved = true;
        r.chunks[1].result = r.chunks[1].right.clone();
        r.chunks[1].resolved = true;
        assert!(r.save().is_err());
        r.confirming = true;
        fs::write(&path, "newer").unwrap();
        assert!(r.save().is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "newer");
        fs::write(&path, &input).unwrap();
        r.save().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "\u{feff}manual\r\nbetween\nright\nafter"
        );
        assert_eq!(git(&["show", ":x.txt"]), input.as_bytes());
        for name in [
            "../outside",
            ".git/index",
            "C:/escape",
            "./x.txt",
            r"a\b",
            "x:ads",
        ] {
            assert!(Resolver::open(root, name).is_err());
        }
        fs::write(&path, [0, 255, 12]).unwrap();
        assert!(Resolver::open(root, name).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&path, root.join("link")).unwrap();
            assert!(Resolver::open(root, "link").is_err());
        }
    }
}
