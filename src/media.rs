//! Preview only the selected side of a media change. Nothing is extracted to disk.
//! Git lookups run on the repository pool. A player owns one bounded frame slot.
use crate::images::{git_reader, versions, worktree_file};
use eframe::egui::{self, ColorImage, TextureHandle};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
#[cfg(windows)]
mod native;
#[cfg(test)]
mod tests;
mod view;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gif,
    Video,
    Audio,
}
fn format(path: &str) -> Option<(Kind, &'static str)> {
    use Kind::*;
    Some(
        match path.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
            "gif" => (Gif, "image/gif"),
            "mp4" | "m4v" => (Video, "video/mp4"),
            "mov" => (Video, "video/quicktime"),
            "webm" => (Video, "video/webm"),
            "wmv" => (Video, "video/x-ms-wmv"),
            "mp3" => (Audio, "audio/mpeg"),
            "wav" => (Audio, "audio/wav"),
            "flac" => (Audio, "audio/flac"),
            "m4a" => (Audio, "audio/mp4"),
            "ogg" | "opus" => (Audio, "audio/ogg"),
            "aac" => (Audio, "audio/aac"),
            _ => return None,
        },
    )
}

pub fn is_media(path: &str) -> bool {
    format(path).is_some()
}
pub fn is_image(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "jpeg" | "jpg" | "ico" | "png" | "bmp" | "webp"
        )
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Source {
    Blob(PathBuf, String),
    Disk(PathBuf, String, Option<std::time::SystemTime>),
}
#[derive(Clone, Debug, PartialEq)]
struct Clip {
    source: Source,
    size: u64,
}
impl Clip {
    fn git(repo: &Path, spec: &str) -> Result<Option<Self>, String> {
        if spec.contains(['\n', '\r']) {
            return Err("Unsupported media path.".into());
        }
        let mut child = git_reader(repo)
            .arg("--batch-check")
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let written = writeln!(child.stdin.take().unwrap(), "{spec}");
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        written.map_err(|e| e.to_string())?;
        let line = String::from_utf8_lossy(&output.stdout);
        let mut parts = line.split_ascii_whitespace();
        if let (Some(hash), Some("blob"), Some(len)) = (parts.next(), parts.next(), parts.next())
            && output.status.success()
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && let Ok(size) = len.parse()
        {
            return Ok(Some(Self {
                source: Source::Blob(repo.into(), hash.into()),
                size,
            }));
        }
        Ok(None)
    }
    fn disk(repo: &Path, path: &str) -> Result<Option<Self>, String> {
        Ok(worktree_file(repo, path)?.map(|(_, stat)| Self {
            source: Source::Disk(repo.into(), path.into(), stat.modified().ok()),
            size: stat.len(),
        }))
    }
    fn read(&self, owner: &Arc<Mutex<Status>>) -> Result<Vec<u8>, String> {
        if self.size > 64 * 1024 * 1024 {
            return Err("Media too large for preview.".into());
        }
        let mut bytes = Vec::with_capacity(self.size as usize);
        let mut read = |file: &mut dyn Read| -> Result<(), String> {
            let mut buf = [0; 65536];
            while Arc::strong_count(owner) > 1 {
                let count = file.read(&mut buf).map_err(|e| e.to_string())?;
                if count == 0 && bytes.len() as u64 == self.size {
                    return Ok(());
                }
                if count == 0 || (bytes.len() + count) as u64 > self.size {
                    return Err("File changed. Select it again.".into());
                }
                bytes.extend_from_slice(&buf[..count]);
            }
            Err("Preview cancelled.".into())
        };
        match &self.source {
            Source::Blob(repo, id) => {
                let mut child = git_reader(repo)
                    .args(["blob", id])
                    .spawn()
                    .map_err(|e| e.to_string())?;
                let result = read(&mut child.stdout.take().unwrap());
                if result.is_err() {
                    let _ = child.kill();
                }
                let status = child.wait().map_err(|e| e.to_string())?;
                result?;
                if !status.success() {
                    return Err("Cannot read this Git object.".into());
                }
            }
            Source::Disk(repo, path, _) => {
                let (path, _) = worktree_file(repo, path)?.ok_or("File no longer exists.")?;
                read(&mut std::fs::File::open(path).map_err(|e| e.to_string())?)?;
            }
        }
        if bytes.starts_with(b"version https://git-lfs.github.com/spec/v1") {
            return Err("Git LFS pointer only. The media is not in this Git blob.".into());
        }
        Ok(bytes)
    }
}
#[derive(Default)]
struct Status {
    frame: Option<ColorImage>,
    ready: bool,
    playing: bool,
    seconds: f64,
    duration: f64,
    error: Option<String>,
}
enum Control {
    Play(bool),
    Seek(f64),
    Mute(bool),
}
struct Player {
    status: Arc<Mutex<Status>>,
    control: Sender<Control>,
}
struct Worker {
    status: Arc<Mutex<Status>>,
    control: Receiver<Control>,
    ctx: egui::Context,
}
impl Worker {
    fn update(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.status.lock().unwrap());
        self.ctx.request_repaint();
    }
    fn gif(&self, bytes: Vec<u8>, mut playing: bool) -> Result<(), String> {
        use image::{AnimationDecoder, ImageDecoder, codecs::gif::GifDecoder};
        loop {
            let mut decoder =
                GifDecoder::new(std::io::Cursor::new(&bytes)).map_err(|e| e.to_string())?;
            let (w, h) = decoder.dimensions();
            if w as u64 * h as u64 > 4_000_000 || w.max(h) > 4096 {
                return Err("GIF too large for animation.".into());
            }
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(64 * 1024 * 1024);
            decoder.set_limits(limits).map_err(|e| e.to_string())?;
            let mut count = 0;
            for frame in decoder.into_frames() {
                let frame = frame.map_err(|e| e.to_string())?;
                count += 1;
                let (num, den) = frame.delay().numer_denom_ms();
                let delay = Duration::from_millis((num / den).max(33) as u64);
                let pixels = ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    frame.buffer().as_raw(),
                );
                self.update(|s| {
                    s.ready = true;
                    s.frame = Some(pixels);
                    s.playing = playing
                });
                loop {
                    match self.control.recv_timeout(if playing {
                        delay
                    } else {
                        Duration::from_secs(60)
                    }) {
                        Ok(Control::Play(value)) => {
                            playing = value;
                            self.update(|s| s.playing = value);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                        Err(mpsc::RecvTimeoutError::Timeout) if playing => break,
                        _ => {}
                    }
                }
            }
            if count == 0 {
                return Err("Empty GIF.".into());
            }
            if count == 1 {
                self.update(|s| {
                    s.playing = false;
                    s.duration = -1.
                });
                return Ok(());
            }
        }
    }
}
// windows-rs caches WinRT activation factories. Keep the apartment alive
// across previews and run at most one decoder, even during rapid navigation.
type Job = Box<dyn FnOnce() + Send>;
fn submit(job: Job) -> Result<(), String> {
    static QUEUE: std::sync::OnceLock<Result<Sender<Job>, String>> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("media-preview".into())
            .spawn(move || {
                for job in rx {
                    job()
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(tx)
    });
    queue
        .as_ref()
        .map_err(Clone::clone)?
        .send(job)
        .map_err(|_| "Media worker unavailable.".into())
}

pub struct Media {
    path: String,
    kind: Kind,
    mime: &'static str,
    clips: [Option<Clip>; 2],
    side: usize,
    player: Option<Player>,
    texture: Option<TextureHandle>,
    opened: Instant,
    muted: bool,
}
impl Media {
    pub fn load(repo: &Path, mode: &str, sha: &str, path: &str, old: &str) -> Result<Self, String> {
        let (kind, mime) = format(path).ok_or("Unsupported format")?;
        let (before, after) = versions(repo, mode, sha, path, old, Clip::git, Clip::disk)?;
        let side = usize::from(after.is_some());
        Ok(Self {
            path: path.into(),
            kind,
            mime,
            clips: [before, after],
            side,
            player: None,
            texture: None,
            opened: Instant::now(),
            muted: false,
        })
    }
    pub fn unchanged(&self, other: &Self) -> bool {
        self.path == other.path && self.clips == other.clips
    }
    pub fn stop(&mut self) {
        if self.player.take().is_none() {
            return;
        }
        self.texture = None;
        self.opened = Instant::now();
    }
    fn start(&mut self, ctx: egui::Context, play: bool) {
        let clip = self.clips[self.side].clone().unwrap();
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let worker = Worker {
            ctx,
            status: status.clone(),
            control: rx,
        };
        self.player = Some(Player {
            status: status.clone(),
            control: tx,
        });
        let (kind, mime, muted) = (self.kind, self.mime, self.muted);
        if let Err(e) = submit(Box::new(move || {
            if Arc::strong_count(&worker.status) == 1 {
                return;
            }
            let result = clip.read(&worker.status).and_then(|bytes| {
                if kind == Kind::Gif {
                    return worker.gif(bytes, play);
                }
                #[cfg(windows)]
                {
                    native::play(&worker, bytes, mime, kind == Kind::Video, play, muted)
                }
                #[cfg(not(windows))]
                {
                    let _ = (mime, muted);
                    Err("Playback requires Windows.".into())
                }
            });
            if let Err(e) = result {
                worker.update(|s| s.error = Some(e))
            }
        })) {
            status.lock().unwrap().error = Some(e.to_string());
        }
    }
}
