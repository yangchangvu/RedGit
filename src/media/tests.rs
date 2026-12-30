use super::*;
use image::{Frame, Rgba, RgbaImage, codecs::gif::GifEncoder};

#[test]
fn animated_gif_holds_first_frame_until_play_and_stops_on_close() {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        for red in [16, 240] {
            encoder
                .encode_frame(Frame::new(RgbaImage::from_pixel(
                    4,
                    3,
                    Rgba([red, 0, 0, 255]),
                )))
                .unwrap();
        }
    }
    let (tx, rx) = mpsc::channel();
    let status = Arc::new(Mutex::new(Status::default()));
    let worker = Worker {
        ctx: egui::Context::default(),
        status: status.clone(),
        control: rx,
    };
    let playback = std::thread::spawn(move || worker.gif(bytes, false));
    let start = Instant::now();
    let wait = |red| loop {
        if status
            .lock()
            .unwrap()
            .frame
            .as_ref()
            .is_some_and(|image| image.pixels[0].r() == red)
        {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    };
    wait(16);
    assert!(!status.lock().unwrap().playing);
    tx.send(Control::Play(true)).unwrap();
    wait(240);
    drop(tx);
    playback.join().unwrap().unwrap();
}

#[test]
fn git_media_tracks_immutable_blobs_and_worktree_independently() {
    let repo = std::env::temp_dir().join(format!("redgit-media-{}", std::process::id()));
    std::fs::create_dir(&repo).unwrap();
    let file = "a clip.MP4";
    let git = |args: &[&str]| {
        let output = std::process::Command::new(crate::read_git_exe())
            .current_dir(&repo)
            .env("GIT_CONFIG_GLOBAL", repo.join("none"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.hooksPath=.git/no-hooks",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
    };
    git(&["init", "--template=", "."]);
    for bytes in [b"original", b"modified"] {
        std::fs::write(repo.join(file), bytes).unwrap();
        git(&["add", "--", file]);
        git(&["commit", "-m", "test"]);
    }
    std::fs::write(repo.join(file), b"index").unwrap();
    git(&["add", "--", file]);
    std::fs::write(repo.join(file), b"disk").unwrap();
    let owner = Arc::new(Mutex::new(Status::default()));
    for (mode, expected) in [
        ("history", ["original", "modified"]),
        ("staged", ["modified", "index"]),
        ("unstaged", ["index", "disk"]),
    ] {
        let media = Media::load(&repo, mode, "HEAD", file, "").unwrap();
        assert!(media.player.is_none());
        for (clip, bytes) in media.clips.iter().zip(expected) {
            assert_eq!(
                clip.as_ref().unwrap().read(&owner.clone()).unwrap(),
                bytes.as_bytes()
            );
        }
    }
    assert!(Media::load(&repo, "untracked", "", "../outside.mp4", "").is_err());
    std::fs::remove_dir_all(repo).unwrap();
}
