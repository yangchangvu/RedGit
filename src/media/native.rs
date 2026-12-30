//! Windows decodes local bytes only. Keep WinRT and all frame copies off the UI thread.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::{DirectX::DirectXPixelFormat, Imaging::BitmapPixelFormat},
    Media::{
        Core::MediaSource,
        Playback::{MediaPlaybackState, MediaPlayer},
        VideoFrame,
    },
    Storage::Streams::{Buffer, DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{HSTRING, Result as WinResult},
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
struct Session(MediaPlayer);
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.Pause();
        let _ = self.0.Close();
    }
}

struct Frames {
    gpu: VideoFrame,
    cpu: VideoFrame,
    buffer: Buffer,
    pixels: Vec<u8>,
    size: [usize; 2],
}
impl Frames {
    fn new(w: u32, h: u32) -> WinResult<Self> {
        let scale = (800. / w.max(h) as f64).min(1.);
        let w = ((w as f64 * scale) as i32 & !1).max(2);
        let h = ((h as f64 * scale) as i32 & !1).max(2);
        let len = (w * h * 4) as usize;
        Ok(Self {
            gpu: VideoFrame::CreateAsDirect3D11SurfaceBacked(
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                w,
                h,
            )?,
            cpu: VideoFrame::Create(BitmapPixelFormat::Bgra8, w, h)?,
            buffer: Buffer::Create(len as u32)?,
            pixels: vec![0; len],
            size: [w as usize, h as usize],
        })
    }
    fn read(&mut self, player: &MediaPlayer) -> WinResult<ColorImage> {
        player.CopyFrameToVideoSurface(&self.gpu.Direct3DSurface()?)?;
        self.gpu.CopyToAsync(&self.cpu)?.get()?;
        self.cpu.SoftwareBitmap()?.CopyToBuffer(&self.buffer)?;
        DataReader::FromBuffer(&self.buffer)?.ReadBytes(&mut self.pixels)?;
        let pixels = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| egui::Color32::from_rgb(p[2], p[1], p[0]))
            .collect();
        Ok(ColorImage::new(self.size, pixels))
    }
}

pub(super) fn play(
    worker: &Worker,
    bytes: Vec<u8>,
    mime: &str,
    video: bool,
    play: bool,
    muted: bool,
) -> Result<(), String> {
    run(worker, bytes, mime, video, play, muted)
        .map_err(|e| format!("Windows could not preview this format ({:#X}).", e.code().0))
}
fn run(
    worker: &Worker,
    bytes: Vec<u8>,
    mime: &str,
    video: bool,
    play: bool,
    muted: bool,
) -> WinResult<()> {
    thread_local! {
        static APARTMENT: WinResult<Apartment> =
            unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map(|()| Apartment);
    }
    APARTMENT.with(|result| result.as_ref().map(|_| ()).map_err(Clone::clone))?;
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    for chunk in bytes.chunks(1024 * 1024) {
        if Arc::strong_count(&worker.status) == 1 {
            return Ok(());
        }
        writer.WriteBytes(chunk)?;
        writer.StoreAsync()?.get()?;
    }
    writer.DetachStream()?;
    drop(bytes);
    stream.Seek(0)?;
    let source = MediaSource::CreateFromStream(&stream, &HSTRING::from(mime))?;
    let session = Session(MediaPlayer::new()?);
    let player = &session.0;
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetAutoPlay(false)?;
    player.SetIsMuted(muted)?;
    let failed = Arc::new(AtomicBool::new(false));
    let error = failed.clone();
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        error.store(true, Ordering::Release);
        Ok(())
    }))?;
    let dirty = Arc::new(AtomicBool::new(false));
    if video {
        player.SetIsVideoFrameServerEnabled(true)?;
        let next = dirty.clone();
        player.VideoFrameAvailable(&TypedEventHandler::new(move |_, _| {
            next.store(true, Ordering::Release);
            Ok(())
        }))?;
    }
    let ended = Arc::new(AtomicBool::new(false));
    let done = ended.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        done.store(true, Ordering::Release);
        Ok(())
    }))?;
    player.SetSource(&source)?;
    let playback = player.PlaybackSession()?;
    let opened = Instant::now();
    let mut requested = play;
    let mut ready = false;
    let mut frames = None;
    let mut last = Duration::ZERO;
    const TICKS: f64 = 10_000_000.;
    loop {
        if failed.load(Ordering::Acquire) || (!ready && opened.elapsed() > Duration::from_secs(10))
        {
            worker.update(|s| {
                s.error = Some(
                    "Cannot play this file. Check the file and installed Windows codecs.".into(),
                )
            });
            break;
        }
        if Arc::strong_count(&worker.status) == 1 {
            break;
        }
        let duration = if ready {
            0.
        } else {
            playback.NaturalDuration()?.Duration as f64 / TICKS
        };
        if duration > 0.
            && matches!(
                playback.PlaybackState()?,
                MediaPlaybackState::Paused | MediaPlaybackState::Playing
            )
        {
            if video {
                let (w, h) = (
                    playback.NaturalVideoWidth()?,
                    playback.NaturalVideoHeight()?,
                );
                if w > 0 && h > 0 {
                    frames = Some(Frames::new(w, h)?);
                }
            }
            ready = true;
            if requested {
                player.Play()?
            }
            worker.update(|s| {
                s.ready = true;
                s.duration = duration;
                s.playing = requested;
            });
        }
        if ended.swap(false, Ordering::AcqRel) {
            requested = false;
            player.Pause()?;
            playback.SetPosition(TimeSpan { Duration: 0 })?;
            worker.update(|s| {
                s.playing = false;
                s.seconds = 0.;
            });
        }
        let image = if let Some(f) = &mut frames
            && dirty.swap(false, Ordering::AcqRel)
        {
            Some(f.read(player)?)
        } else {
            None
        };
        if ready
            && (image.is_some()
                || requested && opened.elapsed() - last >= Duration::from_millis(100))
        {
            last = opened.elapsed();
            let pos = playback.Position()?.Duration as f64 / TICKS;
            worker.update(|s| {
                s.seconds = pos;
                if image.is_some() {
                    s.frame = image
                }
            });
        }
        let delay = if !ready || requested && video {
            32
        } else {
            100
        };
        match worker.control.recv_timeout(Duration::from_millis(delay)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Control::Mute(m)) => player.SetIsMuted(m)?,
            Ok(Control::Seek(t)) => {
                playback.SetPosition(TimeSpan {
                    Duration: (t * TICKS) as i64,
                })?;
                worker.update(|s| s.seconds = t)
            }
            Ok(Control::Play(on)) => {
                requested = on;
                if ready {
                    if on {
                        player.Play()?
                    } else {
                        player.Pause()?
                    }
                    worker.update(|s| s.playing = on);
                }
            }
        }
    }
    Ok(())
}
