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
    let mut cmd = Command::new(crate::git_exe());
    cmd.current_dir(dir)
        .args([
            "--no-pager",
            "--literal-pathspecs",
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
fn reader(mut stream: impl Read + Send + 'static, tx: mpsc::Sender<String>) {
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
    if !s.contains('@') || !s.contains("://") {
        return s.to_owned();
    }
    let mut out = String::new();
    for part in s.split_inclusive(char::is_whitespace) {
        if let Some((scheme, rest)) = part.split_once("://")
            && let Some((_, host)) = rest.rsplit_once('@')
        {
            out.push_str(scheme);
            out.push_str("://");
            out.push_str(host);
        } else {
            out.push_str(part);
        }
    }
    out
}

fn stop(child: &mut Child) {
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
        let old = if self.restore_stash {
            stash_id(dir, env)?
        } else {
            None
        };
        let mut log = VecDeque::with_capacity(32);
        for step in &self.steps {
            step.run(dir, env, cancel, &mut progress, &mut log)?;
        }
        if self.restore_stash
            && let Some(sha) = stash_id(dir, env)?
            && old.as_ref() != Some(&sha)
        {
            // Never apply a previous stash if the working tree was already clean.
            Step::cmd(&["stash", "apply", "--index", &sha]).run(
                dir,
                env,
                cancel,
                &mut progress,
                &mut log,
            )?;
        }
        if log.is_empty() {
            Ok(format!("{} completed", self.title))
        } else {
            Ok(log.make_contiguous().join("\n"))
        }
    }
}

impl Step {
    fn run(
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
            && let Some(path) = self.args.last()
            && dir.join(path).is_dir()
        {
            return Err("Only single untracked files may be deleted.".into());
        }
        if self.args.first().is_some_and(|v| v == "archive")
            && let Some(path) = self.args.get(3)
            && dir.join(path).exists()
        {
            return Err("Choose a new ZIP filename to avoid overwriting an existing file.".into());
        }
        let mut cmd = git(dir, env);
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
        let (tx, rx) = mpsc::channel();
        reader(child.stdout.take().unwrap(), tx.clone());
        reader(child.stderr.take().unwrap(), tx);
        let mut output_done = false;
        let mut status = None;
        let mut ended = None;
        let tick = Duration::from_millis(12);
        let mut next = Instant::now();
        loop {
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
                    if Instant::now() >= next {
                        progress(line.clone());
                        next = Instant::now() + Duration::from_millis(40);
                    }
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
        if !status.is_some_and(|s| s.success()) {
            return Err(if log.is_empty() {
                format!("git {} failed", self.args[0])
            } else {
                log.make_contiguous().join("\n")
            });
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
