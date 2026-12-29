use super::*;
use std::{sync::mpsc, thread};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Checked,
    Updated,
    Failed,
}

impl Outcome {
    fn description(self) -> &'static str {
        match self {
            Self::Checked => "Upstream checked",
            Self::Updated => "Tracking branch updated",
            Self::Failed => "Background check failed. Use Fetch for details",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stage {
    phase: &'static str,
    percent: Option<u8>,
}

impl Stage {
    // Never put raw transport messages, URLs or authentication errors in the title bar.
    fn parse(chunk: &str) -> Option<Self> {
        chunk.lines().rev().find_map(|line| {
            let (phase, percent, _) = progress::phase_info(line);
            let phase = match phase {
                "Enumerating objects" => "Enumerating",
                "Counting objects" => "Counting",
                "Compressing objects" => "Compressing",
                "Receiving objects" => "Receiving",
                "Resolving deltas" => "Resolving",
                "Fetched refs" => "Updating refs",
                _ => return None,
            };
            Some(Self { phase, percent })
        })
    }
}

enum Event {
    Progress(Stage),
    Done(Result<bool, String>),
}

pub(super) struct Check {
    owner: usize,
    cancelled: bool,
    stop: Arc<AtomicBool>,
    reply: mpsc::Receiver<Event>,
    stage: Stage,
}

impl Check {
    pub(super) fn running_for(&self, tab: &Tab) -> bool {
        self.owner == tab.id && !self.cancelled && !tab.busy()
    }

    fn poll(&mut self) -> Option<Result<bool, String>> {
        loop {
            match self.reply.try_recv() {
                Ok(Event::Progress(stage)) => self.stage = stage,
                Ok(Event::Done(result)) => return Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return Some(Err("Fetch interrupted".into()));
                }
                Err(mpsc::TryRecvError::Empty) => return None,
            }
        }
    }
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
        if let Some((at, result)) = self.remote_result {
            let msg = result.description();
            return format!("Fetch · {msg} · {} min ago", at.elapsed().as_secs() / 60);
        }
        format!("Fetch · check active upstream every {minutes} min")
    }
    pub(super) fn fetch_status(
        &self,
        check: Option<&Check>,
        enabled: bool,
    ) -> Option<FetchStatus<'_>> {
        if !enabled || self.busy() {
            return None;
        }
        let (started, target) = self.checked.as_ref()?;
        if let Some(check) = check.filter(|c| c.running_for(self)) {
            return Some(FetchStatus {
                target,
                since: *started,
                stage: check.stage,
                outcome: None,
            });
        }
        let (finished, outcome) = self.remote_result?;
        let status = FetchStatus {
            target,
            since: finished,
            stage: Stage::default(),
            outcome: Some(outcome),
        };
        (finished.elapsed() < status.hold()).then_some(status)
    }
}

pub(super) struct FetchStatus<'a> {
    target: &'a str,
    since: Instant,
    stage: Stage,
    outcome: Option<Outcome>,
}

impl FetchStatus<'_> {
    fn hold(&self) -> Duration {
        Duration::from_millis(if self.outcome == Some(Outcome::Failed) {
            3000
        } else {
            1600
        })
    }

    pub(super) fn tooltip(&self) -> String {
        match self.outcome {
            Some(result) => format!("{} · {}", result.description(), self.target),
            None => {
                let stage = if self.stage.phase.is_empty() {
                    "Waiting for Git"
                } else {
                    self.stage.phase
                };
                format!(
                    "Background fetch · {}\n{stage} · {}s",
                    self.target,
                    self.since.elapsed().as_secs()
                )
            }
        }
    }

    pub(super) fn paint(&self, ui: &Ui, rect: Rect, p: Palette, motion: bool) {
        let age = self.since.elapsed();
        let (prefix, color) = match self.outcome {
            Some(Outcome::Checked) => ("Checked", p.muted),
            Some(Outcome::Updated) => ("Updated", p.green),
            Some(Outcome::Failed) => ("Fetch failed", p.gold),
            None => ("Fetching", p.blue),
        };
        let label = if let Some(percent) = self.stage.percent {
            format!("{} {percent}% · {}", self.stage.phase, self.target)
        } else {
            format!("{prefix} · {}", self.target)
        };
        let mut job =
            egui::text::LayoutJob::simple_singleline(label, FontId::proportional(11.5), color);
        job.wrap.max_width = rect.width() - 20.;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let paint = ui.painter().with_clip_rect(ui.clip_rect().intersect(rect));
        let galley = paint.layout_job(job);
        let center = pos2(rect.center().x, rect.top() + 27.5);
        paint.galley(center - galley.size() * 0.5, galley, color);
        if self.outcome.is_some() {
            ui.ctx()
                .request_repaint_after(self.hold().saturating_sub(age));
            return;
        }
        if !motion && self.stage.percent.is_none() {
            return;
        }
        let track = box_at(
            rect.left() + 14.,
            rect.bottom() - 3.5,
            rect.width() - 28.,
            2.,
        );
        paint.rect_filled(track, 1, p.line);
        let (offset, amount) = if let Some(percent) = self.stage.percent {
            (0., percent as f32 / 100.)
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(33));
            ((1. - (age.as_secs_f32() * 4.).cos()) * 0.35, 0.30)
        };
        paint.rect_filled(
            box_at(
                track.left() + offset * track.width(),
                track.top(),
                amount * track.width(),
                track.height(),
            ),
            1,
            color,
        );
    }
}

impl App {
    pub(super) fn background(&mut self, ctx: &Context) {
        if self.preview.is_some() {
            return;
        }
        let interval = self.cfg.fetch_minutes;
        if let Some(check) = &mut self.check {
            let tab = self.tabs.iter_mut().find(|t| t.id == check.owner);
            if interval == 0 || tab.as_ref().is_none_or(|t| t.busy()) {
                check.cancelled = true;
                check.stop.store(true, Ordering::Release);
            }
            match check.poll() {
                None => {
                    ctx.request_repaint_after(Duration::from_millis(350));
                    return;
                }
                Some(result) => {
                    if let Some(t) = tab
                        && !check.cancelled
                    {
                        let outcome = match result {
                            Ok(true) => {
                                t.read(&self.pool, Read::Refs);
                                t.history(&self.pool);
                                Outcome::Updated
                            }
                            Ok(false) => Outcome::Checked,
                            Err(_) => Outcome::Failed,
                        };
                        let description = outcome.description();
                        t.remote_result = Some((Instant::now(), outcome));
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
        t.remote_result = None;
        let root = t.root.clone();
        let env = t.profile.as_ref().map(Profile::env).unwrap_or_default();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.check = Some(Check {
            owner: t.id,
            cancelled: false,
            stop: stop.clone(),
            reply: rx,
            stage: Stage::default(),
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
            let result =
                redgit::actions::background_fetch(&root, &remote, &branch, &env, &stop, |chunk| {
                    if let Some(stage) = Stage::parse(&chunk) {
                        let _ = tx.send(Event::Progress(stage));
                        wake.request_repaint();
                    }
                });
            let _ = done.send(());
            let _ = tx.send(Event::Done(result));
            wake.request_repaint();
        });
        ctx.request_repaint_after(Duration::from_millis(350));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toolbar(app: &mut App, ctx: &Context, width: f32) -> Vec<String> {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(box_at(0., 0., width, 600.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.chrome(ui, ui.max_rect());
                });
            },
        );
        let area = app.progress_rect;
        output
            .shapes
            .into_iter()
            .filter_map(|item| {
                if let Shape::Text(text) = item.shape
                    && area.contains(text.pos + text.galley.size() * 0.5)
                {
                    let bounds = Rect::from_min_size(text.pos, text.galley.size());
                    assert!(
                        area.contains_rect(bounds),
                        "text escaped repository pill: {bounds:?} vs {area:?}"
                    );
                    Some(text.galley.job.text.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn background_pill_is_scoped_to_its_tab_and_restores_the_branch() {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let mut app = App::start(&ctx, vec![], None);
        let t = &mut app.tabs[0];
        t.name = "Orchid".into();
        t.ready = true;
        t.refs.branch = "dev".into();
        t.checked = Some((Instant::now(), "origin/dev".into()));
        let (tx, rx) = mpsc::channel();
        app.check = Some(Check {
            owner: t.id,
            cancelled: false,
            reply: rx,
            stop: Arc::new(AtomicBool::new(false)),
            stage: Stage::default(),
        });
        assert_eq!(
            toolbar(&mut app, &ctx, 1280.),
            ["Orchid", "Fetching · origin/dev"]
        );
        assert!(!app.tabs[0].busy());
        app.blank();
        app.tabs[1].ready = true;
        app.tabs[1].name = "Other".into();
        app.tabs[1].refs.branch = "main".into();
        assert_eq!(toolbar(&mut app, &ctx, 1280.), ["Other", "main"]);
        app.active = 0;
        let stage =
            Stage::parse("remote: Counting objects: 100% (40/40)\nReceiving objects: 42% (17/40)")
                .unwrap();
        tx.send(Event::Progress(stage)).unwrap();
        app.background(&ctx);
        app.cfg.motion = false;
        assert_eq!(
            toolbar(&mut app, &ctx, 900.),
            ["Orchid", "Receiving 42% · origin/dev"]
        );
        app.tabs[0].checked.as_mut().unwrap().1 = "origin/feature/".repeat(12);
        let long = toolbar(&mut app, &ctx, 900.);
        assert!(long[1].starts_with("Receiving 42%"));
        app.tabs[0].checked.as_mut().unwrap().1 = "origin/dev".into();
        tx.send(Event::Done(Ok(false))).unwrap();
        app.background(&ctx);
        assert_eq!(
            toolbar(&mut app, &ctx, 1280.),
            ["Orchid", "Checked · origin/dev"]
        );
        app.tabs[0].remote_result.as_mut().unwrap().0 = Instant::now() - Duration::from_secs(5);
        assert_eq!(toolbar(&mut app, &ctx, 1280.), ["Orchid", "dev"]);
        app.tabs[0].remote_result = Some((Instant::now(), Outcome::Failed));
        assert_eq!(
            toolbar(&mut app, &ctx, 1280.),
            ["Orchid", "Fetch failed · origin/dev"]
        );
        app.cfg.fetch_minutes = 0;
        assert_eq!(toolbar(&mut app, &ctx, 1280.), ["Orchid", "dev"]);
    }

    #[test]
    fn only_known_git_progress_can_be_displayed() {
        assert!(Stage::parse("remote: Unexpected message: 42%").is_none());
        assert!(Stage::parse("fatal: private details").is_none());
        assert_eq!(
            Stage::parse("remote: Receiving objects: 102%")
                .unwrap()
                .percent,
            None
        );
        assert_eq!(
            Stage::parse("Resolving deltas: 45% (9/20)")
                .unwrap()
                .percent,
            Some(45)
        );
    }
}
