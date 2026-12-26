//! Manual, opt-in GitHub Releases checks. No repository paths or credentials leave RedGit.
use super::*;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, process::Command, sync::mpsc, thread};

const API: &str = "https://api.github.com/repos/yangchangvu/RedGit/releases/latest";
const RELEASES: &str = "https://github.com/yangchangvu/RedGit/releases";
const MSI: &str = "RedGit-Rust-Setup-x64.msi";
const ZIP: &str = "RedGit-Rust-win-x64.zip";
const LIMIT: usize = 64 * 1024 * 1024;
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize, Clone)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: usize,
    digest: Option<String>,
    state: String,
}
#[derive(Clone)]
pub(super) struct Offer {
    version: String,
    asset: Asset,
}

fn version(v: &str) -> Option<[u32; 3]> {
    let mut pieces = v.split('.');
    let mut numbers = [0; 3];
    for num in &mut numbers {
        let s = pieces.next()?;
        if s.is_empty()
            || !s.bytes().all(|c| c.is_ascii_digit())
            || s.len() > 1 && s.starts_with('0')
        {
            return None;
        }
        *num = s.parse().ok()?;
    }
    pieces.next().is_none().then_some(numbers)
}

fn inspect(json: &[u8], current: &str, filename: &str) -> Result<Option<Offer>, String> {
    let release: Release =
        serde_json::from_slice(json).map_err(|_| "Invalid release information from GitHub.")?;
    let tag = &release.tag_name;
    if release.prerelease || release.draft {
        return Err("This is not a published stable release.".into());
    }
    let v = tag.strip_prefix('v').ok_or("Missing release version.")?;
    let newer = version(v).ok_or("Invalid release version.")?;
    let url = format!("{RELEASES}/download/{tag}/{filename}");
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == filename && a.browser_download_url == url && a.state == "uploaded")
        .ok_or("The latest release has no matching RedGit package.")?;
    if !(1..=LIMIT).contains(&asset.size)
        || !asset
            .digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .is_some_and(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("The GitHub asset has no valid size or SHA-256 digest.".into());
    }
    if newer <= version(current).ok_or("Invalid local version.")? {
        return Ok(None);
    }
    Ok(Some(Offer {
        version: v.to_string(),
        asset,
    }))
}

fn system(exe: &str) -> Result<PathBuf, String> {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Windows system directory unavailable.")?;
    Ok(root.join("System32").join(exe))
}

fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(system("curl.exe")?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .args([
            "-q",
            "--fail",
            "--silent",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "90",
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            concat!("RedGit/", env!("CARGO_PKG_VERSION")),
            "--url",
            url,
        ])
        .output()
        .map_err(|_| "Windows curl.exe is unavailable. Open GitHub Releases instead.")?;
    if !output.status.success() || output.stdout.len() > limit {
        return Err("GitHub did not return a valid download. Retry later or open Releases.".into());
    }
    Ok(output.stdout)
}

fn verify(a: &Asset, bytes: &[u8]) -> Result<(), String> {
    let hash = format!("sha256:{:x}", Sha256::digest(bytes));
    if a.size != bytes.len()
        || !a
            .digest
            .as_ref()
            .is_some_and(|d| d.eq_ignore_ascii_case(&hash))
    {
        Err("Update verification failed. No installation was started.".into())
    } else {
        Ok(())
    }
}
fn update_paths(local_app_data: &Path, version: &str, stamp: u128) -> (PathBuf, PathBuf) {
    let base = local_app_data.join("RedGit Rust").join("Updates");
    let file = base.join(format!("RedGit-{version}-{stamp}.msi"));
    (base, file)
}

fn ps_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "''"))
}

fn updater_script(pid: u32, msi: &Path, app: &Path, self_script: &Path) -> String {
    format!(
        concat!(
            "$ErrorActionPreference = 'SilentlyContinue'\r\n",
            "try {{ Wait-Process -Id {pid} -Timeout 15 -ErrorAction SilentlyContinue }} catch {{}}\r\n",
            "Start-Sleep -Milliseconds 350\r\n",
            "$msi = {msi}\r\n",
            "$app = {app}\r\n",
            "$p = Start-Process -FilePath \"$env:SystemRoot\\System32\\msiexec.exe\" ",
            "-ArgumentList \"/i `\"$msi`\" /qb! /norestart\" -Wait -PassThru\r\n",
            "if ($p -and ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010)) {{\r\n",
            "    if (Test-Path -LiteralPath $app) {{ Start-Process -FilePath $app }}\r\n",
            "    Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue\r\n",
            "}}\r\n",
            "Remove-Item -LiteralPath {self_script} -Force -ErrorAction SilentlyContinue\r\n",
        ),
        pid = pid,
        msi = ps_quote(msi),
        app = ps_quote(app),
        self_script = ps_quote(self_script),
    )
}

fn cleanup_stale_updates(base: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(base) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == keep {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("msi" | "ps1")) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
const UPDATER_CREATION_FLAGS: u32 = 0x08000000 | 0x00000200; // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP

fn install(offer: &Offer) -> Result<(), String> {
    if offer.asset.name != MSI || !installed() {
        return Err("Use the portable package for this installation.".into());
    }
    let bytes = fetch(&offer.asset.browser_download_url, offer.asset.size)?;
    verify(&offer.asset, &bytes)?;
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Cannot find LocalAppData.")?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let (base, file) = update_paths(&local_app_data, &offer.version, stamp);
    fs::create_dir_all(&base).map_err(|e| e.to_string())?;
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .map_err(|e| e.to_string())?;
    out.write_all(&bytes)
        .and_then(|_| out.sync_all())
        .map_err(|e| e.to_string())?;
    drop(out);
    verify(&offer.asset, &fs::read(&file).map_err(|e| e.to_string())?)?;
    cleanup_stale_updates(&base, &file);
    let app_exe = local_app_data
        .join("Programs")
        .join("RedGit Rust")
        .join("RedGit.exe");
    let script_path = base.join(format!("apply-{}-{stamp}.ps1", offer.version));
    let script = updater_script(std::process::id(), &file, &app_exe, &script_path);
    fs::write(&script_path, script.as_bytes()).map_err(|e| e.to_string())?;
    let powershell = system("WindowsPowerShell\\v1.0\\powershell.exe")?;
    let mut cmd = Command::new(powershell);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Never combine CREATE_NO_WINDOW with DETACHED_PROCESS: powershell.exe exits without running the script.
        cmd.creation_flags(UPDATER_CREATION_FLAGS);
    }
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ])
    .arg(&script_path)
    .current_dir(&base)
    .spawn()
    .map_err(|e| e.to_string())?;
    Ok(())
}
fn installed() -> bool {
    let Some(dir) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else {
        return false;
    };
    let expected = dir.join("Programs").join("RedGit Rust").join("RedGit.exe");
    let Ok(path) = std::env::current_exe() else {
        return false;
    };
    let (Ok(actual), Ok(target)) = (path.canonicalize(), expected.canonicalize()) else {
        return false;
    };
    actual
        .to_string_lossy()
        .eq_ignore_ascii_case(&target.to_string_lossy())
        && !path.with_file_name("data").is_dir()
}

#[derive(Default)]
pub(super) enum Updater {
    #[default]
    Idle,
    Pending(mpsc::Receiver<Self>, bool),
    Latest,
    Available(Offer),
    Started,
    Failed(String),
}

impl Updater {
    fn background(
        &mut self,
        ctx: &Context,
        downloading: bool,
        task: impl FnOnce() -> Result<Self, String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        *self = Self::Pending(rx, downloading);
        thread::spawn(move || {
            let _ = tx.send(task().unwrap_or_else(Self::Failed));
            ctx.request_repaint();
        });
    }
    pub(super) fn check(&mut self, ctx: &Context) {
        if matches!(self, Self::Pending(..)) {
            return;
        }
        self.background(ctx, false, || {
            let bytes = fetch(API, 2 * 1024 * 1024)?;
            Ok(
                match inspect(&bytes, VERSION, if installed() { MSI } else { ZIP })? {
                    Some(o) => Self::Available(o),
                    None => Self::Latest,
                },
            )
        })
    }
    pub(super) fn pending(&self) -> bool {
        matches!(self, Self::Pending(..))
    }
    pub(super) fn installing(&self) -> bool {
        matches!(self, Self::Pending(_, true))
    }
    pub(super) fn show(&mut self, ui: &mut Ui, busy: bool, drafts: bool) -> bool {
        if let Self::Pending(rx, _) = self {
            match rx.try_recv() {
                Ok(state) => *self = state,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Failed("Update check interrupted.".into())
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        ui.strong(format!("RedGit  {VERSION}"));
        ui.add_space(4.);
        match self {
            Self::Pending(_, installing) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(if *installing {
                        "Downloading and verifying the installer…"
                    } else {
                        "Checking GitHub Releases…"
                    });
                });
            }
            Self::Available(offer) => {
                ui.label(format!("Version {} is available.", offer.version));
                if offer.asset.name == MSI {
                    ui.label("RedGit verifies the MSI, closes cleanly, upgrades in place, and reopens automatically.");
                    if busy {
                        ui.label("Wait for running Git operations to finish.");
                    }
                    if drafts {
                        ui.label("Save your commit drafts before installing.");
                    }
                    ui.add_space(4.);
                    let btn = Button::new(
                        RichText::new("Download, close and install")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(rgb(0x1566c0))
                    .stroke(Stroke::NONE)
                    .corner_radius(6)
                    .min_size(vec2(198., 30.));
                    if ui
                        .add_enabled(!busy && !drafts, btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        let next = offer.clone();
                        self.background(ui.ctx(), true, move || {
                            install(&next).map(|_| Self::Started)
                        });
                    }
                } else {
                    ui.label("Extract the ZIP to a new folder and keep your existing data folder.");
                    ui.hyperlink_to("Download portable ZIP", &offer.asset.browser_download_url);
                }
            }
            Self::Latest => {
                ui.label("You have the latest stable version.");
            }
            Self::Failed(s) => {
                ui.colored_label(ui.visuals().error_fg_color, s.as_str());
                if ui
                    .button("Retry")
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    self.check(ui.ctx())
                }
            }
            Self::Started => {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                return true;
            }
            Self::Idle => self.check(ui.ctx()),
        }
        ui.add_space(6.);
        ui.hyperlink_to("Open GitHub Releases", RELEASES);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> serde_json::Value {
        serde_json::json!({"tag_name":"v0.10.0","prerelease":false,"draft":false,"assets":[{"name":MSI,"state":"uploaded","size":3,
            "browser_download_url":format!("{RELEASES}/download/v0.10.0/{MSI}"),"digest":format!("sha256:{:x}",Sha256::digest(b"msi"))}]})
    }
    #[test]
    fn only_trusted_newer_stable_assets() {
        let mut s = sample();
        let read = |v: &serde_json::Value, ver: &str| inspect(v.to_string().as_bytes(), ver, MSI);
        assert!(read(&s, "0.9.9").unwrap().is_some());
        assert!(read(&s, "0.10.0").unwrap().is_none());
        assert!(read(&s, "1.0.0").unwrap().is_none());
        for bad in ["0.2", "1.0.0-alpha", "01.2.3", "-1.2.3", "1.0.0.0"] {
            assert!(version(bad).is_none())
        }
        s["draft"] = true.into();
        assert!(read(&s, "0.9.0").is_err());
        s["draft"] = false.into();
        s["prerelease"] = true.into();
        assert!(read(&s, "0.9.0").is_err());
        s["prerelease"] = false.into();
        s["assets"][0]["browser_download_url"] = "https://example.org/test.msi".into();
        assert!(read(&s, "0.9.0").is_err());
    }
    #[test]
    fn corrupted_download_cannot_be_installed() {
        let asset = inspect(sample().to_string().as_bytes(), "0.2.0", MSI)
            .unwrap()
            .unwrap()
            .asset;
        assert!(verify(&asset, b"msi").is_ok());
        assert!(verify(&asset, b"bad").is_err());
        assert!(verify(&asset, b"msi!").is_err());
    }
    #[test]
    fn msi_update_path_uses_native_separators() {
        let (base, file) = update_paths(Path::new(r"C:\Users\Test\AppData\Local"), "0.2.4", 42);
        #[cfg(windows)]
        {
            assert!(!base.to_string_lossy().contains('/'));
            assert!(!file.to_string_lossy().contains('/'));
        }
        assert_eq!(
            file.file_name().and_then(|n| n.to_str()),
            Some("RedGit-0.2.4-42.msi")
        );
    }
    #[test]
    fn updater_script_waits_upgrades_and_relaunches() {
        let msi = Path::new(r"C:\Users\O'Test\AppData\Local\RedGit Rust\Updates\RedGit-0.2.4-1.msi");
        let app = Path::new(r"C:\Users\O'Test\AppData\Local\Programs\RedGit Rust\RedGit.exe");
        let helper = Path::new(r"C:\Users\O'Test\AppData\Local\RedGit Rust\Updates\apply.ps1");
        let script = updater_script(1234, msi, app, helper);
        assert!(script.contains("Wait-Process -Id 1234"));
        assert!(script.contains("/qb! /norestart"));
        assert!(script.contains("O''Test"));
        assert!(script.contains("Start-Process -FilePath $app"));
    }
    #[cfg(windows)]
    #[test]
    fn updater_creation_flags_actually_run_powershell() {
        use std::os::windows::process::CommandExt;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("redgit-ps-test-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("ok.txt");
        let script = dir.join("run.ps1");
        fs::write(&script, format!("Set-Content -LiteralPath {} -Value 'ok'", ps_quote(&marker))).unwrap();
        let ps = system("WindowsPowerShell\\v1.0\\powershell.exe").unwrap();
        let status = Command::new(ps)
            .creation_flags(UPDATER_CREATION_FLAGS)
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(marker.is_file(), "PowerShell helper did not execute with UPDATER_CREATION_FLAGS");
        let _ = fs::remove_dir_all(&dir);
    }
}
