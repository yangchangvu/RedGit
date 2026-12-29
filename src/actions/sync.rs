//! Single-branch fetch and explicit recovery after upstream rewrites.
use super::*;
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

fn read(dir: &Path, env: &[(String, String)], args: &[&str]) -> Result<String, String> {
    let result = runner::git(dir, env)
        .args(args)
        .output()
        .map_err(|e| e.to_string())?;
    if !result.status.success() {
        return Err("Could not verify the local Git state. Refresh and try again.".into());
    }
    String::from_utf8(result.stdout)
        .map(|s| s.trim_end().to_owned())
        .map_err(|_| "Unexpected Git output.".into())
}
fn tip(dir: &Path, env: &[(String, String)], reference: &str) -> Result<String, String> {
    read(
        dir,
        env,
        &["rev-parse", "--verify", &format!("{reference}^{{commit}}")],
    )
}
fn clean(dir: &Path, env: &[(String, String)], branch: &str) -> Result<String, String> {
    if read(dir, env, &["symbolic-ref", "--quiet", "HEAD"])? != format!("refs/heads/{branch}") {
        return Err("Checkout changed. Review the current branch again.".into());
    }
    let meta = PathBuf::from(read(dir, env, &["rev-parse", "--absolute-git-dir"])?);
    if [
        "rebase-merge",
        "rebase-apply",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "sequencer",
        "BISECT_START",
        "index.lock",
    ]
    .iter()
    .any(|name| meta.join(name).exists())
    {
        return Err("Finish the current Git operation first.".into());
    }
    if !read(
        dir,
        env,
        &[
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--untracked-files=normal",
            "--ignore-submodules=none",
        ],
    )?
    .is_empty()
    {
        return Err("Match remote needs a clean worktree. Commit or stash staged, unstaged and untracked files first.".into());
    }
    tip(dir, env, "HEAD")
}

fn fetch_step(remote: &str, branch: &str) -> Step {
    Step::cmd(&[
        "fetch",
        "--no-write-fetch-head",
        "--no-auto-maintenance",
        "--no-recurse-submodules",
        "--no-tags",
        "--no-prune",
        "--refmap=",
        remote,
        &format!("+refs/heads/{branch}:refs/remotes/{remote}/{branch}"),
    ])
}

pub(super) fn match_remote(
    dir: &Path,
    env: &[(String, String)],
    local: &str,
    remote: &str,
    branch: &str,
    cancel: &AtomicBool,
    mut progress: impl FnMut(String),
) -> Result<String, String> {
    let before = clean(dir, env, local)?;
    let mut log = VecDeque::new();
    progress(format!("Fetching {remote}/{branch}"));
    fetch_step(remote, branch).run(dir, env, cancel, &mut progress, &mut log)?;
    let new = tip(dir, env, &format!("refs/remotes/{remote}/{branch}"))?;
    if before != clean(dir, env, local)? {
        return Err("HEAD changed during fetch. No reset performed.".into());
    }
    if before == new {
        return Ok(format!("{local} already matches {remote}/{branch}."));
    }
    // A clean status excludes ignored files. Refuse an incoming addition
    // that would cover one (including an ignored directory or a symlink).
    let added = read(
        dir,
        env,
        &[
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-renames",
            "--diff-filter=A",
            "--name-only",
            "-z",
            &before,
            &new,
            "--",
        ],
    )?;
    for name in added.split_terminator('\0') {
        let path = Path::new(name);
        if !path
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            return Err("Invalid incoming path".into());
        }
        let mut at = dir.to_path_buf();
        for component in path.components() {
            at.push(component);
            match std::fs::symlink_metadata(&at) {
                Ok(m) if m.is_dir() && !m.is_symlink() && at != dir.join(path) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                _ => {
                    return Err(format!(
                        "Incoming path conflicts with a local file or folder: {name}. Move it before matching."
                    ));
                }
            }
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = format!("refs/redgit/backups/{local}/{stamp}");
    read(dir, env, &["update-ref", &backup, &before, ""])?;
    progress(format!("Saved previous HEAD in {backup}"));
    if cancel.load(Ordering::Acquire) {
        return Err("Stopped before reset.".into());
    }
    // Never use clean or reset --hard. Git checks for newly conflicting edits.
    let msg = format!("Previous HEAD saved in {backup}");
    read(dir, env, &["reset", "--keep", &new, "--"])
        .map_err(|_| format!("Git refused the reset. Check local changes. {msg}"))?;
    Ok(format!(
        "Matched {local} to {remote}/{branch} at {}.\n{msg}",
        &new[..10]
    ))
}

/// Only update the single tracking ref. No UI prompts, local branch writes,
/// FETCH_HEAD writes, tag updates, submodule traversal or automatic maintenance.
pub fn background_fetch(
    dir: &Path,
    remote: &str,
    branch: &str,
    env: &[(String, String)],
    cancel: &AtomicBool,
    mut progress: impl FnMut(String),
) -> Result<bool, String> {
    let branch = commands::network_branch(branch, "branch")?;
    commands::network_branch(remote, "remote")?;
    let reference = format!("refs/remotes/{remote}/{branch}");
    let old = tip(dir, env, &reference).ok();
    let mut quiet = env.to_vec();
    for (key, value) in [
        ("GCM_INTERACTIVE", "never"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_ASKPASS", ""),
        ("SSH_ASKPASS", ""),
        ("SSH_ASKPASS_REQUIRE", "never"),
        (
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o ConnectTimeout=8",
        ),
        ("GIT_ALLOW_PROTOCOL", "https:ssh:git:file"),
        ("GIT_LFS_SKIP_SMUDGE", "1"),
    ] {
        quiet.push((key.into(), value.into()));
    }
    let mut step = fetch_step(remote, branch);
    step.args.insert(1, "--progress".into());
    step.run(dir, &quiet, cancel, &mut progress, &mut VecDeque::new())?;
    Ok(old.as_ref() != Some(&tip(dir, env, &reference)?))
}
