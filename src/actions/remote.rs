//! List remote heads only in the explicit "Get remote branch" dialog.
//! A cancelled or superseded request never replaces another remote's choices.
use super::{commands, runner};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

struct Pending {
    cancel: Arc<AtomicBool>,
    reply: mpsc::Receiver<Result<Vec<String>, String>>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct RemoteList {
    root: PathBuf,
    env: Vec<(String, String)>,
    last: String,
    pending: Option<Pending>,
    pub(super) status: String,
}
impl RemoteList {
    pub(super) fn bind(&mut self, root: &Path, env: Vec<(String, String)>) {
        self.root = root.into();
        self.env = env;
    }
    pub(super) fn refresh(&mut self) {
        self.last.clear();
    }
    pub(super) fn poll(
        &mut self,
        remote: &str,
        ctx: &eframe::egui::Context,
    ) -> Option<Vec<String>> {
        if remote.is_empty() || self.root.as_os_str().is_empty() {
            return None;
        }
        if remote != self.last {
            self.last = remote.to_owned();
            self.status = "Checking remote branches…".into();
            let (tx, reply) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let stop = cancel.clone();
            let (root, remote, env, ctx) = (
                self.root.clone(),
                self.last.clone(),
                self.env.clone(),
                ctx.clone(),
            );
            self.pending = Some(Pending { cancel, reply });
            thread::spawn(move || {
                let result = list(&root, &remote, &env, &stop);
                if tx.send(result).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        let result = match self.pending.as_ref()?.reply.try_recv() {
            Ok(res) => res,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Cannot list remote branches.".into()),
        };
        self.pending = None;
        match result {
            Ok(names) => {
                self.status = format!("{} on remote", names.len());
                Some(names)
            }
            Err(msg) => {
                self.status = msg;
                None
            }
        }
    }
}

pub(super) fn list(
    dir: &Path,
    remote: &str,
    env: &[(String, String)],
    cancel: &AtomicBool,
) -> Result<Vec<String>, String> {
    commands::network_branch(remote, "remote name")?;
    let failed = "Remote unavailable. Showing saved branches.";
    let mut child = runner::git(dir, env)
        .args(["ls-remote", "--refs", "--", remote, "refs/heads/*"])
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| failed)?;
    let pipe = child.stdout.take().unwrap();
    const LIMIT: u64 = 4 * 1024 * 1024;
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.take(LIMIT + 1).read_to_end(&mut bytes).map(|_| bytes)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(failed.into()),
            Ok(None)
                if !cancel.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(15) =>
            {
                thread::sleep(Duration::from_millis(45))
            }
            _ => {
                runner::stop(&mut child);
                return Err(failed.into());
            }
        }
    }
    let bytes = reader.join().map_err(|_| failed)?.map_err(|_| failed)?;
    if bytes.len() as u64 > LIMIT {
        return Err("Too many branches. Enter the name manually.".into());
    }
    let mut names = Vec::new();
    for line in bytes.split(|c| *c == b'\n') {
        if let Ok(line) = std::str::from_utf8(line)
            && let Some((_, branch)) = line.trim_end().split_once("\trefs/heads/")
            && commands::network_branch(branch, "branch").is_ok()
        {
            names.push(branch.into());
        }
    }
    Ok(names)
}
