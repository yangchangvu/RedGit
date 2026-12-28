use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) fn key(p: &Path) -> String {
    let raw = p.to_string_lossy();
    if cfg!(windows) {
        raw.trim_start_matches(r"\\?\")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    } else {
        raw.trim_end_matches('/').into()
    }
}

fn linked(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions, cloud placeholders and symlinks must not expand a scan.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

pub(super) fn roots(custom: &[PathBuf], recent: &[PathBuf]) -> Vec<(PathBuf, u8)> {
    let mut folders: Vec<_> = custom.iter().cloned().map(|p| (p, 5)).collect();
    folders.extend(
        recent
            .iter()
            .filter(|path| {
                path.is_absolute()
                    && (!cfg!(windows) || !path.to_string_lossy().starts_with(['\\', '/']))
            })
            .map(|p| (p.clone(), 0)),
    );
    let home =
        std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    if let Some(home) = &home {
        for name in [
            "Desktop",
            "Documents",
            "Projects",
            "Developer",
            "source/repos",
            "code",
            "repos",
        ] {
            folders.push((home.join(name), 3));
        }
    }
    for path in recent.iter().take(32) {
        if let Some(parent) = path.parent()
            && parent.parent().is_some()
            && Some(parent) != home.as_deref()
            && (!cfg!(windows) || !parent.to_string_lossy().starts_with(['\\', '/']))
            && !parent
                .components()
                .any(|c| c.as_os_str().eq_ignore_ascii_case("AppData"))
        {
            folders.push((parent.to_owned(), 1));
        }
    }
    folders
}

#[derive(Default)]
pub(super) struct Scan {
    pub paths: Vec<PathBuf>,
    pub limited: bool,
}

pub(super) fn find(roots: Vec<(PathBuf, u8)>, stop: &AtomicBool) -> Scan {
    let mut queue = VecDeque::from(roots);
    let mut seen = std::collections::HashMap::new();
    let mut found = HashSet::new();
    let mut result = Scan::default();
    const LIMIT: usize = 6000;
    while let Some((path, depth)) = queue.pop_front() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let id = key(&path);
        if seen.get(&id).is_some_and(|prior| *prior >= depth) {
            continue;
        }
        seen.insert(id.clone(), depth);
        if !path
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !linked(&m))
        {
            continue;
        }
        if let Ok(marker) = path.join(".git").symlink_metadata() {
            if !linked(&marker) && (marker.is_dir() || marker.is_file()) && found.insert(id) {
                result.paths.push(path);
            }
            // A repository is a leaf, even when it contains thousands of game assets.
            continue;
        }
        if depth == 0 {
            continue;
        }
        let Ok(dir) = fs::read_dir(&path) else {
            continue;
        };
        for entry in dir.flatten() {
            if stop.load(Ordering::Relaxed) {
                return result;
            }
            if seen.len() + queue.len() >= LIMIT {
                result.limited = true;
                break;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if name.starts_with('.')
                || matches!(
                    name.as_str(),
                    "node_modules"
                        | "target"
                        | "bin"
                        | "obj"
                        | "library"
                        | "temp"
                        | "build"
                        | "dist"
                        | "vendor"
                        | "appdata"
                        | "windows"
                        | "program files"
                        | "program files (x86)"
                        | "programdata"
                        | "$recycle.bin"
                        | "system volume information"
                        | "__pycache__"
                )
            {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                queue.push_back((entry.path(), depth - 1));
            }
        }
    }
    result.paths.sort_by_cached_key(|p| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    });
    result
}
