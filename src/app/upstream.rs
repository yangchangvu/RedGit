use super::*;
use std::{sync::mpsc, thread};

pub(super) struct Check {
    pub(super) owner: usize,
    stop: Arc<AtomicBool>,
    reply: mpsc::Receiver<Result<bool, String>>,
}
impl Drop for Check {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release)
    }
}

impl Tab {
    pub(super) fn return_branch(&self) -> &str {
        for name in [self.refs.default_branch.as_str(), "main", "master"] {
            if let Some(b) = self.refs.branches.iter().find(|s| *s == name) {
                return b;
            }
        }
        self.refs
            .branches
            .first()
            .map(String::as_str)
            .unwrap_or_default()
    }
    fn upstream(&self) -> Option<(String, String)> {
        let refs = &self.refs;
        let local = if refs.branch == "HEAD" {
            self.return_branch()
        } else {
            &refs.branch
        };
        let upstream = refs.tracking.get(local).unwrap_or(&refs.upstream);
        if let Some((remote, branch)) = refs
            .remotes
            .iter()
            .filter_map(|r| upstream.strip_prefix(r)?.strip_prefix('/').map(|b| (r, b)))
            .max_by_key(|(r, _)| r.len())
        {
            return Some((remote.clone(), branch.into()));
        }
        let remote = refs
            .remotes
            .iter()
            .find(|r| *r == "origin")
            .or_else(|| refs.remotes.first())?;
        (!local.is_empty()).then(|| (remote.clone(), local.to_owned()))
    }
    pub(super) fn fetch_tip(&self, minutes: u64) -> String {
        if minutes == 0 {
            return "Fetch · automatic checks off".into();
        }
        if let Some((at, ref msg)) = self.remote_result {
            return format!("Fetch · {msg} · {} min ago", at.elapsed().as_secs() / 60);
        }
        format!("Fetch · check active upstream every {minutes} min")
    }
}

impl App {
    pub(super) fn background(&mut self, ctx: &Context) {
        if self.preview.is_some() {
            return;
        }
        let interval = self.cfg.fetch_minutes;
        if let Some(check) = &self.check {
            let tab = self.tabs.iter_mut().find(|t| t.id == check.owner);
            if interval == 0 || tab.as_ref().is_none_or(|t| t.busy()) {
                check.stop.store(true, Ordering::Release);
            }
            match check.reply.try_recv() {
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(350));
                    return;
                }
                result => {
                    if let Some(t) = tab
                        && !t.busy()
                        && interval > 0
                    {
                        let description = match result {
                            Ok(Ok(true)) => {
                                t.read(&self.pool, Read::Refs);
                                t.history(&self.pool);
                                "Tracking branch updated"
                            }
                            Ok(Ok(false)) => "Upstream checked",
                            _ => "Background check failed. Use Fetch for details",
                        };
                        t.remote_result = Some((Instant::now(), description.into()));
                        t.log
                            .push_front(format!("Background fetch · {description}"));
                        t.log.truncate(50);
                    }
                    self.check = None;
                    ctx.request_repaint();
                }
            }
        }
        if interval == 0 {
            return;
        }
        let t = &mut self.tabs[self.active];
        if !t.ready
            || t.busy()
            || t.pending[2]
            || t.commits.is_empty() && t.pending[3]
            || !t.op.is_empty()
        {
            return;
        }
        let Some((remote, branch)) = t.upstream() else {
            return;
        };
        let key = format!("{remote}/{branch}");
        let gap = Duration::from_secs(interval.clamp(1, 1440) * 60);
        if let Some((last, previous)) = &t.checked
            && previous == &key
            && last.elapsed() < gap
        {
            ctx.request_repaint_after(gap.saturating_sub(last.elapsed()));
            return;
        }
        let entered = t.opened.get_or_insert_with(Instant::now);
        let delay = Duration::from_secs(2);
        if entered.elapsed() < delay {
            ctx.request_repaint_after(delay.saturating_sub(entered.elapsed()));
            return;
        }
        t.checked = Some((Instant::now(), key));
        let root = t.root.clone();
        let env = t.profile.as_ref().map(Profile::env).unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.check = Some(Check {
            owner: t.id,
            stop: stop.clone(),
            reply: rx,
        });
        let wake = ctx.clone();
        thread::spawn(move || {
            let (done, wait) = mpsc::channel();
            let timeout = stop.clone();
            thread::spawn(move || {
                if let Err(mpsc::RecvTimeoutError::Timeout) =
                    wait.recv_timeout(Duration::from_secs(45))
                {
                    timeout.store(true, Ordering::Release)
                }
            });
            let result = redgit::actions::background_fetch(&root, &remote, &branch, &env, &stop);
            let _ = done.send(());
            let _ = tx.send(result);
            wake.request_repaint();
        });
        ctx.request_repaint_after(Duration::from_millis(350));
    }
}
