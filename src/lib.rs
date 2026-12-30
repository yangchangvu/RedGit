//! RedGit native client. Only child processes inherit Git overrides.
use std::{env, path::PathBuf, sync::OnceLock};

pub mod actions;
pub mod diff;
pub mod engine;

pub fn git_exe() -> PathBuf {
    static GIT: OnceLock<PathBuf> = OnceLock::new();
    GIT.get_or_init(|| {
        if let Some(p) = env::var_os("REDGIT_GIT") {
            return p.into();
        }
        #[cfg(windows)]
        for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
            if dir.is_absolute() && dir.join("git.exe").is_file() {
                return dir.join("git.exe");
            }
        }
        "git".into()
    })
    .clone()
}
pub fn read_git_exe() -> PathBuf {
    static READ: OnceLock<PathBuf> = OnceLock::new();
    READ.get_or_init(|| {
        let path = git_exe();
        #[cfg(windows)]
        if env::var_os("REDGIT_GIT").is_none()
            && let Some(dir) = path.parent().and_then(|d| d.parent())
        {
            for subdir in ["ucrt64", "mingw64"] {
                let exe = dir.join(subdir).join("bin/git.exe");
                if exe.is_file() && dir.join("git-bash.exe").is_file() {
                    return exe;
                }
            }
        }
        path
    })
    .clone()
}
pub mod identity;
pub mod images;
pub mod media;
