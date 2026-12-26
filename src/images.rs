//! Image comparison. Git reads, decoding, premultiplication and scaling happen
//! on a repository worker. Only the texture upload is deferred until display.
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, FontId, Layout, Rect, Sense, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};
use image::ImageReader;
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Component, Path},
    process::{Command, Stdio},
};

const MAX_BYTES: u64 = 24 * 1024 * 1024;
const MAX_PIXELS: u64 = 24_000_000;
const MAX_PREVIEW: u32 = 1536;

struct Source {
    pixels: Option<ColorImage>,
    texture: Option<TextureHandle>,
    width: u32,
    height: u32,
    bytes: usize,
}

impl Source {
    fn decode(bytes: Vec<u8>) -> Result<Self, String> {
        let reader = || {
            ImageReader::new(Cursor::new(&bytes))
                .with_guessed_format()
                .map_err(|e| e.to_string())
        };
        let (width, height) = reader()?.into_dimensions().map_err(|e| e.to_string())?;
        if width == 0
            || height == 0
            || u64::from(width) * u64::from(height) > MAX_PIXELS
            || width.max(height) > 16384
        {
            return Err("Image too large for an inline preview.".into());
        }
        let mut input = reader()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(128 * 1024 * 1024);
        input.limits(limits);
        let img = input.decode().map_err(|e| e.to_string())?;
        let thumb = if width.max(height) > MAX_PREVIEW {
            img.thumbnail(MAX_PREVIEW, MAX_PREVIEW)
        } else {
            img
        }
        .into_rgba8();
        let pixels = ColorImage::from_rgba_unmultiplied(
            [thumb.width() as usize, thumb.height() as usize],
            thumb.as_raw(),
        );
        Ok(Self {
            pixels: Some(pixels),
            texture: None,
            width,
            height,
            bytes: bytes.len(),
        })
    }

    fn dimensions(&self) -> String {
        let size = if self.bytes >= 1024 {
            format!("{:.1} KiB", self.bytes as f64 / 1024.)
        } else {
            format!("{} B", self.bytes)
        };
        format!("{} × {}  ·  {size}", self.width, self.height)
    }

    fn render(&mut self, p: &egui::Painter, area: Rect, checker: &TextureHandle) {
        if let Some(pixels) = self.pixels.take() {
            self.texture = Some(p.ctx().load_texture(
                "RedGit preview",
                pixels,
                TextureOptions::LINEAR,
            ));
        }
        if let Some(texture) = &self.texture {
            let original = vec2(self.width as f32, self.height as f32);
            let fit = (area.size() / original).min_elem().min(1.);
            let target = Rect::from_center_size(area.center(), original * fit);
            p.image(
                checker.id(),
                target,
                Rect::from_min_size(pos2(0., 0.), target.size() / 16.),
                Color32::WHITE,
            );
            p.image(
                texture.id(),
                target,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                Color32::WHITE,
            );
        }
    }
}

pub struct Images {
    path: String,
    before: Option<Source>,
    after: Option<Source>,
    wipe: bool,
    fraction: f32,
    checker: Option<TextureHandle>,
}

fn read_bytes(input: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("Image exceeds 24 MiB.".into());
    }
    Ok(bytes)
}

fn from_git(repo: &Path, spec: &str) -> Result<Option<Source>, String> {
    let mut cmd = Command::new(crate::read_git_exe());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .current_dir(repo)
        .args([
            "--no-pager",
            "--no-optional-locks",
            "cat-file",
            "blob",
            spec,
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let bytes = read_bytes(child.stdout.take().expect("piped git output"));
    if bytes.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let bytes = bytes?;
    if !status.success() {
        return Ok(None);
    }
    Source::decode(bytes).map(Some)
}

fn from_disk(repo: &Path, path: &str) -> Result<Option<Source>, String> {
    let path = repo.join(path);
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
        Ok(info) if !info.is_file() || info.len() > MAX_BYTES => {
            return Err("Not a previewable image.".into());
        }
        _ => {}
    };
    let real = path.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(repo.canonicalize().map_err(|e| e.to_string())?) {
        return Err("Image is outside this worktree.".into());
    }
    let data = read_bytes(File::open(real).map_err(|e| e.to_string())?)?;
    Source::decode(data).map(Some)
}

pub fn load(repo: &Path, mode: &str, sha: &str, path: &str, old: &str) -> Result<Images, String> {
    let old = if old.is_empty() { path } else { old };
    for p in [path, old] {
        if p.is_empty()
            || !Path::new(p)
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
        {
            return Err("Expected a relative image path.".into());
        }
    }
    let (before, after) = match mode {
        "unstaged" => (from_git(repo, &format!(":{path}"))?, from_disk(repo, path)?),
        "untracked" => (None, from_disk(repo, path)?),
        "staged" => (
            from_git(repo, &format!("HEAD:{old}"))?,
            from_git(repo, &format!(":{path}"))?,
        ),
        "history" | "stash" | "tree"
            if !sha.is_empty() && !sha.starts_with('-') && !sha.contains(':') =>
        {
            if let Some((a, b)) = sha.split_once("..") {
                if a.starts_with('-') || b.starts_with('-') {
                    return Err("Invalid comparison".into());
                }
                (
                    if mode == "tree" {
                        None
                    } else {
                        from_git(repo, &format!("{a}:{old}"))?
                    },
                    from_git(repo, &format!("{b}:{path}"))?,
                )
            } else {
                let before = if mode == "tree" {
                    None
                } else {
                    from_git(repo, &format!("{sha}^1:{old}"))?
                };
                let mut after = from_git(repo, &format!("{sha}:{path}"))?;
                if mode == "stash" && before.is_none() && after.is_none() {
                    after = from_git(repo, &format!("{sha}^3:{path}"))?;
                }
                (before, after)
            }
        }
        _ => return Err("Unknown image view.".into()),
    };
    if before.is_none() && after.is_none() {
        return Err("No image data available.".into());
    }
    Ok(Images {
        path: path.to_owned(),
        before,
        after,
        wipe: false,
        fraction: 0.5,
        checker: None,
    })
}

impl Images {
    pub fn show(&mut self, ui: &mut Ui) {
        let both = self.before.is_some() && self.after.is_some();
        let fg = ui.visuals().text_color();
        let bg = ui.visuals().faint_bg_color;
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        let accent = ui.visuals().selection.stroke.color;
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
        ui.painter().rect_filled(head, 0., bg);
        ui.painter().hline(head.x_range(), head.bottom(), line);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(head.shrink2(vec2(7., 0.)))
                .layout(Layout::right_to_left(Align::Center)),
            |ui| {
                if both {
                    ui.selectable_value(&mut self.wipe, true, "Wipe")
                        .on_hover_text("Drag the divider to compare");
                    ui.selectable_value(&mut self.wipe, false, "Split");
                }
                let title = ui.available_rect_before_wrap();
                ui.painter()
                    .with_clip_rect(title.intersect(ui.clip_rect()))
                    .text(
                        title.left_center(),
                        Align2::LEFT_CENTER,
                        &self.path,
                        FontId::proportional(12.),
                        fg,
                    );
            },
        );
        let (body, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if body.height() < 48. || body.width() < 64. {
            return;
        }
        let checker = self.checker.get_or_insert_with(|| {
            let colors = [Color32::from_gray(232), Color32::from_gray(205)];
            let tile = ColorImage::new([2, 2], vec![colors[0], colors[1], colors[1], colors[0]]);
            ui.ctx()
                .load_texture("Transparency grid", tile, TextureOptions::NEAREST_REPEAT)
        });
        if self.wipe {
            if (response.clicked() || response.dragged())
                && let Some(pos) = response.interact_pointer_pos()
            {
                self.fraction = ((pos.x - body.left()) / body.width()).clamp(0., 1.);
            }
            response.on_hover_and_drag_cursor(egui::CursorIcon::ResizeHorizontal);
        }
        let x = body.left() + body.width() * if self.wipe { self.fraction } else { 0.5 };
        for (right, label, item) in [
            (false, "Before", &mut self.before),
            (true, "After", &mut self.after),
        ] {
            if let Some(image) = item {
                let mut pane = body;
                if both {
                    if right {
                        pane.min.x = body.center().x;
                    } else {
                        pane.max.x = body.center().x;
                    }
                }
                let p = ui.painter();
                let title = if both {
                    format!("{label}    {}", image.dimensions())
                } else {
                    image.dimensions()
                };
                p.with_clip_rect(pane.intersect(ui.clip_rect())).text(
                    pane.center_top() + vec2(0., 12.),
                    Align2::CENTER_CENTER,
                    title,
                    FontId::proportional(12.),
                    fg,
                );
                let mut canvas = if self.wipe { body } else { pane };
                canvas.min.y += 23.;
                let mut clip = canvas;
                if self.wipe {
                    if right {
                        clip.min.x = x;
                    } else {
                        clip.max.x = x;
                    }
                }
                image.render(
                    &p.with_clip_rect(clip.intersect(ui.clip_rect())),
                    canvas.shrink(8.),
                    checker,
                );
            }
        }
        if both {
            if self.wipe {
                ui.painter()
                    .vline(x, body.top() + 23.0..=body.bottom(), (2., accent));
                ui.painter()
                    .circle_filled(pos2(x, body.center().y), 5., accent);
            } else {
                ui.painter().vline(x, body.y_range(), line);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn preview_reads_original_index_and_disk_separately() {
        let dir = std::env::temp_dir().join(format!("redgit-images-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let sandbox = Scratch(dir);
        let repo = &sandbox.0;
        let path = "test image.png";
        let git = |args: &[&str]| {
            let status = Command::new(crate::read_git_exe())
                .current_dir(repo)
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "core.hooksPath=.git/no-hooks",
                ])
                .args(args)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", repo.join("isolated-config"))
                .output()
                .unwrap();
            assert!(
                status.status.success(),
                "{}",
                String::from_utf8_lossy(&status.stderr)
            );
        };
        let write = |size: u32| {
            image::RgbaImage::new(size, 4)
                .save(repo.join(path))
                .unwrap()
        };
        git(&["init", "--template=", "-b", "main", "."]);
        write(8);
        let untracked = load(repo, "untracked", "", path, "").unwrap();
        assert_eq!(untracked.after.unwrap().width, 8);
        git(&["add", "--", path]);
        git(&["commit", "-m", "original"]);
        write(12);
        git(&["add", "--", path]);
        write(16);
        let staged = load(repo, "staged", "", path, "").unwrap();
        assert_eq!(staged.before.unwrap().width, 8);
        assert_eq!(staged.after.unwrap().width, 12);
        let working = load(repo, "unstaged", "", path, "").unwrap();
        assert_eq!(working.before.unwrap().width, 12);
        assert_eq!(working.after.unwrap().width, 16);
        git(&["commit", "-m", "second"]);
        let mut history = load(repo, "history", "HEAD", path, "").unwrap();
        assert_eq!(history.before.as_ref().unwrap().width, 8);
        assert_eq!(history.after.as_ref().unwrap().width, 12);
        let ctx = egui::Context::default();
        for wipe in [false, true] {
            history.wipe = wipe;
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(620., 320.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| history.show(ui));
                },
            );
            assert!(!output.shapes.is_empty());
        }
        assert!(history.before.unwrap().pixels.is_none());
        assert!(load(repo, "untracked", "", "../outside.png", "").is_err());
    }

    #[test]
    fn rejects_bad_data_and_downsizes_large_inputs() {
        assert!(Source::decode(b"not an image".to_vec()).is_err());
        let mut bytes = Cursor::new(Vec::new());
        image::RgbaImage::new(1800, 20)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let source = Source::decode(bytes.into_inner()).unwrap();
        assert_eq!(source.width, 1800);
        assert_eq!(source.pixels.unwrap().size[0], MAX_PREVIEW as usize);
    }
}
