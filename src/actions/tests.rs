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
