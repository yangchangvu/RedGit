use super::*;
use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

struct Scratch {
    dir: PathBuf,
    env: Vec<(String, String)>,
}

impl Scratch {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("redgit-actions-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let env = [
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", ""),
            ("GIT_AUTHOR_NAME", "Test"),
            ("GIT_AUTHOR_EMAIL", "test@example.invalid"),
            ("GIT_COMMITTER_NAME", "Test"),
            ("GIT_COMMITTER_EMAIL", "test@example.invalid"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.autocrlf"),
            ("GIT_CONFIG_VALUE_0", "false"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let scratch = Self { dir, env };
        scratch.run(
            Dialog::new(Action::Init, scratch.dir.to_str().unwrap(), "", &[])
                .build()
                .unwrap(),
        );
        scratch
    }

    fn run(&self, job: Job) {
        job.run(&self.dir, &AtomicBool::new(false), |_| {}, &self.env)
            .unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new(crate::git_exe())
            .current_dir(&self.dir)
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn pathspecs_are_literal_even_before_first_commit() {
    let r = Scratch::new();
    let paths = vec!["-Vũ [1].txt".to_owned()];
    for path in ["-Vũ [1].txt", "-Vũ 1.txt"] {
        fs::write(r.dir.join(path), "before\n").unwrap();
    }
    r.run(Job::stage(paths.clone(), true));
    assert_eq!(r.git(&["ls-files", "-z"]), "-Vũ [1].txt\0");
    r.run(Job::stage(paths.clone(), false));
    assert_eq!(r.git(&["ls-files", "-z"]), "");
    r.run(Job::stage(paths.clone(), true));
    r.run(Job::commit("first\n\nbody".into(), false));
    fs::write(r.dir.join(&paths[0]), "edit\n").unwrap();
    r.run(Job::discard(paths.clone()));
    assert_eq!(
        fs::read_to_string(r.dir.join(&paths[0])).unwrap(),
        "before\n"
    );
    r.run(Job::commit("amended".into(), true));
    assert_eq!(r.git(&["log", "-1", "--format=%s"]).trim(), "amended");
}

#[test]
fn stash_keep_all_does_not_reapply_an_old_stash() {
    let r = Scratch::new();
    let file = r.dir.join("file");
    fs::write(&file, "before\n").unwrap();
    r.run(Job::stage(vec!["file".into()], true));
    r.run(Job::commit("initial".into(), false));
    fs::write(&file, "after\n").unwrap();
    let mut stash = Dialog::new(Action::Stash, "", "main", &[]);
    stash.choice = 2;
    r.run(stash.build().unwrap());
    assert_eq!(fs::read_to_string(&file).unwrap(), "after\n");
    r.run(Job::discard(vec!["file".into()]));
    r.run(stash.build().unwrap());
    assert_eq!(fs::read_to_string(&file).unwrap(), "before\n");
}

#[test]
fn patch_stages_unstages_and_discards_only_selected_hunk() {
    let r = Scratch::new();
    let path = r.dir.join("app.ini");
    fs::write(&path, "before\n").unwrap();
    r.run(Job::stage(vec!["app.ini".into()], true));
    r.run(Job::commit("initial".into(), false));
    fs::write(&path, "after\n").unwrap();
    let patch = r.git(&["diff", "--no-color"]);
    r.run(Job::patch(patch.clone(), "stage"));
    assert!(r.git(&["diff"]).is_empty());
    r.run(Job::patch(patch.clone(), "unstage"));
    assert_eq!(r.git(&["diff"]), patch);
    r.run(Job::patch(patch, "discard"));
    assert_eq!(fs::read_to_string(path).unwrap(), "before\n");
}

#[test]
fn refuse_unsafe_arguments_and_cancel_before_writing() {
    let r = Scratch::new();
    for path in ["", ".", "../foo", "a/../foo"] {
        let bad = Job::stage(vec![path.into()], true);
        assert!(
            bad.run(&r.dir, &AtomicBool::new(false), |_| {}, &r.env)
                .is_err()
        );
    }
    assert!(
        Dialog::new(Action::Push, "+refs/heads/main", "main", &["origin".into()])
            .build()
            .is_err()
    );
    assert!(
        Dialog::new(Action::Rebase, "--exec", "main", &[])
            .build()
            .is_err()
    );
    assert!(
        Job::stage(vec!["file".into()], true)
            .run(&r.dir, &AtomicBool::new(true), |_| {}, &r.env)
            .is_err()
    );
    assert!(r.git(&["ls-files"]).is_empty());
}

#[test]
fn clone_branch_fetch_and_push_use_only_local_remote() {
    let r = Scratch::new();
    fs::write(r.dir.join("file"), "1").unwrap();
    r.run(Job::stage(vec!["file".into()], true));
    r.run(Job::commit("base".into(), false));
    let copy = r.dir.join("second");
    let mut clone = Dialog::new(Action::Clone, copy.to_str().unwrap(), "", &[]);
    clone.name = r.dir.to_string_lossy().into_owned();
    r.run(clone.build().unwrap());
    let mut branch = Dialog::new(Action::Branch, "HEAD", "main", &[]);
    branch.name = "feature/dialog".into();
    let remotes = vec!["origin".to_owned()];
    let mut push = Dialog::new(Action::Push, "published", "feature/dialog", &remotes);
    push.flags[0] = true;
    for action in [
        branch,
        push,
        Dialog::new(Action::Fetch, "", "feature/dialog", &remotes),
    ] {
        action
            .build()
            .unwrap()
            .run(&copy, &AtomicBool::new(false), |_| {}, &r.env)
            .unwrap();
    }
    assert_eq!(
        r.git(&["rev-parse", "published"]),
        r.git(&["rev-parse", "main"])
    );
    fs::write(r.dir.join("file"), "2").unwrap();
    fs::write(r.dir.join("hidden-file"), "untracked").unwrap();
    r.run(Job::commit_visible(
        "update".into(),
        false,
        vec!["file".into()],
    ));
    assert_eq!(r.git(&["ls-files", "-z"]), "file\0");
    let mut pull = Dialog::new(Action::Pull, "", "feature/dialog", &remotes);
    pull.set_upstream("origin", "main");
    pull.build()
        .unwrap()
        .run(&copy, &AtomicBool::new(false), |_| {}, &r.env)
        .unwrap();
    assert_eq!(fs::read_to_string(copy.join("file")).unwrap(), "2");
}

#[test]
fn checkout_branch_tag_reset_and_drop_only_files() {
    let r = Scratch::new();
    fs::write(r.dir.join("base"), "1").unwrap();
    r.run(Job::commit_visible(
        "base".into(),
        false,
        vec!["base".into()],
    ));
    let mut tag = Dialog::new(Action::Tag, "HEAD", "main", &[]);
    tag.name = "v1".into();
    r.run(tag.build().unwrap());
    fs::write(r.dir.join("base"), "2").unwrap();
    r.run(Job::commit_visible(
        "next".into(),
        false,
        vec!["base".into()],
    ));
    let mut reset = Dialog::new(Action::Reset, "v1", "main", &[]);
    reset.choice = 1;
    r.run(reset.build().unwrap());
    assert_eq!(r.git(&["rev-parse", "HEAD"]), r.git(&["rev-parse", "v1"]));
    assert_eq!(fs::read_to_string(r.dir.join("base")).unwrap(), "2");
    fs::create_dir(r.dir.join("folder")).unwrap();
    let leaf = "folder/keep";
    fs::write(r.dir.join(leaf), "yes").unwrap();
    let del = |path: &str| {
        Dialog::new(Action::DeleteFile, path, "main", &[])
            .build()
            .unwrap()
    };
    assert!(
        del("folder")
            .run(&r.dir, &AtomicBool::new(false), |_| {}, &r.env)
            .is_err()
    );
    assert!(r.dir.join(leaf).exists());
    r.run(del(leaf));
    assert!(!r.dir.join(leaf).exists());
}

#[test]
fn dialogs_render_without_running_git() {
    use Action::*;
    let ctx = egui::Context::default();
    for action in [
        Fetch,
        Pull,
        Push,
        Stash,
        Branch,
        GetBranch,
        Tag,
        Checkout,
        Merge,
        Rebase,
        CherryPick,
        Revert,
        Reset,
        Discard,
        DeleteFile,
        Ours,
        Theirs,
        StashRename,
        StashPatch,
        StashPop,
        StashApply,
        StashDrop,
        StashBranch,
        Clone,
        Init,
        RenameBranch,
        DeleteBranch,
        DeleteTag,
        AddRemote,
        EditRemote,
        RemoveRemote,
        AddWorktree,
        RemoveWorktree,
        UpdateSubmodules,
        AddSubmodule,
        Bisect,
        ApplyPatch,
        FormatPatch,
        Archive,
        Lfs,
        GarbageCollect,
        Continue,
        Abort,
        Skip,
        Identity,
    ] {
        let mut d = Dialog::new(action, "HEAD", "main", &["origin".to_owned()]);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            assert!(d.show(ctx).is_none());
        });
    }
}

/// A stopped Git for Windows launcher must not leave the hook and its
/// underlying child Git committing after the UI reports a stop.
#[cfg(windows)]
#[test]
fn stopping_a_running_commit_stops_its_hook() {
    let r = Scratch::new();
    fs::write(r.dir.join("file"), "before\n").unwrap();
    r.run(Job::commit_visible(
        "first".into(),
        false,
        vec!["file".into()],
    ));
    let initial = r.git(&["rev-parse", "HEAD"]);
    fs::write(r.dir.join("file"), "after\n").unwrap();
    r.run(Job::stage(vec!["file".into()], true));
    fs::write(
        r.dir.join(".git/hooks/pre-commit"),
        "#!/bin/sh\necho 'running test hook' >&2\nsleep 3\necho finished > finished-hook\n",
    )
    .unwrap();
    let cancel = AtomicBool::new(false);
    let result = Job::commit("should stop".into(), false).run(
        &r.dir,
        &cancel,
        |line| {
            if line.contains("running test hook") {
                cancel.store(true, Ordering::Release);
            }
        },
        &r.env,
    );
    assert!(cancel.load(Ordering::Acquire), "Git did not run the hook");
    assert!(result.unwrap_err().starts_with("Stopped"));
    assert!(!r.dir.join("finished-hook").exists());
    assert_eq!(r.git(&["rev-parse", "HEAD"]), initial);
}

#[test]
fn clone_from_picker_preserves_nonempty_parent_and_opens_child() {
    let src = Scratch::new();
    fs::write(src.dir.join("README.md"), "from source").unwrap();
    src.run(Job::stage(vec!["README.md".into()], true));
    src.run(Job::commit("start".into(), false));
    let dest = Scratch::new();
    let parent = dest.dir.join("exts");
    fs::create_dir(&parent).unwrap();
    let sentinel = parent.join(".keep");
    fs::write(&sentinel, "do not modify").unwrap();
    let mut dialog = Dialog::new(Action::Clone, "", "", &[]);
    dialog
        .destination
        .picked(&mut dialog.target, parent.clone());
    dialog.name = src.dir.to_str().unwrap().into();
    let job = dialog.build().unwrap();
    let expected = parent.join(src.dir.file_name().unwrap());
    assert_eq!(job.open.as_ref(), Some(&expected));
    assert_eq!(
        job.steps[0].args.last().unwrap(),
        expected.to_str().unwrap()
    );
    assert!(clone::Destination::check(&expected).is_ok());
    assert!(!expected.exists());
    dest.run(job);
    assert!(expected.join(".git").is_dir());
    assert_eq!(
        fs::read_to_string(expected.join("README.md")).unwrap(),
        "from source"
    );
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "do not modify");
    assert!(!parent.join(".git").exists());
    let problem = clone::Destination::check(&expected).err().unwrap();
    assert_eq!(problem.existing, Some(expected));
    assert!(clone::Destination::check(&sentinel).is_err());
    assert!(clone::Destination::check(&sentinel.join("bad")).is_err());
    dialog.destination.exact = true;
    assert!(clone::Destination::check(&parent).is_err());
    let empty = parent.join("Trống");
    fs::create_dir(&empty).unwrap();
    dialog.destination.picked(&mut dialog.target, empty.clone());
    assert!(clone::Destination::check(&empty).is_ok());
    let job = dialog.build().unwrap();
    assert_eq!(job.open.as_ref(), Some(&empty));
    dest.run(job);
    assert!(empty.join(".git").is_dir());
}

#[test]
fn clone_collision_stays_in_dialog_and_retry_dispatches_once() {
    use egui::{CentralPanel, Context, Event, Key, Modifiers, RawInput, Rect};
    let temp = Scratch::new();
    let parent = temp.dir.join("exts");
    let taken = parent.join("repo");
    fs::create_dir_all(&taken).unwrap();
    fs::write(taken.join(".keep"), "original").unwrap();
    let mut d = Dialog::new(Action::Clone, "", "", &[]);
    d.name = "https://example.org/team/repo.git".into();
    d.destination.picked(&mut d.target, parent.clone());
    d.note = "topic".into();
    d.flags[0] = true;
    d.flags[1] = true;
    let ctx = Context::default();
    let frame = |d: &mut Dialog, enter: bool| {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 540.),
            )),
            ..Default::default()
        };
        if enter {
            input.events.push(Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            input.events.push(Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
        }
        let mut job = None;
        let _ = ctx.run(input, |ctx| {
            CentralPanel::default().show(ctx, |_| {});
            if let Some(next) = d.show(ctx) {
                assert!(job.is_none());
                job = Some(next);
            }
        });
        job
    };
    let submit = |d: &mut Dialog| {
        let mut out = frame(d, true);
        for _ in 0..200 {
            if d.destination.checking.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(3));
            if let Some(j) = frame(d, false) {
                assert!(out.is_none());
                out = Some(j);
            }
        }
        assert!(d.destination.checking.is_none());
        out
    };
    frame(&mut d, false);
    frame(&mut d, false);
    assert!(submit(&mut d).is_none());
    assert!(!d.closed && d.error.contains("not empty"), "{}", d.error);
    assert_eq!(d.target, parent.to_str().unwrap());
    assert_eq!(d.name, "https://example.org/team/repo.git");
    d.destination.custom = Some("repo-2".into());
    frame(&mut d, false);
    let job = submit(&mut d).unwrap();
    assert!(d.closed);
    assert!(frame(&mut d, true).is_none());
    assert_eq!(job.open, Some(parent.join("repo-2")));
    assert_eq!(
        &job.steps[0].args[..7],
        [
            "clone",
            "--progress",
            "--recurse-submodules",
            "--depth=1",
            "--branch",
            "topic",
            "--"
        ]
    );
    assert_eq!(fs::read_to_string(taken.join(".keep")).unwrap(), "original");
    assert!(!parent.join("repo-2").exists());
}

#[test]
fn stash_actions_keep_identity_and_export_complete_patch() {
    use crate::engine::refs;
    let r = Scratch::new();
    fs::write(r.dir.join("tracked"), "base\n").unwrap();
    r.git(&["add", "tracked"]);
    r.git(&["commit", "-m", "base"]);
    fs::write(r.dir.join("tracked"), "work\n").unwrap();
    fs::write(r.dir.join("extra.bin"), [0, 5, 255, 8]).unwrap();
    r.git(&["stash", "push", "-u", "-m", "first"]);
    let job = |action, index: usize, name: &str| {
        let refs = refs(&r.dir).unwrap();
        let mut dialog = Dialog::new(action, &refs.stashes[index].refs, "main", &[]);
        dialog.attach_refs(&refs, false);
        dialog.name = name.into();
        dialog.build().unwrap()
    };
    let original = r.git(&["rev-parse", "refs/stash"]);
    let stale = job(Action::StashDrop, 0, "");
    fs::write(r.dir.join("tracked"), "different\n").unwrap();
    r.git(&["stash", "push", "-m", "second"]);
    let run = |job: Job| job.run(&r.dir, &AtomicBool::new(false), |_| {}, &r.env);
    assert!(run(stale).unwrap_err().contains("stash list changed"));
    r.run(job(Action::StashRename, 1, "Artwork: review"));
    assert_eq!(r.git(&["rev-parse", "refs/stash"]), original);
    r.run(job(Action::StashRename, 0, "Ready for review"));
    let list = refs(&r.dir).unwrap();
    assert_eq!(list.stashes.len(), 2);
    assert_eq!(list.stashes[0].stash_label(), "Ready for review");
    assert_eq!(list.stashes[1].stash_label(), "second");
    assert_eq!(list.stashes[0].sha, original.trim());
    assert!(r.git(&["status", "--porcelain"]).is_empty());
    r.run(job(Action::StashPatch, 0, "Review changes.patch"));
    let patch = r.dir.join("Review changes.patch");
    let bytes = fs::read(&patch).unwrap();
    assert!(run(job(Action::StashPatch, 0, "Review changes.patch")).is_err());
    assert_eq!(fs::read(&patch).unwrap(), bytes);
    r.git(&["apply", "Review changes.patch"]);
    assert_eq!(fs::read(r.dir.join("extra.bin")).unwrap(), [0, 5, 255, 8]);
    assert_eq!(fs::read(r.dir.join("tracked")).unwrap(), b"work\n");
    r.run(job(Action::StashDrop, 0, ""));
    assert_eq!(refs(&r.dir).unwrap().stashes[0].stash_label(), "second");
}

#[test]
fn mixed_cleanup_targets_only_confirmed_files_and_preserves_the_index() {
    let r = Scratch::new();
    let path = |p: &str| r.dir.join(p);
    fs::create_dir_all(path("assets/ui")).unwrap();
    fs::write(path("assets/ui/menu.txt"), "base").unwrap();
    fs::write(path("assets/title.txt"), "keep").unwrap();
    r.git(&["add", "assets"]);
    r.git(&["commit", "-qm", "initial"]);
    fs::write(path("assets/ui/menu.txt"), "staged").unwrap();
    r.git(&["add", "assets/ui/menu.txt"]);
    fs::write(path("assets/ui/menu.txt"), "unstaged").unwrap();
    fs::remove_file(path("assets/title.txt")).unwrap();
    for p in [
        "assets/ui/[2].png",
        "assets/ui/2.png",
        "assets/ui/[2].png.meta",
        "-file with spaces",
    ] {
        fs::write(path(p), "new").unwrap();
    }
    let cleanup = Cleanup {
        tracked: vec!["assets/ui/menu.txt".into(), "assets/title.txt".into()],
        untracked: vec![
            "assets/ui/[2].png".into(),
            "assets/ui/[2].png.meta".into(),
            "-file with spaces".into(),
        ],
    };
    let job = Dialog::cleanup(cleanup).build().unwrap();
    fs::write(path("assets/new.txt"), "arrived after confirmation").unwrap();
    r.run(job);
    assert_eq!(
        fs::read_to_string(path("assets/ui/menu.txt")).unwrap(),
        "staged"
    );
    assert_eq!(r.git(&["show", ":assets/ui/menu.txt"]), "staged");
    assert_eq!(
        fs::read_to_string(path("assets/title.txt")).unwrap(),
        "keep"
    );
    assert!(path("assets/new.txt").exists());
    assert!(path("assets/ui/2.png").exists());
    for p in [
        "assets/ui/[2].png",
        "assets/ui/[2].png.meta",
        "-file with spaces",
    ] {
        assert!(!path(p).exists());
    }
}

#[test]
fn cleanup_rejects_stale_selection_before_any_write() {
    let r = Scratch::new();
    fs::write(r.dir.join("draft"), "draft").unwrap();
    fs::write(r.dir.join("other"), "new").unwrap();
    let job = Dialog::cleanup(Cleanup {
        tracked: vec![],
        untracked: vec!["draft".into(), "other".into()],
    })
    .build()
    .unwrap();
    r.git(&["add", "other"]);
    assert!(
        job.run(&r.dir, &AtomicBool::new(false), |_| {}, &r.env)
            .is_err()
    );
    assert!(r.dir.join("draft").exists());
    assert!(r.dir.join("other").exists());
}

#[test]
fn long_cleanup_splits_without_expanding_directories() {
    let untracked: Vec<_> = (0..2000)
        .map(|i| format!("a long path/example/{i:04}.png"))
        .collect();
    let job = Dialog::cleanup(Cleanup {
        tracked: vec![],
        untracked: untracked.clone(),
    })
    .build()
    .unwrap();
    assert!(job.steps.len() > 1);
    let mut actual = vec![];
    for step in job.steps {
        assert_eq!(&step.args[..3], ["clean", "-f", "--"]);
        assert!(
            step.args[3..]
                .iter()
                .map(|p| p.encode_utf16().count() + 3)
                .sum::<usize>()
                <= 24000
        );
        actual.extend(step.args.into_iter().skip(3));
    }
    assert_eq!(untracked, actual);
}
