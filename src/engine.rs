//! Read-only Git queries. All public functions block and belong on worker threads.
//! File names are NUL-delimited and pathspecs are always literal. No shell parsing.
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

pub type Result<T> = std::result::Result<T, String>;
const DATE: &str = "--date=format-local:%Y/%m/%d %H:%M";
const PREVIEW_BYTES: u64 = 8 * 1024 * 1024;
const PREVIEW_LINES: usize = 120_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub old: String,
    pub index: char,
    pub worktree: char,
    pub conflict: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub sha: String,
    pub subject: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub refs: String,
    pub parents: Vec<String>,
    pub lane: usize,
    pub color: usize,
    pub lanes: usize,
    /// (source lane, destination lane, palette index), center to next center.
    pub edges: Vec<(usize, usize, usize)>,
}

#[derive(Debug, Clone, Default)]
pub struct Refs {
    pub branch: String,
    pub upstream: String,
    pub upstream_ref: String,
    pub snapshot: u64,
    pub default_branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub branches: Vec<String>,
    pub remotes: Vec<String>,
    pub remote_branches: Vec<String>,
    pub tracking: std::collections::BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub stashes: Vec<Commit>,
    pub worktrees: Vec<String>,
    pub submodules: Vec<String>,
    pub name: String,
    pub email: String,
}

#[derive(Debug, Clone, Default)]
pub struct Detail {
    pub committer: String,
    pub committer_email: String,
    pub committed: String,
    pub message: String,
    pub author: String,
    pub email: String,
    pub date: String,
    pub parents: Vec<String>,
    pub changes: Vec<Change>,
}

fn command(repo: &Path) -> Command {
    let mut cmd = Command::new(crate::read_git_exe());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd.current_dir(repo)
        .stdin(Stdio::null())
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.quotepath=false",
            "-c",
            "color.ui=false",
        ]);
    cmd
}

fn failure(stderr: &[u8]) -> String {
    let msg = String::from_utf8_lossy(stderr);
    if msg.trim().is_empty() {
        "Git exited unsuccessfully.".into()
    } else {
        msg.trim().to_owned()
    }
}

fn run(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let out = command(repo)
        .args(args)
        .output()
        .map_err(|e| format!("Cannot run Git: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(failure(&out.stderr))
    }
}

fn text(repo: &Path, args: &[&str]) -> Result<String> {
    String::from_utf8(run(repo, args)?)
        .map_err(|_| "Git returned a non-UTF-8 name. Cannot represent this path safely.".into())
}

// Only buffer a bounded amount of text even when a repository contains huge blobs.
// Drain stderr concurrently to avoid a pipe deadlock when Git emits warnings.
fn preview(repo: &Path, args: &[&str], no_index: bool) -> Result<String> {
    let mut child = command(repo)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot run Git: {e}"))?;
    let stderr = child.stderr.take().unwrap();
    let err = thread::spawn(move || {
        let mut buf = Vec::new();
        let mut stderr = stderr;
        let _ = (&mut stderr).take(16384).read_to_end(&mut buf);
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        buf
    });
    let mut bytes = Vec::new();
    let read = child
        .stdout
        .take()
        .unwrap()
        .take(PREVIEW_BYTES + 1)
        .read_to_end(&mut bytes);
    let too_large = bytes.len() as u64 > PREVIEW_BYTES;
    if read.is_err() || too_large {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let error = err.join().unwrap_or_default();
    read.map_err(|e| e.to_string())?;
    if too_large || bytes.split(|&b| b == b'\n').take(PREVIEW_LINES + 1).count() > PREVIEW_LINES {
        return Err("Preview exceeds 8 MiB or 120,000 lines. Open this file externally.".into());
    }
    // git diff --no-index exits 1 for a difference, even on success.
    if !(status.success() || (no_index && status.code() == Some(1) && !bytes.is_empty())) {
        return Err(failure(&error));
    }
    if bytes.contains(&0) {
        return Ok(format!("Binary file ({} bytes)", bytes.len()));
    }
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

fn path_arg(path: &str) -> Result<()> {
    if path.is_empty()
        || !Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        Err("Expected a repository-relative file path.".into())
    } else {
        Ok(())
    }
}

fn revision(name: &str) -> Result<()> {
    if name.is_empty() || name.starts_with('-') || name.contains(':') {
        Err("Invalid revision.".into())
    } else {
        Ok(())
    }
}

pub fn root(repo: &Path) -> Result<PathBuf> {
    let path = text(repo, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(path.trim_end_matches(['\n', '\r'])))
}

pub fn conflict_inputs(repo: &Path, path: &str) -> Result<[String; 3]> {
    path_arg(path)?;
    let side = |n: u8| -> Result<String> {
        let data = preview(repo, &["cat-file", "blob", &format!(":{n}:{path}")], false)?;
        if data.len() > 2 * 1024 * 1024
            || data.contains('\u{fffd}')
            || data.starts_with("Binary file (")
        {
            return Err("Cannot combine a large or binary file.".into());
        }
        Ok(data.replace("\r\n", "\n"))
    };
    Ok([side(1)?, side(2)?, side(3)?])
}

pub(crate) fn unmerged(repo: &Path, path: &str) -> Result<Vec<u8>> {
    path_arg(path)?;
    run(repo, &["ls-files", "--unmerged", "-z", "--", path])
}

pub fn status(repo: &Path) -> Result<Vec<Change>> {
    let data = text(
        repo,
        &["status", "--porcelain=v2", "--untracked-files=all", "-z"],
    )?;
    parse_status(&data)
}

fn parse_status(data: &str) -> Result<Vec<Change>> {
    let mut changes = Vec::new();
    let mut records = data.split_terminator('\0');
    while let Some(line) = records.next() {
        let kind = line.as_bytes().first().copied().unwrap_or_default();
        let fields = match kind {
            b'1' => 9,
            b'2' => 10,
            b'u' => 11,
            b'?' => 2,
            _ => continue,
        };
        let path = line
            .splitn(fields, ' ')
            .nth(fields - 1)
            .ok_or("Invalid git status record.")?;
        let old = if kind == b'2' {
            records.next().ok_or("Missing source of rename.")?
        } else {
            ""
        };
        let state = |byte: u8| if byte == b'.' { ' ' } else { byte as char };
        let (index, worktree) = match kind {
            b'?' => (' ', '?'),
            b'u' => (' ', 'U'),
            _ => (state(line.as_bytes()[2]), state(line.as_bytes()[3])),
        };
        changes.push(Change {
            path: path.into(),
            old: old.into(),
            index,
            worktree,
            conflict: kind == b'u',
        });
    }
    changes.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(changes)
}

pub fn history(repo: &Path, limit: usize, filter: &str, branch: &str) -> Result<Vec<Commit>> {
    log(repo, limit, filter, branch, None, None)
}

/// Traverse only HEAD and its own tracking ref. Never walk stale release tags
/// or unrelated remote branches by default, including after a force push.
pub fn current_history(
    repo: &Path,
    limit: usize,
    filter: &str,
    upstream: &str,
) -> Result<Vec<Commit>> {
    log(repo, limit, filter, "", None, Some(upstream))
}

pub fn file_history(repo: &Path, path: &str, limit: usize) -> Result<Vec<Commit>> {
    path_arg(path)?;
    log(repo, limit, "", "HEAD", Some(path), None)
}

fn log(
    repo: &Path,
    limit: usize,
    filter: &str,
    branch: &str,
    path: Option<&str>,
    upstream: Option<&str>,
) -> Result<Vec<Commit>> {
    let needle = filter.trim().to_lowercase();
    let max = format!("--max-count={limit}");
    let mut args = vec![
        "log",
        "--date-order",
        "--no-notes",
        "--no-show-signature",
        "--decorate=short",
        "--encoding=UTF-8",
        DATE,
        "-z",
        &max,
        if needle.is_empty() {
            "--pretty=tformat:%H%x00%P%x00%aN%x00%aE%x00%cd%x00%D%x00%s"
        } else {
            "--pretty=tformat:%H%x00%P%x00%aN%x00%aE%x00%cd%x00%D%x00%s%x00%b"
        },
    ];
    if path.is_some() {
        args.push("--follow");
    }
    if let Some(reference) = upstream {
        // An unborn HEAD or a removed upstream is a valid empty tip.
        args.extend(["--ignore-missing", "HEAD"]);
        if !reference.is_empty() {
            revision(reference)?;
            args.push(reference);
        }
    } else if branch.is_empty() {
        args.extend(["--exclude=refs/stash", "--exclude=refs/redgit/*", "--all"]);
    } else {
        revision(branch)?;
        args.push(branch);
    }
    args.push("--");
    if let Some(path) = path {
        args.push(path);
    }
    let data = run(repo, &args)?;
    // One git log process produces all rows. Neither spaces nor newlines delimit a field.
    let data = String::from_utf8_lossy(&data);
    let mut fields = data.split_terminator('\0');
    let mut commits = Vec::with_capacity(limit.min(2048));
    while let Some(sha) = fields.next() {
        let parents = fields.next().ok_or("Missing parents.")?;
        let author = fields.next().ok_or("Missing commit author.")?;
        let email = fields.next().ok_or("Missing email.")?;
        let date = fields.next().ok_or("Missing commit date.")?;
        let refs = fields.next().ok_or("Missing refs.")?;
        let subject = fields.next().ok_or("Missing subject.")?;
        if !needle.is_empty()
            && ![
                sha,
                author,
                email,
                subject,
                refs,
                fields.next().ok_or("Missing body.")?,
            ]
            .iter()
            .any(|s| s.to_lowercase().contains(&needle))
        {
            continue;
        }
        commits.push(Commit {
            sha: sha.into(),
            author: author.into(),
            email: email.into(),
            date: date.into(),
            refs: refs.into(),
            subject: subject.into(),
            parents: parents
                .split_ascii_whitespace()
                .map(str::to_owned)
                .collect(),
            ..Commit::default()
        });
    }
    if path.is_none() && needle.is_empty() {
        graph(&mut commits);
    } else {
        // Search results are sparse. Do not draw fictitious edges between unrelated hits.
        for c in &mut commits {
            c.lanes = 1;
        }
    }
    Ok(commits)
}

pub mod overview;
mod stashes;
pub use stashes::place_stashes;

fn graph(rows: &mut [Commit]) {
    // The renderer folds lanes after column 12. Bound the retained tracks too:
    // thousands of independent refs must not make the layout quadratic.
    const MAX_TRACKS: usize = 13;
    // Each track points to its next as-yet unseen parent. Keep first-parent tracks
    // in their columns and reuse existing tracks at branch convergence.
    let mut tracks: Vec<(String, usize)> = Vec::new();
    let mut next_color = 0;
    for row in rows {
        let lane = tracks
            .iter()
            .position(|(sha, _)| sha == &row.sha)
            .unwrap_or(tracks.len());
        let color = if lane == tracks.len() {
            let n = next_color;
            next_color += 1;
            n
        } else {
            tracks.remove(lane).1
        };
        row.lane = lane;
        row.color = color;
        let mut insert = lane;
        for (i, parent) in row.parents.iter().enumerate() {
            if tracks.len() == MAX_TRACKS {
                break;
            }
            if !tracks.iter().any(|(s, _)| s == parent) {
                let parent_color = if i == 0 {
                    color
                } else {
                    let n = next_color;
                    next_color += 1;
                    n
                };
                tracks.insert(insert, (parent.clone(), parent_color));
                insert += 1;
            }
        }
        row.lanes = (lane + 1).max(tracks.len());
        let inserted = insert - lane;
        row.edges
            .reserve_exact(tracks.len() + row.parents.len().min(tracks.len()) - inserted);
        for (end, (target, c)) in tracks.iter().enumerate() {
            if (lane..insert).contains(&end) {
                row.edges.push((lane, end, *c));
                continue;
            }
            if row.parents.contains(target) {
                row.edges.push((lane, end, *c));
            }
            let source = if end < lane { end } else { end + 1 - inserted };
            row.edges.push((source, end, *c));
            row.lanes = row.lanes.max(source + 1);
        }
    }
}

fn list_refs(repo: &Path) -> Result<Refs> {
    let mut refs = Refs::default();
    let data = text(
        repo,
        &[
            "for-each-ref",
            "--sort=refname",
            "--format=%(refname)%00%(HEAD)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(upstream)%00%(objectname)%00%(symref)",
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
    )?;
    // Compare ref names AND tips before asking for another expensive git log.
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut hasher);
    refs.snapshot = hasher.finish();
    for line in data.lines() {
        let mut fields = line.split('\0');
        let name = fields.next().unwrap_or_default();
        if let Some(local) = name.strip_prefix("refs/heads/") {
            refs.branches.push(local.to_owned());
            let checked_out = fields.next() == Some("*");
            let upstream = fields.next().unwrap_or_default();
            if !upstream.is_empty() {
                refs.tracking.insert(local.to_owned(), upstream.to_owned());
            }
            if checked_out {
                refs.branch = local.into();
                refs.upstream = upstream.into();
                let divergence = fields.next().unwrap_or_default();
                refs.upstream_ref = fields.next().unwrap_or_default().into();
                for entry in divergence.split(", ") {
                    if let Some(n) = entry.strip_prefix("ahead ") {
                        refs.ahead = n.parse().unwrap_or(0);
                    } else if let Some(n) = entry.strip_prefix("behind ") {
                        refs.behind = n.parse().unwrap_or(0);
                    }
                }
            }
        } else if let Some(tag) = name.strip_prefix("refs/tags/") {
            refs.tags.push(tag.to_owned());
        } else if let Some(remote) = name.strip_prefix("refs/remotes/") {
            let symbolic = fields.next_back().unwrap_or_default();
            if symbolic.is_empty() {
                refs.remote_branches.push(remote.to_owned());
            } else if remote == "origin/HEAD"
                && let Some(b) = symbolic.strip_prefix("refs/remotes/origin/")
            {
                refs.default_branch = b.into();
            }
        }
    }
    if refs.branch.is_empty() {
        refs.branch = text(repo, &["symbolic-ref", "--quiet", "--short", "HEAD"])
            .map(|s| s.trim_end().into())
            .unwrap_or_else(|_| "HEAD".into());
    }
    Ok(refs)
}

pub fn refs(repo: &Path) -> Result<Refs> {
    // Keep relatively expensive metadata off status refresh and the commit-selection path.
    thread::scope(|scope| {
        let branches = scope.spawn(|| list_refs(repo));
        let stashes = scope.spawn(|| stashes::list(repo));
        let worktrees = scope.spawn(|| text(repo, &["worktree", "list", "--porcelain", "-z"]));
        let remotes = scope.spawn(|| text(repo, &["remote"]));
        let identity = text(
            repo,
            &["config", "--null", "--get-regexp", "^user\\.(name|email)$"],
        );
        let mut refs = branches
            .join()
            .map_err(|_| "Unable to read references.")??;
        refs.stashes = stashes.join().map_err(|_| "Unable to read stashes.")??;
        refs.remotes = remotes
            .join()
            .map_err(|_| "Unable to read remotes.")??
            .lines()
            .map(str::to_owned)
            .collect();
        refs.worktrees = worktrees
            .join()
            .map_err(|_| "Unable to read worktrees.")??
            .split('\0')
            .filter_map(|s| s.strip_prefix("worktree "))
            .map(str::to_owned)
            .collect();
        for item in identity.unwrap_or_default().split_terminator('\0') {
            if let Some((key, value)) = item.split_once('\n') {
                match key {
                    "user.name" => refs.name = value.into(),
                    "user.email" => refs.email = value.into(),
                    _ => {}
                }
            }
        }
        if repo.join(".gitmodules").is_file() {
            let modules = text(
                repo,
                &[
                    "config",
                    "--null",
                    "--file",
                    ".gitmodules",
                    "--get-regexp",
                    "^submodule\\..*\\.path$",
                ],
            )
            .unwrap_or_default();
            refs.submodules = modules
                .split_terminator('\0')
                .filter_map(|s| s.split_once('\n').map(|(_, p)| p))
                .filter(|p| path_arg(p).is_ok())
                .map(str::to_owned)
                .collect();
        }
        Ok(refs)
    })
}

fn comparison(revision: &str) -> Option<(&str, &str)> {
    let (a, b) = revision.split_once("..")?;
    [a, b]
        .iter()
        .all(|id| matches!(id.len(), 40 | 64) && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .then_some((a, b))
}
pub fn detail(repo: &Path, sha: &str) -> Result<Detail> {
    read_detail(repo, sha, sha.starts_with("stash@{"))
}

pub fn read_detail(repo: &Path, sha: &str, stash: bool) -> Result<Detail> {
    if let Some((a, b)) = comparison(sha) {
        let files = text(
            repo,
            &[
                "diff",
                "--no-ext-diff",
                "--no-textconv",
                "--find-renames",
                "--name-status",
                "-z",
                a,
                b,
                "--",
            ],
        )?;
        let changes = parse_names(&files)?;
        return Ok(Detail {
            message: format!("{} changed files", changes.len()),
            author: "Compare revisions".into(),
            changes,
            parents: vec![a.into(), b.into()],
            ..Default::default()
        });
    }
    revision(sha)?;
    // Read author, parents, message and changed paths in a single Git invocation.
    let data = run(
        repo,
        &[
            "show",
            "--no-show-signature",
            "--no-notes",
            "--no-ext-diff",
            "--no-textconv",
            "--first-parent",
            "--root",
            "--name-status",
            "--find-renames",
            "-z",
            "--encoding=UTF-8",
            DATE,
            "--format=%aN%x00%aE%x00%ad%x00%cN%x00%cE%x00%cd%x00%P%x00%B",
            sha,
            "--",
        ],
    )?;
    let mut records = data.splitn(9, |&b| b == 0);
    let mut take = || {
        records
            .next()
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .ok_or_else(|| "Invalid commit details.".to_owned())
    };
    let author = take()?;
    let email = take()?;
    let date = take()?;
    let committer = take()?;
    let committer_email = take()?;
    let committed = take()?;
    let parents: Vec<_> = take()?
        .split_ascii_whitespace()
        .map(str::to_owned)
        .collect();
    let message = take()?.trim_end().to_owned();
    let changes = if stash && parents.len() >= 3 {
        // Untracked files are stored in a separate (third) parent.
        parse_names(&text(
            repo,
            &[
                "stash",
                "show",
                "--include-untracked",
                "--name-status",
                "-z",
                sha,
            ],
        )?)?
    } else {
        let names = std::str::from_utf8(records.next().unwrap_or_default())
            .map_err(|_| "Cannot represent non-UTF-8 paths safely.")?;
        parse_names(names.trim_start_matches(['\r', '\n']))?
    };
    Ok(Detail {
        committer,
        committer_email,
        committed,
        message,
        author,
        email,
        date,
        parents,
        changes,
    })
}

fn parse_names(data: &str) -> Result<Vec<Change>> {
    let mut fields = data.split_terminator('\0');
    let mut changes = Vec::new();
    while let Some(kind) = fields.next() {
        let status = kind.chars().next().ok_or("Missing file status.")?;
        let old = if matches!(status, 'R' | 'C') {
            fields.next().ok_or("Missing old path.")?
        } else {
            ""
        };
        let path = fields.next().ok_or("Missing file path.")?;
        changes.push(Change {
            path: path.into(),
            old: old.into(),
            index: status,
            worktree: status,
            conflict: false,
        });
    }
    Ok(changes)
}

pub fn tree(repo: &Path, sha: &str) -> Result<Vec<String>> {
    revision(sha)?;
    Ok(text(
        repo,
        &[
            "ls-tree",
            "-r",
            "-z",
            "--name-only",
            comparison(sha).map_or(sha, |(_, b)| b),
            "--",
        ],
    )?
    .split_terminator('\0')
    .map(str::to_owned)
    .collect())
}

pub fn blame(repo: &Path, sha: &str, path: &str) -> Result<String> {
    path_arg(path)?;
    let mut args = vec!["blame", "--date=short", "--no-progress"];
    if !sha.is_empty() {
        revision(sha)?;
        args.push(sha);
    }
    args.extend(["--", path]);
    preview(repo, &args, false)
}

pub fn diff(repo: &Path, mode: &str, sha: &str, path: &str, old: &str) -> Result<String> {
    path_arg(path)?;
    if !old.is_empty() {
        path_arg(old)?;
    }
    if mode == "tree" {
        revision(sha)?;
        return preview(repo, &["cat-file", "blob", &format!("{sha}:{path}")], false);
    }
    let mut args = match mode {
        "history" if comparison(sha).is_some() => vec!["diff"],
        "history" | "stash" => {
            revision(sha)?;
            vec![
                "show",
                "--no-show-signature",
                "--no-notes",
                "--format=",
                "--first-parent",
                "--root",
            ]
        }
        "ours" => vec!["diff", "--ours"],
        "theirs" => vec!["diff", "--theirs"],
        "staged" => vec!["diff", "--cached"],
        "unstaged" => vec!["diff"],
        "untracked" => {
            let meta = repo
                .join(path)
                .symlink_metadata()
                .map_err(|e| e.to_string())?;
            if !meta.is_file() && !meta.is_symlink() {
                return Err("Select a file for a preview.".into());
            }
            vec!["diff", "--no-index"]
        }
        _ => return Err(format!("Unknown diff view: {mode}")),
    };
    args.extend([
        "--patch",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--full-index",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=4",
    ]);
    if mode != "untracked" {
        args.push("--find-renames");
    }
    let rev_index = args.len();
    if matches!(mode, "history" | "stash") {
        args.push(sha);
    }
    args.push("--");
    if mode == "untracked" {
        args.push("/dev/null");
    } else if !old.is_empty() && old != path && mode != "unstaged" {
        args.push(old);
    }
    args.push(path);
    let patch = preview(repo, &args, mode == "untracked")?;
    if patch.is_empty() && mode == "stash" {
        let untracked = format!("{sha}^3");
        args[rev_index] = &untracked;
        return preview(repo, &args, false);
    }
    Ok(patch)
}

#[cfg(test)]
mod tests;
