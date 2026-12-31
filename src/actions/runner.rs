use super::*;
use std::{
    collections::VecDeque,
    io::{Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) fn git(dir: &Path, env: &[(String, String)]) -> Command {
    git_command(dir, env, true)
}

fn git_command(dir: &Path, env: &[(String, String)], literal_paths: bool) -> Command {
    let mut cmd = Command::new(crate::git_exe());
    if literal_paths {
        cmd.arg("--literal-pathspecs");
    }
    cmd.current_dir(dir)
        .args([
            "--no-pager",
            "-c",
            "core.editor=true",
            "-c",
            "color.ui=false",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

// Git updates progress with carriage returns and may emit multiple progress
// phases. Keep both pipes draining even when the user has switched tabs.
fn reader(mut stream: impl Read + Send + 'static, tx: mpsc::SyncSender<String>) {
    thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut line = Vec::with_capacity(256);
        loop {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if matches!(b, b'\r' | b'\n') {
                            if !line.is_empty()
                                && tx.send(redact(&String::from_utf8_lossy(&line))).is_err()
                            {
                                return;
                            }
                            line.clear();
                        } else if line.len() < 4096 {
                            line.push(b);
                        }
                    }
                }
            }
        }
        if !line.is_empty() {
            let _ = tx.send(redact(&String::from_utf8_lossy(&line)));
        }
    });
}

fn redact(s: &str) -> String {
    // Strip URL userinfo and query strings before a message reaches the UI,
    // clipboard or operation log. Never forward authentication traces.
    let lower = s.to_ascii_lowercase();
    if s.len() >= 4096
        || [
            "authorization:",
            "cookie:",
            "private-token:",
            "password=",
            "access_token=",
            "github_pat_",
            "ghp_",
            "gho_",
            "ghs_",
            "ghu_",
            "ghr_",
            "glpat-",
        ]
        .iter()
        .any(|key| lower.contains(key))
    {
        return "[Private Git output hidden]".into();
    }
    let mut out = String::new();
    for part in s.split_inclusive(char::is_whitespace) {
        if let Some((scheme, rest)) = part.split_once("://") {
            if rest.contains("://") {
                return "[Private Git output hidden]".into();
            }
            let raw = rest.trim_end();
            let authority = raw.split(['/', '?', '#']).next().unwrap_or_default();
            let host = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            let path = raw[authority.len()..]
                .split(['?', '#'])
                .next()
                .unwrap_or_default();
            out.push_str(scheme);
            out.push_str("://");
            out.push_str(host);
            out.push_str(path);
            out.push_str(&rest[raw.len()..]);
        } else {
            out.push_str(part);
        }
    }
    // Trim terminal color/erase-line controls produced by transports and LFS.
    let mut chars = out.chars().peekable();
    let mut clean = String::with_capacity(out.len());
    while let Some(c) = chars.next() {
        if c == '\x1b' && chars.next_if_eq(&'[').is_some() {
            for part in chars.by_ref() {
                if ('@'..='~').contains(&part) {
                    break;
                }
            }
        } else if c == '\t' || !c.is_control() {
            clean.push(c);
        }
    }
    clean.trim_end().to_owned()
}

// Coalesce bursts without dropping their tail. A short-lived Git phase may
// emit all its updates between two repaints, including the final transfer rate.
#[derive(Default)]
struct Report {
    pending: VecDeque<String>,
    sent: Option<Instant>,
}

impl Report {
    fn push(&mut self, line: &str) {
        if self.pending.len() == 8 {
            self.pending.pop_front();
        }
        self.pending.push_back(line.to_owned());
    }

    fn flush(&mut self, emit: &mut impl FnMut(String), force: bool) {
        if self.pending.is_empty()
            || (!force
                && self
                    .sent
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(40)))
        {
            return;
        }
        emit(self.pending.make_contiguous().join("\n"));
        self.pending.clear();
        self.sent = Some(Instant::now());
    }
}

pub(super) fn stop(child: &mut Child) {
    // Killing the git.exe wrapper alone would leave hooks/transports alive.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(root) = std::env::var_os("SystemRoot") {
            let _ = Command::new(PathBuf::from(root).join("System32/taskkill.exe"))
                .args(["/PID", &child.id().to_string(), "/T", "/F"])
                .creation_flags(0x08000000)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn stash_id(dir: &Path, env: &[(String, String)]) -> Result<Option<String>, String> {
    let output = git(dir, env)
        .args(["rev-parse", "--verify", "-q", "refs/stash"])
        .output()
        .map_err(|e| e.to_string())?;
    match output.status.code() {
        Some(0) => Ok(Some(
            String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        )),
        Some(1) => Ok(None),
        _ => Err("Could not check the current stash.".into()),
    }
}

impl Job {
    /// Human-readable destination, never the full command or stdin.
    pub fn context(&self) -> String {
        if let Some((r, b)) = &self.match_target {
            return format!("{r}/{b}");
        }
        let Some(step) = self.steps.first() else {
            return String::new();
        };
        let args = step.args.as_slice();
        let label = match args {
            [cmd, .., remote, branch] if cmd == "fetch" && branch.starts_with("refs/heads/") => {
                let source = branch
                    .split_once(':')
                    .map_or(branch.as_str(), |(src, _)| src);
                format!(
                    "{remote}/{}",
                    source.strip_prefix("refs/heads/").unwrap_or(source)
                )
            }
            [cmd, .., remote] if cmd == "fetch" => {
                if remote == "--all" {
                    "All remotes".into()
                } else {
                    remote.clone()
                }
            }
            [cmd, .., remote, branch] if cmd == "pull" => {
                format!(
                    "{remote}/{}",
                    branch.strip_prefix("refs/heads/").unwrap_or(branch)
                )
            }
            [cmd, .., remote, refs] if cmd == "push" => {
                let (src, dst) = refs.split_once(':').unwrap_or((refs, refs));
                let src = src.strip_prefix("refs/heads/").unwrap_or(src);
                let dst = dst.strip_prefix("refs/heads/").unwrap_or(dst);
                if src == dst {
                    format!("{remote}/{dst}")
                } else {
                    format!("{src} → {remote}/{dst}")
                }
            }
            [cmd, .., url, _] if cmd == "clone" => {
                let safe = redact(url);
                let repo = safe
                    .trim_end_matches(['/', '\\'])
                    .rsplit(['/', '\\', ':'])
                    .next()
                    .unwrap_or_default()
                    .trim_end_matches(".git");
                if let Some(branch) = args.windows(2).find(|w| w[0] == "--branch") {
                    format!("{repo} · {}", branch[1])
                } else {
                    repo.to_owned()
                }
            }
            [cmd, action, remote, branch] if cmd == "lfs" && action == "push" => {
                format!("{remote}/{branch}")
            }
            _ => String::new(),
        };
        redact(&label)
    }

    pub fn run(
        &self,
        dir: &Path,
        cancel: &AtomicBool,
        mut progress: impl FnMut(String),
        env: &[(String, String)],
    ) -> Result<String, String> {
        if let Some(error) = &self.invalid {
            return Err(error.clone());
        }
        if cancel.load(Ordering::Acquire) {
            return Err("Stopped before starting.".into());
        }
        if let Some(resolution) = &self.resolution {
            resolution.verify(dir)?;
        }
        if let Some(files) = &self.cleanup {
            files.verify(dir)?;
        }
        if let Some(branch) = &self.expected_branch {
            let current = git(dir, env)
                .args(["symbolic-ref", "--quiet", "HEAD"])
                .output()
                .map_err(|e| e.to_string())?;
            if !current.status.success()
                || String::from_utf8_lossy(&current.stdout).trim_end()
                    != format!("refs/heads/{branch}")
            {
                return Err(
                    "The checked-out branch changed. Refresh the repository and review Pull again."
                        .into(),
                );
            }
        }
        if let Some((remote, target)) = &self.match_target {
            return sync::match_remote(
                dir,
                env,
                self.expected_branch
                    .as_deref()
                    .ok_or("Missing local branch")?,
                remote,
                target,
                cancel,
                progress,
            );
        }
        let mut restore: Option<String> = None;
        let mut log = VecDeque::with_capacity(32);
        for step in &self.steps {
            let capture = self.restore_stash && step.whole_tree_stash();
            let old = if capture { stash_id(dir, env)? } else { None };
            if let Err(error) = step.run(dir, env, cancel, &mut progress, &mut log) {
                return Err(if let Some(sha) = restore {
                    format!(
                        "Your local changes are saved in Stashes ({}).\n\n{error}",
                        &sha[..10]
                    )
                } else {
                    error
                });
            }
            if capture {
                restore = stash_id(dir, env)?.filter(|sha| Some(sha) != old.as_ref());
            }
        }
        if let Some(sha) = restore {
            Step::cmd(&["stash", "apply", "--index", &sha]).run(
                dir,env,cancel,&mut progress,&mut log,
            ).map_err(|error|format!("Could not fully restore your changes. The backup is in Stashes ({}).\n\n{error}",&sha[..10]))?;
        }
        // Pull can exit successfully even when applying its autostash
        // left unresolved entries. Do not tell the user the work is done.
        if self.title == "Pull" {
            let state = git(dir, env)
                .args(["ls-files", "--unmerged", "-z"])
                .output()
                .map_err(|e| e.to_string())?;
            if !state.status.success() {
                return Err(
                    "The pull finished, but Git could not verify the index. Refresh Local Changes."
                        .into(),
                );
            }
            if !state.stdout.is_empty() {
                return Err("Pull updated the branch but left unmerged files while restoring local changes. Review them in Local Changes before pulling again.".into());
            }
        }
        if log.is_empty() {
            Ok(format!("{} completed", self.title))
        } else {
            Ok(log.make_contiguous().join("\n"))
        }
    }
}

impl Step {
    fn whole_tree_stash(&self) -> bool {
        matches!(self.args.as_slice(),[a,b,..] if a=="stash" && b=="push")
            && !self.args.iter().any(|arg| arg == "--")
    }
    pub(super) fn run(
        &self,
        dir: &Path,
        env: &[(String, String)],
        cancel: &AtomicBool,
        progress: &mut impl FnMut(String),
        log: &mut VecDeque<String>,
    ) -> Result<(), String> {
        if cancel.load(Ordering::Acquire) {
            return Err("Stopped before the next step. Check the repository status.".into());
        }
        if self.args.first().is_some_and(|v| v == "clean")
            && self.args.iter().skip(3).any(|path| dir.join(path).is_dir())
        {
            return Err("Only individual untracked files may be deleted.".into());
        }
        if self.args.first().is_some_and(|v| v == "archive")
            && let Some(path) = self.args.get(3)
            && dir.join(path).exists()
        {
            return Err("Choose a new ZIP filename to avoid overwriting an existing file.".into());
        }
        if let Some(guard) = &self.stash_guard {
            guard.verify(dir, env)?;
        }
        // Whole-tree stash creates its own pathspecs internally. Inheriting
        // --literal-pathspecs can leave untracked files behind on Windows.
        let mut cmd = git_command(dir, env, !self.whole_tree_stash());
        if let Some(plan) = &self.plan {
            plan.prepare(dir, env, &mut cmd)?;
        } else if self.args.first().is_some_and(|s| s == "rebase")
            && self
                .args
                .get(1)
                .is_some_and(|s| matches!(s.as_str(), "--continue" | "--skip"))
        {
            rebase::resume(dir, env, &mut cmd)?;
        }
        cmd.args(&self.args);
        let mut patch = self
            .patch
            .as_ref()
            .map(|path| super::stash::Patch::open(dir, path, &mut cmd))
            .transpose()?;
        if !self.stdin.is_empty() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start Git. {e}"))?;
        let input = child.stdin.take().map(|mut pipe| {
            let data = self.stdin.clone();
            thread::spawn(move || pipe.write_all(&data))
        });
        let (tx, rx) = mpsc::sync_channel(128);
        if let Some(stdout) = child.stdout.take() {
            reader(stdout, tx.clone());
        }
        reader(child.stderr.take().unwrap(), tx);
        let mut output_done = false;
        let mut status = None;
        let mut ended = None;
        let tick = Duration::from_millis(12);
        let mut report = Report::default();
        loop {
            report.flush(progress, false);
            if output_done && status.is_some() {
                break;
            }
            if status.is_none() {
                status = match child.try_wait() {
                    Ok(status) => status,
                    Err(e) => {
                        stop(&mut child);
                        return Err(e.to_string());
                    }
                };
                if status.is_some() {
                    ended = Some(Instant::now());
                } else if cancel.load(Ordering::Acquire) {
                    stop(&mut child);
                    return Err(
                        "Stopped. Git may have completed some steps. Check the repository status."
                            .into(),
                    );
                }
            }
            if output_done {
                thread::sleep(tick);
                continue;
            }
            match rx.recv_timeout(tick) {
                Ok(line) => {
                    if line.is_empty() {
                        continue;
                    }
                    report.push(&line);
                    if log.len() >= 32 {
                        log.pop_front();
                    }
                    log.push_back(line);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => output_done = true,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if ended.is_some_and(|when| when.elapsed() > Duration::from_millis(200)) {
                        break;
                    }
                }
            }
        }
        report.flush(progress, true);
        if !status.is_some_and(|s| s.success()) {
            return Err(if log.is_empty() {
                format!("git {} failed", self.args[0])
            } else {
                log.make_contiguous().join("\n")
            });
        }
        if let Some(output) = &mut patch {
            output.complete = true;
        }
        if let Some(input) = input {
            input
                .join()
                .map_err(|_| "Could not write the Git input.".to_string())?
                .map_err(|e| format!("Could not write the Git input. {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_names_destinations_only() {
        let context = |args: &[&str]| Job::from_step("Test", Step::cmd(args)).context();
        assert_eq!(
            context(&[
                "push",
                "--progress",
                "upstream",
                "refs/heads/work:refs/heads/main"
            ]),
            "work → upstream/main"
        );
        assert_eq!(
            context(&[
                "push",
                "--progress",
                "upstream",
                "refs/heads/main:refs/heads/main"
            ]),
            "upstream/main"
        );
        assert_eq!(
            context(&["pull", "--progress", "--rebase", "origin", "main"]),
            "origin/main"
        );
        assert_eq!(
            context(&["fetch", "--progress", "--prune", "--all"]),
            "All remotes"
        );
        assert_eq!(
            context(&[
                "clone",
                "--progress",
                "--branch",
                "dev",
                "--",
                "https://user:secret@example.invalid/owner/repo.git?secret",
                "folder"
            ]),
            "repo · dev"
        );
        assert_eq!(
            context(&["config", "--local", "user.email", "my@example.invalid"]),
            ""
        );
    }

    #[test]
    fn reader_handles_carriage_returns_creds_and_unterminated_lines() {
        let (tx, rx) = mpsc::sync_channel(32);
        let bytes=&b"remote: Counting objects:  1% (2/200)\r\x1b[Kremote: Counting objects: 99% (198/200)\r\nTo https://user:secret@example.invalid/test?private=sensitive\nAuthorization: Basic private"[..];
        reader(bytes, tx);
        let lines = rx.iter().collect::<Vec<_>>();
        assert_eq!(
            lines,
            vec![
                "remote: Counting objects:  1% (2/200)",
                "remote: Counting objects: 99% (198/200)",
                "To https://example.invalid/test",
                "[Private Git output hidden]"
            ]
        );
    }

    #[test]
    fn burst_flush_keeps_last_phase_and_rate() {
        let mut report = Report::default();
        let mut updates = Vec::new();
        let mut push = |s| updates.push(s);
        report.push("Starting");
        report.flush(&mut push, false);
        for i in 0..100 {
            report.push(&format!("Writing objects: {i}%"));
        }
        report.push("Writing objects: 100% (100/100), 2.5 MiB | 4 MiB/s, done.");
        report.flush(&mut push, true);
        assert_eq!(updates.len(), 2);
        assert_eq!(updates[1].lines().count(), 8);
        assert!(updates[1].ends_with("4 MiB/s, done."));
    }
}
