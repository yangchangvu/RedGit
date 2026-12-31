//! Headless mouse and keyboard checks exercise the same layout used on Windows.
use super::*;
use std::{fs, process::Command, thread};
fn fixture_command() -> Command {
    let mut cmd = Command::new(redgit::read_git_exe());
    // Isolate Git from the parent console exactly as the desktop app does.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.env("GIT_ALLOW_PROTOCOL", "file");
    cmd
}
fn frame(app: &mut App, ctx: &Context, events: Vec<Event>) {
    let input = RawInput {
        screen_rect: Some(box_at(0., 0., 1280., 720.)),
        events,
        ..Default::default()
    };
    let painted = ctx.run(input, |ctx| {
        app.receive(ctx);
        if app.dialog.is_none() {
            app.shortcuts(ctx);
        }
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| app.content(ui, ui.max_rect()));
        app.windows(ctx);
        app.dispatch(ctx);
    });
    assert!(
        !ctx.tessellate(painted.shapes, painted.pixels_per_point)
            .is_empty()
    );
}
fn click(app: &mut App, ctx: &Context, x: f32, y: f32) {
    let pos = pos2(x, y);
    frame(app, ctx, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
        )
    }
    frame(app, ctx, vec![]);
}
fn until(app: &mut App, ctx: &Context, check: impl Fn(&Tab) -> bool) {
    let start = Instant::now();
    loop {
        frame(app, ctx, vec![]);
        let t = &app.tabs[app.active];
        if check(t) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(9),
            "Timeout. {:?} {}",
            t.pending,
            t.errors
        );
        thread::sleep(Duration::from_millis(1))
    }
}
#[test]
fn desktop_mouse_git_and_cache() {
    let root = std::env::temp_dir().join(format!(
        "redgit-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let out = fixture_command()
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("none"))
            .args([
                "-c",
                "user.name=UI Test",
                "-c",
                "user.email=ui@example.invalid",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {:?} {:?} {:?}",
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    for i in 0..10 {
        fs::write(
            root.join("app.ini"),
            format!(
                "[workspace]\nrevision = {i}\nlayout = compact\n#{}\n",
                "x".repeat(i)
            ),
        )
        .unwrap();
        git(&["add", "app.ini"]);
        git(&["commit", "-m", &format!("Commit {i}")]);
    }
    fs::write(
        root.join("app.ini"),
        "[workspace]\nrevision = 11\nlayout = compact\n",
    )
    .unwrap();
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![root.clone()], None);
    until(&mut app, &ctx, |t| {
        t.detail.is_some() && t.changes.len() == 1 && !t.pending[2]
    });
    click(&mut app, &ctx, 380., 461.);
    assert!(app.tabs[0].panel == Panel::Changes);
    until(&mut app, &ctx, |t| t.view.is_some());
    let mut cold = vec![];
    let mut warm = vec![];
    for pass in 0..3 {
        for i in 1..=8 {
            let sha = app.tabs[0].commits[i].sha.clone();
            let now = Instant::now();
            click(&mut app, &ctx, 427., 150. + 24. * i as f32);
            assert_eq!(app.tabs[0].sha, sha);
            until(&mut app, &ctx, |t| {
                t.file.as_ref().is_some_and(|f| f.sha == sha) && t.view.is_some()
            });
            let ms = now.elapsed().as_secs_f64() * 1000.;
            if pass == 0 {
                cold.push(ms)
            } else {
                warm.push(ms)
            }
        }
    }
    for (label, mut t) in [("uncached", cold), ("cached", warm)] {
        t.sort_by(f64::total_cmp);
        println!(
            "selection → diff ({label}, n={}): median {:.2} ms, max {:.2} ms",
            t.len(),
            (t[t.len() / 2 - 1] + t[t.len() / 2]) / 2.,
            t.last().unwrap()
        );
    }
    let older = app.tabs[0].commits[6].sha.clone();
    let newer = app.tabs[0].commits[1].sha.clone();
    app.tabs[0].select(&app.pool, format!("{older}..{newer}"));
    until(&mut app, &ctx, |t| t.view.is_some());
    assert_eq!(
        app.tabs[0].detail.as_ref().unwrap().changes[0].path,
        "app.ini"
    );
    assert_eq!(
        app.tabs[0].file.as_ref().unwrap().sha,
        format!("{older}..{newer}")
    );
    app.tabs[0].detail_cache.clear();
    app.tabs[0].cache.clear();
    for i in 0..9 {
        let sha = app.tabs[0].commits[i].sha.clone();
        app.tabs[0].select(&app.pool, sha);
    }
    until(&mut app, &ctx, |t| t.view.is_some());
    assert_eq!(app.tabs[0].detail.as_ref().unwrap().message, "Commit 1");
    click(&mut app, &ctx, 103., 163.);
    assert!(app.tabs[0].page == Page::Local);
    click(&mut app, &ctx, 346., 191.);
    until(&mut app, &ctx, |t| t.view.is_some());
    assert!(app.tabs[0].selected.contains("app.ini"));
    let diff_ptr = |t: &Tab| match &t.view {
        Some(Preview::Diff(v, _)) => std::ptr::from_ref(&**v),
        _ => panic!("missing text diff"),
    };
    let original = diff_ptr(&app.tabs[0]);
    app.tabs[0].load_panel(&app.pool);
    assert_eq!(
        diff_ptr(&app.tabs[0]),
        original,
        "never blank a diff during refresh"
    );
    until(&mut app, &ctx, |t| !t.pending[6]);
    assert_eq!(
        diff_ptr(&app.tabs[0]),
        original,
        "unchanged content must retain the same view"
    );
    assert!(
        !app.tabs[0].busy(),
        "A single selection must not stage the file"
    );
    click(&mut app, &ctx, 500., 164.);
    until(&mut app, &ctx, |t| !t.busy() && t.changes[0].index == 'M');
    click(&mut app, &ctx, 278., 96.);
    assert_eq!(app.tabs.len(), 2);
    let tab = &mut app.tabs[1];
    tab.ready = true;
    tab.name = "Large repository".into();
    tab.page = Page::Local;
    tab.changes = (0..12478)
        .map(|i| Change {
            path: format!("assets/scene-{:03}/item-{i:05}.bin", i / 240),
            index: ' ',
            worktree: '?',
            ..Default::default()
        })
        .collect();
    let start = Instant::now();
    tab.rebuild(true);
    println!("12,478 tree rows: {:?}", start.elapsed());
    let mut times = vec![];
    for i in 0..24 {
        let now = Instant::now();
        app.cmds.push(Cmd::Activate(i % 2));
        app.dispatch(&ctx);
        frame(&mut app, &ctx, vec![]);
        if i >= 4 {
            times.push(now.elapsed().as_secs_f64() * 1000.)
        }
    }
    times.sort_by(f64::total_cmp);
    println!(
        "tab switch → tessellation n=20: median {:.2} ms, max {:.2} ms",
        (times[9] + times[10]) / 2.,
        times.last().unwrap()
    );
    click(&mut app, &ctx, 100., 96.);
    assert_eq!(app.active, 0);
    assert!(app.tabs[0].page == Page::Local);
    click(&mut app, &ctx, 98., 189.);
    assert!(
        app.tabs[0].page == Page::History,
        "err {} active {} popup {} modal {}",
        app.tabs[0].errors,
        app.active,
        app.popup.is_some(),
        app.dialog.is_some()
    );
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn push_from_toolbar_to_progress_uses_local_remote() {
    let root = std::env::temp_dir().join(format!(
        "redgit-toolbar-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let out = fixture_command()
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("none"))
            .args([
                "-c",
                "user.name=UI Test",
                "-c",
                "user.email=ui@example.invalid",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?} {:?} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q", "-b", "main", "local"]);
    git(&["init", "-q", "--bare", "-b", "main", "remote.git"]);
    git(&["-C", "local", "config", "core.hooksPath", ".git/hooks"]);
    git(&["-C", "local", "commit", "--allow-empty", "-m", "Preview"]);
    git(&["-C", "local", "remote", "add", "origin", "../remote.git"]);
    fs::create_dir_all(root.join("local/.git/hooks")).unwrap();
    fs::write(
        root.join("local/.git/hooks/pre-push"),
        "#!/bin/sh\necho 'Checking files:  34% (34/100)' >&2\nsleep 1\n",
    )
    .unwrap();
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![root.join("local")], None);
    until(&mut app, &ctx, |t| {
        t.ready && !t.pending[2] && t.detail.is_some()
    });
    let button = app.toolbar_buttons[2];
    click(&mut app, &ctx, button.center().x, button.center().y);
    assert!(app.dialog.is_some());
    assert_eq!(app.dialog_anchor, button);
    for _ in 0..14 {
        frame(&mut app, &ctx, vec![])
    }
    frame(
        &mut app,
        &ctx,
        vec![Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(app.dialog.is_none() && app.tabs[0].busy());
    until(&mut app, &ctx, |t| t.progress.contains("34%"));
    let slot = app.progress_rect.center();
    click(&mut app, &ctx, slot.x, slot.y);
    assert!(app.tabs[0].busy());
    until(&mut app, &ctx, |t| !t.busy());
    assert_eq!(app.tabs[0].log.len(), 1);
    assert!(
        app.tabs[0].log[0].contains("Done"),
        "{}",
        app.tabs[0].log[0]
    );
    assert_eq!(
        git(&["-C", "local", "rev-parse", "HEAD"]),
        git(&["-C", "remote.git", "rev-parse", "HEAD"])
    );
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn manager_toolbar_action_fits_at_minimum_and_normal_widths() {
    for (w, h) in [(900., 540.), (1280., 720.)] {
        let ctx = Context::default();
        crate::style::fonts(&ctx);
        let mut app = App::start(&ctx, vec![], None);
        let input = || RawInput {
            screen_rect: Some(box_at(0., 0., w, h)),
            ..Default::default()
        };
        let paint = |app: &mut App, input: RawInput| {
            ctx.run(input, |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.content(ui, ui.max_rect());
                });
            })
        };
        let layout = paint(&mut app, input());
        let center = layout
            .shapes
            .iter()
            .find_map(|shape| {
                if let Shape::Text(t) = &shape.shape
                    && t.galley.text() == "Open folder…"
                {
                    Some(t.pos + t.galley.size() / 2.)
                } else {
                    None
                }
            })
            .expect("Open folder action");
        let mut hover = input();
        hover.events.push(Event::PointerMoved(center));
        let hovered = paint(&mut app, hover);
        let edge = hovered
            .shapes
            .iter()
            .find_map(|s| {
                if let Shape::Rect(rect) = &s.shape
                    && rect.rect.contains(center)
                    && (rect.rect.width() - 133.).abs() < 1.
                    && rect.fill == rgb(0x105cad)
                {
                    Some((s.clip_rect, rect.rect.expand(1.5)))
                } else {
                    None
                }
            })
            .expect("Open folder hover state");
        assert!(
            edge.0.contains_rect(edge.1),
            "clip {:?} cuts {:?}",
            edge.0,
            edge.1
        );
    }
}

#[test]
fn idle_open_first_page_fetch_and_detached_recovery() {
    let root = std::env::temp_dir().join(format!(
        "redgit-upstream-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let result = fixture_command()
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("none"))
            .args([
                "-c",
                "user.email=unit@example.invalid",
                "-c",
                "user.name=Test",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8_lossy(&result.stdout).trim().to_string()
    };
    git(&["init", "-b", "main", "origin"]);
    git(&["-C", "origin", "commit", "--allow-empty", "-m", "First"]);
    git(&["clone", "origin", "local"]);
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![root.join("local")], None);
    app.cfg.watch = false;
    until(&mut app, &ctx, |t| {
        t.ready && !t.pending[2] && t.detail.is_some()
    });
    assert_eq!(app.tabs.len(), 1);
    let first = app.tabs[0].sha.clone();
    git(&[
        "-C",
        "origin",
        "commit",
        "--allow-empty",
        "-m",
        "Remote change",
    ]);
    app.tabs[0].opened = Some(Instant::now() - Duration::from_secs(5));
    app.cfg.fetch_minutes = 0;
    app.background(&ctx);
    assert!(app.check.is_none());
    app.cfg.fetch_minutes = 5;
    app.background(&ctx);
    assert!(app.check.is_some());
    let start = Instant::now();
    while app.tabs[0].refs.behind != 1 || app.tabs[0].commits.len() != 2 {
        frame(&mut app, &ctx, vec![]);
        app.background(&ctx);
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "background fetch failed: {:?}",
            app.tabs[0].log
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.tabs[0].sha, first);
    assert_eq!(git(&["-C", "local", "rev-parse", "HEAD"]), first);
    assert_eq!(app.tabs[0].log.len(), 1);
    assert!(app.check.is_none());
    assert_eq!(
        app.tabs[0].remote_result.unwrap().1,
        upstream::Outcome::Updated
    );
    app.background(&ctx);
    assert!(
        app.check.is_none(),
        "the same tab must respect its fetch interval"
    );
    // A real fast-forward and a subsequent no-op must not clear the
    // previously selected commit, scroll position, search, or details.
    let detail = app.tabs[0].detail.clone().unwrap();
    app.tabs[0].search = true;
    app.tabs[0].history_filter = "First".into();
    app.tabs[0].history(&app.pool);
    until(&mut app, &ctx, |t| !t.pending[3]);
    for changed in [true, false] {
        let seq = app.tabs[0].seq[3];
        app.cmds.push(Cmd::Action(Action::Pull, String::new()));
        app.dispatch(&ctx);
        for _ in 0..26 {
            frame(&mut app, &ctx, vec![]);
        }
        let key = |pressed| Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(&mut app, &ctx, vec![key(true), key(false)]);
        assert!(app.tabs[0].busy());
        until(&mut app, &ctx, |t| {
            assert_eq!(t.sha, first);
            assert!(t.search && t.history_filter == "First");
            assert!(t.detail.as_ref().is_some_and(|v| Arc::ptr_eq(v, &detail)));
            !t.busy() && t.network_settle.is_none() && !t.pending.iter().any(|x| *x)
        });
        assert_eq!(app.tabs[0].errors, "");
        assert_eq!(app.tabs[0].seq[3] - seq, u64::from(changed));
    }
    assert_eq!(
        git(&["-C", "local", "rev-parse", "HEAD"]),
        git(&["-C", "origin", "rev-parse", "HEAD"])
    );
    app.tabs[0].clear_filters(&app.pool);
    git(&["-C", "local", "switch", "--detach", "HEAD"]);
    app.tabs[0].refresh(&app.pool);
    until(&mut app, &ctx, |t| {
        t.refs.branch == "HEAD" && !t.pending.iter().any(|b| *b)
    });
    assert_eq!(app.tabs[0].return_branch(), "main");
    app.cmds.push(Cmd::Action(Action::Pull, String::new()));
    app.dispatch(&ctx);
    assert!(app.dialog.is_some() && !app.tabs[0].busy());
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn initial_history_is_bounded_and_expands_without_tab_switch() {
    let ctx = Context::default();
    let pool = Pool::new(ctx.clone());
    let mut tab = Tab {
        limit: 20000,
        root: std::env::temp_dir().join("redgit-no-such-directory"),
        ..Tab::default()
    };
    tab.history(&pool);
    assert!(tab.first_page);
    let commits = (0..128)
        .map(|i| Commit {
            sha: format!("{i:040x}"),
            ..Default::default()
        })
        .collect();
    tab.apply(Data::History(commits), &pool, &mut Config::default(), &ctx);
    assert!(!tab.first_page);
    assert!(tab.pending[3]);
    assert_eq!(tab.commits.len(), 128);
    assert_eq!(tab.seq[3], 2);
}

#[test]
fn title_shortcut_opens_preferences_without_a_second_menu() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, 1072., 16.);
    assert!(app.popup == Some(Popup::Preferences));
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[test]
fn menu_bar_hover_changes_roots_only_while_open() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    let tick = |app: &mut App, events: Vec<Event>| {
        let mut roots = None;
        let _ = ctx.run(
            RawInput {
                screen_rect: Some(box_at(0., 0., 1280., 720.)),
                events,
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    app.content(ui, ui.max_rect());
                    roots = ui
                        .data(|d| d.get_temp::<[(Rect, Id); 5]>(ui.id().with("root-menu-layout")));
                });
            },
        );
        roots.unwrap()
    };
    let roots = tick(&mut app, vec![]);
    let hover = |i: usize| Event::PointerMoved(roots[i].0.center());
    let button = |i: usize, pressed| Event::PointerButton {
        pos: roots[i].0.center(),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let active = || {
        roots
            .iter()
            .position(|(_, id)| egui::Popup::is_id_open(&ctx, *id))
    };
    tick(&mut app, vec![hover(3)]);
    assert_eq!(active(), None);
    tick(&mut app, vec![button(3, true)]);
    tick(&mut app, vec![button(3, false)]);
    assert_eq!(active(), Some(3));
    for i in [2, 1, 0, 4, 3] {
        tick(&mut app, vec![hover(i)]);
        assert_eq!(active(), Some(i));
    }
    tick(
        &mut app,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    tick(&mut app, vec![hover(0)]);
    assert_eq!(active(), None);
    let unrelated = Id::new("other-dropdown");
    egui::Popup::open_id(&ctx, unrelated);
    tick(&mut app, vec![hover(1)]);
    assert_eq!(active(), None);
}

#[test]
fn sidebar_stash_click_reveals_commit_and_survives_renumbering() {
    let root = std::env::temp_dir().join(format!(
        "redgit-stash-ui-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&root).unwrap();
    let git = |args: &[&str]| {
        let out = fixture_command()
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("none"))
            .args([
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgSign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "--allow-empty", "-m", "base"]);
    fs::write(root.join("asset.txt"), "preserved\n").unwrap();
    git(&["stash", "push", "-u", "-m", "Shelved art"]);
    for n in 0..20 {
        git(&["commit", "--allow-empty", "-m", &format!("row {n}")]);
    }
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![root.clone()], None);
    until(&mut app, &ctx, |t| t.commits.len() == 22 && !t.pending[3]);
    assert_eq!(app.tabs[0].commit_count, 21);
    let original = app.tabs[0].refs.stashes[0].sha.clone();
    app.tabs[0].switch(&app.pool, Page::Local);
    let locate = |app: &mut App, label: &str| {
        let output = ctx.run(
            RawInput {
                screen_rect: Some(box_at(0., 0., 1280., 720.)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ctx, |ui| app.content(ui, ui.max_rect()));
            },
        );
        output
            .shapes
            .iter()
            .find_map(|shape| {
                if let Shape::Text(t) = &shape.shape
                    && t.galley.job.text == label
                {
                    Some(t.pos + t.galley.rect.size() * 0.5)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| panic!("Missing visible label {label}"))
    };
    let point = locate(&mut app, "Shelved art");
    assert!(point.x < 246.);
    click(&mut app, &ctx, point.x, point.y);
    until(&mut app, &ctx, |t| t.sha == original && t.detail.is_some());
    let t = &app.tabs[0];
    assert!(t.page == Page::History && t.panel == Panel::Commit);
    assert_eq!(t.detail.as_ref().unwrap().changes[0].path, "asset.txt");
    let chip = locate(&mut app, "stash@{0}");
    assert!(
        chip.x > 246. && chip.y < 455.,
        "graph did not scroll to the stash: {chip:?}"
    );
    frame(
        &mut app,
        &ctx,
        vec![Event::Key {
            key: Key::Delete,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    );
    assert!(
        app.dialog.is_some() && !app.tabs[0].busy(),
        "Delete must ask before removing a stash"
    );
    app.dialog = None;
    fs::write(root.join("second.txt"), "another\n").unwrap();
    git(&["stash", "push", "-u", "-m", "Another edit"]);
    app.tabs[0].refresh(&app.pool);
    until(&mut app, &ctx, |t| {
        t.refs.stashes.len() == 2 && !t.pending[3]
    });
    assert_eq!(app.tabs[0].sha, original);
    assert_eq!(app.tabs[0].selected_stash().unwrap().refs, "stash@{1}");
    git(&["stash", "drop", "stash@{1}"]);
    app.tabs[0].refresh(&app.pool);
    until(&mut app, &ctx, |t| {
        t.refs.stashes.len() == 1 && !t.pending.iter().any(|busy| *busy) && t.detail.is_some()
    });
    assert_ne!(app.tabs[0].sha, original);
    assert!(app.tabs[0].commits.iter().all(|c| c.sha != original));
    drop(app);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn plus_opens_one_searchable_manager_and_enter_reuses_open_tabs() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    let root = std::env::temp_dir().join("redgit-ui-manager");
    app.cfg.recent = vec![
        root.join("Orchid"),
        root.join("Harbor"),
        root.join("Asset Browser"),
    ];
    let t = &mut app.tabs[0];
    t.ready = true;
    t.name = "Harbor".into();
    t.root = root.join("Harbor");
    frame(&mut app, &ctx, vec![]);
    click(&mut app, &ctx, 277., 96.);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.active, 1);
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![Event::Text("harbor".into())]);
    assert_eq!(app.manager.search, "harbor");
    assert_eq!(app.manager.selected.as_ref(), Some(&root.join("Harbor")));
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    frame(&mut app, &ctx, vec![key(Key::Enter)]);
    assert_eq!(app.active, 0);
    assert_eq!(app.tabs.len(), 2);
    app.cmds.push(Cmd::New);
    app.dispatch(&ctx);
    assert_eq!(app.active, 1);
    assert_eq!(app.tabs.len(), 2);
    frame(&mut app, &ctx, vec![]);
    assert!(app.manager.search.is_empty());
    frame(&mut app, &ctx, vec![key(Key::ArrowDown)]);
    assert_eq!(
        app.manager.selected.as_ref(),
        Some(&root.join("Asset Browser"))
    );
    frame(&mut app, &ctx, vec![key(Key::ArrowUp)]);
    assert_eq!(app.manager.selected.as_ref(), Some(&root.join("Harbor")));
}

#[test]
fn close_catches_a_fast_click_on_the_last_pixel_without_resizing() {
    for (width, height, scale) in [
        (900., 540., 1.),
        (1280., 720., 1.25),
        (1280., 720., 1.5),
        (960., 540., 2.),
    ] {
        for maximized in [false, true] {
            let ctx = Context::default();
            crate::style::fonts(&ctx);
            let mut app = App::start(&ctx, vec![], None);
            let mut tick = |events| {
                let mut input = RawInput {
                    screen_rect: Some(box_at(0., 0., width, height)),
                    events,
                    ..Default::default()
                };
                let viewport = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
                viewport.maximized = Some(maximized);
                viewport.native_pixels_per_point = Some(scale);
                let output = ctx.run(input, |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        let bounds = ui.max_rect();
                        app.content(ui, bounds);
                        app.resize(ctx, bounds);
                    });
                });
                output.viewport_output[&ViewportId::ROOT].commands.clone()
            };
            let button = |pos, pressed| Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            };
            let last = width - 1. / scale;
            for pos in [
                pos2(last, 0.),
                pos2(last, 16.),
                pos2(width - 26., 0.),
                pos2(width - 51., 32.),
                pos2(width - 26., 16.),
            ] {
                tick(vec![Event::PointerMoved(pos2(150., 360.))]);
                // The pointer can move from the work area to the corner and click
                // before the next frame, with no prior hover on the button.
                let commands = tick(vec![
                    Event::PointerMoved(pos),
                    button(pos, true),
                    button(pos, false),
                ]);
                assert_eq!(
                    commands
                        .iter()
                        .filter(|cmd| matches!(cmd, ViewportCommand::Close))
                        .count(),
                    1,
                    "click at {pos:?} scale {scale}, maximized {maximized}: {commands:?}"
                );
                assert!(
                    !commands
                        .iter()
                        .any(|cmd| matches!(cmd, ViewportCommand::BeginResize(_)))
                );
            }
            let maximize = pos2(width - 54., 16.);
            let commands = tick(vec![
                Event::PointerMoved(maximize),
                button(maximize, true),
                button(maximize, false),
            ]);
            assert!(commands.iter().any(
                |cmd| matches!(cmd, ViewportCommand::Maximized(value) if *value != maximized)
            ));
            assert!(
                !commands
                    .iter()
                    .any(|cmd| matches!(cmd, ViewportCommand::Close))
            );
            let grip = pos2(last, 38.);
            let commands = tick(vec![
                Event::PointerMoved(grip),
                button(grip, true),
                button(grip, false),
            ]);
            assert_eq!(
                commands.iter().any(|cmd| matches!(
                    cmd,
                    ViewportCommand::BeginResize(ResizeDirection::NorthEast)
                )),
                !maximized
            );
            assert!(
                !commands
                    .iter()
                    .any(|cmd| matches!(cmd, ViewportCommand::Close))
            );
            let edge = pos2(last, 90.);
            let commands = tick(vec![Event::PointerMoved(edge), button(edge, true)]);
            assert_eq!(
                commands
                    .iter()
                    .any(|cmd| matches!(cmd, ViewportCommand::BeginResize(ResizeDirection::East))),
                !maximized
            );
            assert!(
                !commands
                    .iter()
                    .any(|cmd| matches!(cmd, ViewportCommand::Close))
            );
        }
    }
}

#[test]
fn quick_launch_keys_switch_tabs_and_dispatch_commands_once() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    crate::style::setup(&ctx, true, false);
    app.cfg.motion = false;
    app.palette = Palette::new(true);
    for name in ["Harbor", "Orchid", "Atlas"] {
        if app.tabs.last().unwrap().ready {
            app.blank();
        }
        let t = &mut app.tabs[app.active];
        t.name = name.into();
        t.ready = true;
        t.root = std::env::temp_dir().join(name);
    }
    let open = |app: &mut App| {
        app.cmds.push(Cmd::Quick);
        app.dispatch(&ctx);
        for _ in 0..3 {
            frame(app, &ctx, vec![]);
        }
    };
    let key = |app: &mut App, key| {
        let k = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        frame(app, &ctx, vec![k(true), k(false)]);
    };
    open(&mut app);
    assert!(app.popup == Some(Popup::Quick));
    key(&mut app, Key::ArrowDown);
    key(&mut app, Key::Enter);
    assert_eq!(app.active, 1);
    assert_eq!(app.tabs.len(), 3);
    assert!(app.popup.is_none());
    open(&mut app);
    frame(&mut app, &ctx, vec![Event::Text("@harbor".into())]);
    key(&mut app, Key::Enter);
    assert_eq!(app.active, 0);
    assert!(app.popup.is_none());
    open(&mut app);
    frame(&mut app, &ctx, vec![Event::Text("> preferences".into())]);
    key(&mut app, Key::Enter);
    assert!(app.popup == Some(Popup::Preferences));
    app.popup = None;
    open(&mut app);
    key(&mut app, Key::Tab);
    key(&mut app, Key::Tab);
    frame(&mut app, &ctx, vec![Event::Text("orchid".into())]);
    key(&mut app, Key::Enter);
    assert!(
        app.popup == Some(Popup::Quick),
        "a command-only query must not open a repository"
    );
    key(&mut app, Key::Tab);
    key(&mut app, Key::Enter);
    assert_eq!(app.active, 1);
    open(&mut app);
    key(&mut app, Key::Escape);
    assert!(app.popup.is_none());
    assert_eq!(app.tabs.len(), 3);
}

#[test]
fn app_theme_controls_edit_fields_overlays_and_history_on_an_opposite_system_theme() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    let t = &mut app.tabs[0];
    t.ready = true;
    t.commit_count = 630;
    t.refs.upstream = "origin/main".into();
    t.refs.branch = "main".into();
    for dark in [true, false, true] {
        let os = if dark { Theme::Light } else { Theme::Dark };
        let colors = Palette::new(dark);
        crate::style::setup(&ctx, dark, false);
        app.palette = colors;
        let screen = box_at(0., 0., 960., 600.);
        let run = |app: &mut App| {
            ctx.run(
                RawInput {
                    screen_rect: Some(screen),
                    system_theme: Some(os),
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        assert_eq!(ui.visuals().dark_mode, dark);
                        assert_eq!(ui.visuals().text_edit_bg_color(), colors.input);
                        assert_eq!(ui.visuals().text_color(), colors.text);
                        app.content(ui, ui.max_rect());
                    });
                    Dialog::overlay(ctx, "Test overlay", 450., true, |ui| {
                        assert_eq!(ui.visuals().dark_mode, dark);
                        assert_eq!(ui.visuals().window_fill(), colors.bg);
                        assert_eq!(ui.visuals().text_edit_bg_color(), colors.input);
                        ui.label("Test");
                        false
                    });
                },
            )
        };
        run(&mut app);
        let out = run(&mut app);
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| {
                if let Shape::Text(t) = &s.shape {
                    Some(t.galley.text())
                } else {
                    None
                }
            })
            .collect();
        assert!(labels.contains(&"630 commits"));
        assert!(!labels.contains(&"630"));
        assert!(!labels.contains(&"Current + upstream"));
    }
}

#[test]
fn switching_repos_keeps_the_view_and_not_the_draft() {
    let ctx = Context::default();
    let mut app = App::start(&ctx, vec![], None);
    assert!(app.cfg.keep_repo_view);
    for name in ["Alpha", "Beta"] {
        if app.tabs[app.active].ready {
            app.blank();
        }
        let tab = &mut app.tabs[app.active];
        tab.root = std::env::temp_dir().join(name);
        tab.ready = true;
        tab.message = format!("Draft in {name}");
        tab.description = format!("Notes from {name}");
        tab.history_filter = name.into();
    }
    let switch = |app: &mut App, i| {
        app.cmds.push(Cmd::Activate(i));
        app.dispatch(&ctx);
        assert_eq!(app.active, i);
    };
    app.tabs[1].page = Page::Local;
    switch(&mut app, 0);
    assert!(app.tabs[0].page == Page::Local);
    assert_eq!(
        app.tabs[0].commit_text(),
        "Draft in Alpha\n\nNotes from Alpha"
    );
    app.tabs[0].page = Page::History;
    app.tabs[0].panel = Panel::Changes;
    switch(&mut app, 1);
    assert!(app.tabs[1].page == Page::History && app.tabs[1].panel == Panel::Changes);
    app.tabs[1].panel = Panel::Tree;
    let alpha = app.tabs[0].root.clone();
    app.open(alpha.clone());
    assert!(app.tabs[0].panel == Panel::Tree);
    assert_eq!(app.tabs[0].history_filter, "Alpha");
    assert_eq!(
        app.tabs[1].commit_text(),
        "Draft in Beta\n\nNotes from Beta"
    );
    // A picker in between must preserve the chosen panel too.
    app.tabs[0].panel = Panel::Commit;
    app.new_manager();
    app.open(app.tabs[1].root.clone());
    assert!(app.tabs[1].panel == Panel::Commit);
    app.cfg.keep_repo_view = false;
    app.tabs[1].page = Page::Local;
    switch(&mut app, 0);
    assert!(app.tabs[0].page == Page::History && app.tabs[0].panel == Panel::Commit);
    switch(&mut app, 1);
    assert!(app.tabs[1].page == Page::Local);
}

#[test]
fn quick_launch_recovers_from_a_short_cached_popup() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    app.cfg.recent = (0..16)
        .map(|n| std::env::temp_dir().join(format!("sample-{n}")))
        .collect();
    app.tabs[0].ready = true;
    app.focus_query = true;
    for h in [540., 720., 540.] {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(box_at(0., 0., 900., h)),
                ..Default::default()
            },
            |ctx| {
                CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                    // Simulate a remembered height that left ~64 px for results.
                    let mut child =
                        ui.new_child(UiBuilder::new().max_rect(box_at(0., 0., 584., 106.)));
                    app.quick_window(&mut child);
                    assert!(child.min_rect().height() >= 440.);
                    assert!(child.min_rect().height() <= h - 32.);
                });
            },
        );
        assert!(out.shapes.iter().any(|s| matches!(&s.shape, Shape::Text(t) if t.galley.text()=="Commands" && s.clip_rect.contains(t.pos))));
    }
}

#[test]
fn git_error_stays_with_its_tab_and_requires_acknowledgement() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    crate::style::setup(&ctx, false, false);
    app.cfg.motion = false;
    app.tabs[0].ready = true;
    app.tabs[0].name = "Sandbox".into();
    let message = "Create branch · error: Your local changes would be overwritten by checkout:\n    scene.tscn\nAborting";
    app.tabs[0].errors = message.into();
    let draw = |app: &mut App, events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(box_at(0., 0., 960., 600.)),
                ..Default::default()
            },
            |ctx| app.windows(ctx),
        )
    };
    let enter = || Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    draw(&mut app, vec![enter()]);
    assert_eq!(app.tabs[0].errors, message);
    let out = draw(&mut app, vec![]);
    let labels = out
        .shapes
        .iter()
        .filter_map(|s| {
            if let Shape::Text(t) = &s.shape {
                Some(t.galley.text())
            } else {
                None
            }
        })
        .collect::<Vec<_>>();
    for label in [
        "Git error",
        "Create branch failed",
        "Copy details",
        "Local Changes",
        "OK",
    ] {
        assert!(labels.contains(&label), "{labels:?}");
    }
    assert!(labels.iter().any(|s| s.contains("\n    scene.tscn")));
    app.cmds.push(Cmd::Action(Action::Pull, String::new()));
    app.dispatch(&ctx);
    assert!(app.dialog.is_none());
    draw(&mut app, vec![enter()]);
    assert!(app.tabs[0].errors.is_empty());
}

#[test]
fn delete_on_unstaged_selection_opens_review_and_escape_keeps_files() {
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    crate::style::setup(&ctx, false, false);
    app.cfg.motion = false;
    let tab = &mut app.tabs[0];
    tab.page = Page::Local;
    tab.ready = true;
    for name in ["art/a.png", "art/b.png"] {
        tab.changes.push(Change {
            path: name.into(),
            worktree: '?',
            index: ' ',
            ..Default::default()
        });
        tab.selected.insert(name.into());
    }
    tab.rebuild(true);
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    frame(&mut app, &ctx, vec![key(Key::Delete)]);
    assert!(app.dialog.is_some());
    frame(&mut app, &ctx, vec![]);
    frame(&mut app, &ctx, vec![key(Key::Escape)]);
    assert!(app.dialog.is_none());
    assert!(!app.tabs[0].busy());
    assert_eq!(app.tabs[0].selected.len(), 2);
}

#[test]
fn pull_routes_a_saved_conflict_to_review_and_waits_for_confirmation() {
    let root = std::env::temp_dir().join(format!("redgit-scene-ui-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let out = fixture_command()
            .current_dir(&root)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("none"))
            .args([
                "-c",
                "user.name=Review",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "core.autocrlf=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            args[0] != "merge" || args[1] == "--quit",
            "{args:?}"
        );
        out.stdout
    };
    let name = "scene with spaces.scene";
    let path = root.join(name);
    git(&["init", "-q", "--template=", "-b", "main"]);
    fs::write(&path, "skin: blue\nanimation: idle\n").unwrap();
    git(&["add", name]);
    git(&["commit", "-qm", "base"]);
    git(&["switch", "-qc", "topic"]);
    fs::write(&path, "skin: red\nanimation: idle\n").unwrap();
    git(&["commit", "-qam", "skin"]);
    git(&["switch", "-q", "main"]);
    fs::write(&path, "skin: blue\nanimation: run\n").unwrap();
    git(&["commit", "-qam", "animation"]);
    git(&["merge", "--no-edit", "topic"]);
    git(&["merge", "--quit"]);
    let saved = "skin: red\nanimation: run\n";
    assert_eq!(
        super::resolve::suggestions(&root, name, &fs::read_to_string(&path).unwrap()).unwrap(),
        [Some(saved.to_owned())]
    );
    fs::write(&path, saved).unwrap();
    let before = git(&["ls-files", "-u"]);
    let ctx = Context::default();
    crate::style::fonts(&ctx);
    let mut app = App::start(&ctx, vec![], None);
    crate::style::setup(&ctx, false, false);
    let t = &mut app.tabs[0];
    t.ready = true;
    t.root = root.clone();
    t.changes = redgit::engine::status(&root).unwrap();
    assert!(t.changes[0].conflict);
    app.cmds.push(Cmd::Action(Action::Pull, String::new()));
    app.dispatch(&ctx);
    assert!(app.dialog.is_none() && !app.tabs[0].busy());
    let resolver = app.resolver.as_mut().unwrap();
    let mut draw = |events| {
        ctx.run(
            RawInput {
                events,
                screen_rect: Some(box_at(0., 0., 900., 540.)),
                ..Default::default()
            },
            |ctx| {
                resolver.show(ctx);
            },
        )
    };
    let start = Instant::now();
    let pos = loop {
        let frame = draw(vec![]);
        let text = |label: &str| {
            frame.shapes.iter().find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == label => Some(t.pos + t.galley.size() * 0.5),
                _ => None,
            })
        };
        if text("Ours").is_some()
            && text("Theirs").is_some()
            && let Some(pos) = text("Mark resolved")
        {
            break pos;
        }
        assert!(start.elapsed() < Duration::from_secs(8));
        thread::sleep(Duration::from_millis(12));
    };
    assert_eq!(git(&["ls-files", "-u"]), before);
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    draw(vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        draw(vec![Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        }]);
    }
    let job = resolver.take_resolution(&root).unwrap();
    job.run(&root, &AtomicBool::new(false), |_| {}, &[])
        .unwrap();
    assert!(git(&["ls-files", "-u"]).is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
    drop(app);
    fs::remove_dir_all(root).unwrap();
}
