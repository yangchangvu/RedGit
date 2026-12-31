//! Network-operation integration tests run exclusively against disposable
//! repositories. Refuse every transport except the local filesystem.
use super::*;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

fn dialog(action: Action, branch: &str, target: &str) -> Dialog {
    Dialog::new(action, target, branch, &["origin".into(), "other".into()])
}

struct Local {
    parent: PathBuf,
    origin: PathBuf,
    work: PathBuf,
    env: Vec<(String, String)>,
}

impl Local {
    fn new() -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let parent = std::env::temp_dir().join(format!(
            "redgit network {}-{:?}-{stamp}",
            std::process::id(),
            std::thread::current().id()
        ));
        fs::create_dir(&parent).unwrap();
        let origin = parent.join("origin");
        let work = parent.join("work");
        let env = [
            ("GIT_ALLOW_PROTOCOL", "file"),
            ("GIT_CONFIG_GLOBAL", ""),
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", "core.autocrlf"),
            ("GIT_CONFIG_VALUE_0", "false"),
            ("GIT_AUTHOR_NAME", "Dev"),
            ("GIT_AUTHOR_EMAIL", "dev@example.invalid"),
            ("GIT_COMMITTER_NAME", "Dev"),
            ("GIT_COMMITTER_EMAIL", "dev@example.invalid"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let pair = Self {
            parent,
            origin,
            work,
            env,
        };
        pair.git(&pair.parent, &["init", "-q", "-b", "main", "origin"]);
        pair.add(&pair.origin, "base");
        pair.git(&pair.parent, &["clone", "-q", "origin", "work"]);
        pair
    }
    fn git(&self, path: &Path, args: &[&str]) -> String {
        let out = runner::git(path, &self.env).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{args:?}  {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim_end().into()
    }
    fn rev(&self, path: &Path, rev: &str) -> String {
        self.git(path, &["rev-parse", "--verify", rev])
    }
    fn add(&self, path: &Path, file: &str) {
        fs::write(path.join(file), format!("content of {file}\n")).unwrap();
        self.git(path, &["add", "--", file]);
        self.git(path, &["commit", "-qm", file]);
    }
    fn run(&self, dialog: &Dialog) -> Result<String, String> {
        dialog
            .build()?
            .run(&self.work, &AtomicBool::new(false), |_| {}, &self.env)
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.parent);
    }
}

#[test]
fn network_context_exact_branches_and_invalid_refspecs() {
    let mut push = dialog(Action::Push, "refs/heads/feature/ui", "refs/heads/team/new");
    push.remote = "other".into();
    push.refs.local = vec!["main".into()];
    assert!(push.build().is_err());
    push.refs.local.push("feature/ui".into());
    push.flags = [true; 4];
    let job = push.build().unwrap();
    assert_eq!(job.context(), "feature/ui → other/team/new");
    assert_eq!(
        job.steps[0].args,
        [
            "push",
            "--progress",
            "--set-upstream",
            "--tags",
            "--force-with-lease=refs/heads/team/new",
            "--no-verify",
            "other",
            "refs/heads/feature/ui:refs/heads/team/new"
        ]
    );
    let fetch = dialog(Action::Fetch, "main", "refs/heads/feature/new");
    assert_eq!(fetch.build().unwrap().context(), "origin/feature/new");
    let pull = dialog(Action::Pull, "main", "refs/heads/release/v2");
    assert_eq!(pull.build().unwrap().context(), "origin/release/v2");
    for invalid in [
        "-x",
        "@{1}",
        "x:y",
        "feature/../topic",
        "refs/tags/v1",
        "refs/remotes/origin/dev",
        "^test",
        "HEAD",
        "a//b",
        "foo/",
        "feature/.pre",
        "a.lock/v1",
        "dev\t",
        "heads/*",
        "+refs/heads/feature",
    ] {
        assert!(
            dialog(Action::Push, invalid, "published").build().is_err(),
            "{invalid:?}"
        );
        for kind in [Action::Pull, Action::Fetch, Action::Push] {
            assert!(
                dialog(kind, "main", invalid).build().is_err(),
                "{kind:?} {invalid:?}"
            );
        }
    }
    let mut unknown = dialog(Action::Push, "main", "main");
    unknown.remote = "unknown".into();
    assert!(unknown.build().is_err());
    assert!(Dialog::new(Action::Fetch, "", "main", &[]).build().is_err());
}

#[test]
fn fetch_only_the_requested_remote_branch_then_all_and_prune() {
    let pair = Local::new();
    let (origin, work) = (&pair.origin, &pair.work);
    let old = pair.rev(work, "HEAD");
    pair.add(origin, "update");
    pair.git(origin, &["branch", "feature/one"]);
    pair.git(origin, &["branch", "feature/two"]);
    pair.git(origin, &["tag", "v1"]);
    pair.git(work, &["remote", "add", "other", origin.to_str().unwrap()]);
    pair.git(
        work,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/extra/*",
        ],
    );
    pair.git(work, &["update-ref", "refs/remotes/origin/stale", &old]);
    let mut fetch = dialog(Action::Fetch, "main", "feature/one");
    fetch.flags = [false, false, false, false];
    pair.run(&fetch).unwrap();
    assert_eq!(
        pair.rev(work, "refs/remotes/origin/feature/one"),
        pair.rev(origin, "HEAD")
    );
    assert_eq!(pair.rev(work, "refs/remotes/origin/main"), old);
    assert_eq!(pair.rev(work, "refs/remotes/origin/stale"), old);
    assert!(
        pair.git(
            work,
            &[
                "for-each-ref",
                "refs/remotes/extra",
                "refs/remotes/origin/feature/two",
                "refs/remotes/other",
                "refs/tags"
            ]
        )
        .is_empty()
    );
    pair.git(work, &["tag", "personal"]);
    pair.git(work, &["config", "fetch.pruneTags", "true"]);
    fetch.flags = [true, true, false, true];
    assert_eq!(fetch.build().unwrap().context(), "All remotes");
    pair.run(&fetch).unwrap();
    assert_eq!(
        pair.rev(work, "refs/remotes/other/feature/two"),
        pair.rev(origin, "HEAD")
    );
    assert!(
        pair.git(work, &["for-each-ref", "refs/remotes/origin/stale"])
            .is_empty()
    );
    assert_eq!(pair.rev(work, "refs/tags/personal"), old);
    assert_eq!(pair.rev(work, "refs/tags/v1"), pair.rev(origin, "HEAD"));
    pair.git(origin, &["tag", "-f", "v1", &old]);
    fetch.target.clear();
    fetch.flags = [true, false, false, false];
    assert!(pair.run(&fetch).is_err());
    fetch.flags[2] = true;
    pair.run(&fetch).unwrap();
    assert_eq!(pair.rev(work, "refs/tags/v1"), old);
}

#[test]
fn push_noncurrent_local_branch_tracking_tags_hooks_and_stale_lease() {
    let pair = Local::new();
    let (origin, work) = (&pair.origin, &pair.work);
    pair.git(work, &["switch", "-c", "feature/login"]);
    pair.add(work, "from_feature");
    let feature = pair.rev(work, "HEAD");
    pair.git(work, &["switch", "main"]);
    pair.git(work, &["tag", "local-v1"]);
    let hook = work.join(".git/hooks/pre-push");
    fs::write(&hook, "#!/bin/sh\necho blocked-by-test-hook >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut push = dialog(Action::Push, "feature/login", "team/demo");
    assert!(
        pair.run(&push)
            .unwrap_err()
            .contains("blocked-by-test-hook")
    );
    assert!(
        pair.git(origin, &["for-each-ref", "refs/heads/team/demo"])
            .is_empty()
    );
    push.flags = [true, true, false, true];
    pair.run(&push).unwrap();
    assert_eq!(pair.rev(origin, "refs/heads/team/demo"), feature);
    assert_eq!(
        pair.rev(origin, "refs/tags/local-v1"),
        pair.rev(work, "HEAD")
    );
    assert_eq!(pair.git(work, &["branch", "--show-current"]), "main");
    assert_eq!(
        pair.git(work, &["config", "branch.feature/login.merge"]),
        "refs/heads/team/demo"
    );
    assert_eq!(
        pair.git(work, &["config", "branch.feature/login.remote"]),
        "origin"
    );
    pair.add(origin, "other");
    pair.git(origin, &["branch", "-f", "team/demo", "HEAD"]);
    push.flags = [false, false, true, true];
    assert!(pair.run(&push).is_err());
    assert_eq!(
        pair.rev(origin, "refs/heads/team/demo"),
        pair.rev(origin, "HEAD")
    );
    // A rewritten branch requires an explicit force fetch when using
    // a one-branch refspec. The failed fetch must not update our lease.
    let mut refresh = dialog(Action::Fetch, "main", "team/demo");
    assert!(pair.run(&refresh).is_err());
    assert_eq!(pair.rev(work, "refs/remotes/origin/team/demo"), feature);
    refresh.flags[2] = true;
    pair.run(&refresh).unwrap();
    pair.run(&push).unwrap();
    assert_eq!(pair.rev(origin, "refs/heads/team/demo"), feature);
}

#[test]
fn pull_ff_only_rejects_divergence_and_merge_preserves_both_parents() {
    let pair = Local::new();
    let (origin, work) = (&pair.origin, &pair.work);
    pair.add(work, "local");
    let local = pair.rev(work, "HEAD");
    pair.add(origin, "remote");
    let remote = pair.rev(origin, "HEAD");
    pair.git(origin, &["branch", "feature/merge"]);
    pair.git(origin, &["tag", "feature/merge", "HEAD~"]);
    pair.git(work, &["config", "pull.rebase", "true"]);
    pair.git(work, &["config", "pull.ff", "only"]);
    let mut pull = dialog(Action::Pull, "main", "feature/merge");
    pull.choice = 2;
    assert!(pair.run(&pull).is_err());
    assert_eq!(pair.rev(work, "HEAD"), local);
    pull.choice = 1;
    pair.run(&pull).unwrap();
    assert_eq!(pair.rev(work, "HEAD^1"), local);
    assert_eq!(pair.rev(work, "HEAD^2"), remote);
}

#[test]
fn pull_rebase_autostash_preserves_edits_and_untracked_files() {
    let pair = Local::new();
    let (origin, work) = (&pair.origin, &pair.work);
    pair.add(work, "local");
    let local = pair.rev(work, "HEAD");
    pair.add(origin, "remote");
    let remote = pair.rev(origin, "HEAD");
    fs::write(work.join("base"), "unfinished\n").unwrap();
    fs::write(work.join("new"), "untracked\n").unwrap();
    pair.git(work, &["config", "rebase.autoStash", "true"]);
    let mut pull = dialog(Action::Pull, "main", "main");
    pull.flags[0] = false;
    assert!(pair.run(&pull).is_err());
    assert_eq!(pair.rev(work, "HEAD"), local);
    pull.flags[0] = true;
    pair.run(&pull).unwrap();
    assert_eq!(pair.rev(work, "HEAD^"), remote);
    assert_eq!(
        fs::read_to_string(work.join("base")).unwrap(),
        "unfinished\n"
    );
    assert_eq!(fs::read_to_string(work.join("new")).unwrap(), "untracked\n");
}

#[test]
fn pull_rechecks_local_branch_after_external_switch() {
    let pair = Local::new();
    let pull = dialog(Action::Pull, "main", "main");
    pair.git(&pair.work, &["switch", "-c", "other"]);
    let before = pair.rev(&pair.work, "HEAD");
    pair.add(&pair.origin, "later");
    assert!(pair.run(&pull).unwrap_err().contains("branch changed"));
    assert_eq!(pair.rev(&pair.work, "HEAD"), before);
}

#[test]
fn rewritten_remote_has_explicit_recoverable_match_and_no_implicit_merge() {
    let pair = Local::new();
    let work = &pair.work;
    pair.add(work, "local");
    let saved = pair.rev(work, "HEAD");
    pair.git(&pair.origin, &["switch", "--orphan", "rebuilt"]);
    pair.add(&pair.origin, "new-tree");
    pair.git(&pair.origin, &["branch", "-M", "main"]);
    let remote = pair.rev(&pair.origin, "HEAD");
    let mut pull = dialog(Action::Pull, "main", "main");
    pull.choice = 3;
    assert!(pull.build().is_err());
    pull.flags[1] = true;
    let result = pair.run(&pull).unwrap();
    assert_eq!(pair.rev(work, "HEAD"), remote);
    assert_eq!(pair.rev(work, "origin/main"), remote);
    assert_eq!(pair.git(work, &["symbolic-ref", "HEAD"]), "refs/heads/main");
    assert!(work.join("new-tree").exists() && !work.join("local").exists());
    let backup = result.split_whitespace().last().unwrap();
    assert!(backup.starts_with("refs/redgit/backups/main/"));
    assert_eq!(pair.rev(work, backup), saved);
    assert!(
        !crate::engine::history(work, 200, "", "")
            .unwrap()
            .iter()
            .any(|c| c.sha == saved)
    );
}
#[test]
fn match_refuses_uncommitted_changes_and_operation_in_progress() {
    let pair = Local::new();
    let work = &pair.work;
    let saved = pair.rev(work, "HEAD");
    pair.add(&pair.origin, "remote");
    let mut pull = dialog(Action::Pull, "main", "main");
    pull.choice = 3;
    pull.flags[1] = true;
    let marker = work.join(".git/MERGE_HEAD");
    fs::write(&marker, &saved).unwrap();
    assert!(pair.run(&pull).is_err());
    fs::remove_file(marker).unwrap();
    fs::write(work.join("draft"), "new").unwrap();
    assert!(pair.run(&pull).is_err());
    pair.git(work, &["add", "draft"]);
    assert!(pair.run(&pull).is_err());
    fs::write(work.join("base"), "unsaved").unwrap();
    assert!(pair.run(&pull).is_err());
    assert_eq!(pair.rev(work, "HEAD"), saved);
    assert_eq!(pair.git(work, &["show", ":draft"]), "new");
    assert_eq!(fs::read_to_string(work.join("base")).unwrap(), "unsaved");
}

#[test]
fn background_check_follows_force_push_without_touching_head_index_tags_or_fetch_head() {
    let pair = Local::new();
    let work = &pair.work;
    let saved = pair.rev(work, "HEAD");
    fs::write(work.join(".git/FETCH_HEAD"), "unchanged").unwrap();
    fs::write(work.join("base"), "private").unwrap();
    pair.git(work, &["add", "base"]);
    pair.git(&pair.origin, &["switch", "--orphan", "new"]);
    pair.add(&pair.origin, "replacement");
    pair.git(&pair.origin, &["branch", "-M", "main"]);
    pair.git(&pair.origin, &["tag", "new-tag"]);
    let cancel = AtomicBool::new(false);
    let check = || background_fetch(work, "origin", "main", &pair.env, &cancel, |_| {});
    assert!(check().unwrap());
    assert!(!check().unwrap());
    assert_eq!(
        pair.rev(work, "origin/main"),
        pair.rev(&pair.origin, "HEAD")
    );
    assert_eq!(pair.rev(work, "HEAD"), saved);
    assert_eq!(pair.git(work, &["show", ":base"]), "private");
    assert_eq!(pair.git(work, &["tag", "-l"]), "");
    assert_eq!(
        fs::read_to_string(work.join(".git/FETCH_HEAD")).unwrap(),
        "unchanged"
    );
    let refs = crate::engine::refs(work).unwrap();
    assert_eq!((refs.ahead, refs.behind), (1, 1));
}

#[test]
fn match_refuses_collision_even_when_local_file_is_ignored() {
    let pair = Local::new();
    pair.add(&pair.origin, "settings");
    fs::write(pair.work.join(".git/info/exclude"), "settings\n").unwrap();
    fs::write(pair.work.join("settings"), "my settings").unwrap();
    let mut pull = dialog(Action::Pull, "main", "main");
    pull.choice = 3;
    pull.flags[1] = true;
    assert!(pair.run(&pull).unwrap_err().contains("conflicts"));
    assert_eq!(
        fs::read_to_string(pair.work.join("settings")).unwrap(),
        "my settings"
    );
}

#[test]
fn remote_branch_discovery_fetch_switch_and_existing_tracking() {
    let pair = Local::new();
    let new = "team/new-scene";
    pair.git(&pair.origin, &["switch", "-c", new]);
    pair.add(&pair.origin, "new scene");
    let refs = crate::engine::refs(&pair.work).unwrap();
    assert!(!refs.remote_branches.iter().any(|s| s.ends_with(new)));
    let names = remote::list(&pair.work, "origin", &pair.env, &AtomicBool::new(false)).unwrap();
    assert!(names.iter().any(|s| s == new));
    assert_eq!(pair.git(&pair.work, &["branch", "--show-current"]), "main");
    let mut d = dialog(Action::GetBranch, "main", "origin/team/new-scene");
    d.attach_refs(&refs, false);
    d.bind_remote_list(&pair.work, pair.env.clone());
    pair.run(&d).unwrap();
    assert_eq!(pair.git(&pair.work, &["branch", "--show-current"]), new);
    assert_eq!(
        pair.git(&pair.work, &["rev-parse", "--abbrev-ref", "@{upstream}"]),
        "origin/team/new-scene"
    );
    assert_eq!(pair.rev(&pair.work, "HEAD"), pair.rev(&pair.origin, "HEAD"));
    pair.git(&pair.work, &["switch", "main"]);
    let previous = pair.rev(&pair.work, new);
    pair.add(&pair.origin, "newer");
    d.attach_refs(&crate::engine::refs(&pair.work).unwrap(), false);
    pair.run(&d).unwrap();
    assert_eq!(pair.rev(&pair.work, "HEAD"), previous);
    assert_ne!(pair.rev(&pair.work, "@{upstream}"), previous);
}

#[test]
fn remote_branch_protects_edits_and_does_not_stash_on_fetch_failure() {
    let pair = Local::new();
    pair.git(&pair.origin, &["switch", "-c", "scene"]);
    fs::write(pair.origin.join("base"), "remote").unwrap();
    pair.git(&pair.origin, &["commit", "-am", "remote"]);
    fs::write(pair.work.join("base"), "local").unwrap();
    let mut d = dialog(Action::GetBranch, "main", "scene").with_dirty_changes(1);
    d.attach_refs(&crate::engine::refs(&pair.work).unwrap(), false);
    let failure = pair.run(&d).unwrap_err();
    assert!(failure.contains("base"), "{failure}");
    assert_eq!(pair.git(&pair.work, &["branch", "--show-current"]), "main");
    d.flags[1] = true;
    d.target = "no-such-branch".into();
    assert!(pair.run(&d).is_err());
    assert!(pair.git(&pair.work, &["stash", "list"]).is_empty());
    assert_eq!(fs::read_to_string(pair.work.join("base")).unwrap(), "local");
    d.name = "main".into();
    d.target = "scene".into();
    assert!(d.build().is_err());
    for invalid in [
        "--all",
        "foo:main",
        "refs/tags/v1",
        "*",
        "HEAD",
        "x..y",
        "x\ny",
    ] {
        d.name.clear();
        d.target = invalid.into();
        assert!(d.build().is_err());
    }
}

#[test]
fn create_branch_can_stash_restore_and_keep_a_recovery_copy() {
    let pair = Local::new();
    fs::write(pair.work.join("draft"), "local").unwrap();
    let mut d = dialog(Action::Branch, "main", "HEAD").with_dirty_changes(1);
    d.name = "new".into();
    d.flags[1] = true;
    pair.run(&d).unwrap();
    assert_eq!(pair.git(&pair.work, &["branch", "--show-current"]), "new");
    assert_eq!(
        fs::read_to_string(pair.work.join("draft")).unwrap(),
        "local"
    );
    assert!(
        pair.git(&pair.work, &["stash", "list"])
            .contains("RedGit auto-stash")
    );
}

#[test]
fn resolve_saved_scene_then_pull_without_overwriting_the_worktree() {
    let pair = Local::new();
    let work = &pair.work;
    let path = "base";
    let file = work.join(path);
    // A stash conflict has unmerged index entries but no merge in progress.
    fs::write(&file, "skin: gold\nheight: 12\n").unwrap();
    pair.git(work, &["stash", "push", "-m", "local"]);
    fs::write(&file, "skin: red\nheight: 20\n").unwrap();
    pair.git(work, &["commit", "-am", "updated scene"]);
    let apply = runner::git(work, &pair.env)
        .args(["stash", "apply"])
        .output()
        .unwrap();
    assert!(!apply.status.success());
    assert!(!work.join(".git/MERGE_HEAD").exists());
    let saved = "skin: gold\nheight: 20\n";
    fs::write(&file, saved).unwrap();
    let entries = pair.git(work, &["ls-files", "-u"]);
    assert_eq!(entries.lines().count(), 3);
    let (stale, diffs) = Job::review_resolution(work, path, saved.into()).unwrap();
    assert!(diffs[0].as_deref().unwrap().contains("+skin: gold"));
    assert!(diffs[1].as_deref().unwrap().contains("+height: 20"));
    assert_eq!(pair.git(work, &["ls-files", "-u"]), entries);
    fs::write(&file, "external edit\n").unwrap();
    let run = |job: Job| job.run(work, &AtomicBool::new(false), |_| {}, &pair.env);
    assert!(run(stale).is_err());
    assert_eq!(pair.git(work, &["ls-files", "-u"]), entries);
    fs::write(&file, saved).unwrap();
    let (valid, _) = Job::review_resolution(work, path, saved.into()).unwrap();
    let (stale_index, _) = Job::review_resolution(work, path, saved.into()).unwrap();
    run(valid).unwrap();
    assert!(run(stale_index).is_err());
    assert!(pair.git(work, &["ls-files", "-u"]).is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), saved);
    assert_eq!(pair.git(work, &["show", ":base"]), saved.trim_end());
    assert!(Job::review_resolution(work, path, saved.into()).is_err());
    pair.add(&pair.origin, "other");
    pair.run(&dialog(Action::Pull, "main", "main")).unwrap();
    assert_eq!(pair.rev(work, "HEAD^"), pair.rev(&pair.origin, "HEAD"));
    assert_eq!(fs::read_to_string(file).unwrap(), saved);
    assert_eq!(pair.git(work, &["stash", "list"]).lines().count(), 1);
}

#[test]
fn pull_reports_adjacent_edits_that_conflict_during_autostash() {
    let pair = Local::new();
    let scene = "scene.txt";
    fs::write(pair.origin.join(scene), "skin: gold\nanimation: idle\n").unwrap();
    pair.git(&pair.origin, &["add", scene]);
    pair.git(&pair.origin, &["commit", "-qm", "base scene"]);
    let pull = dialog(Action::Pull, "main", "main");
    pair.run(&pull).unwrap();
    fs::write(pair.work.join(scene), "skin: red\nanimation: idle\n").unwrap();
    pair.git(&pair.work, &["add", scene]);
    fs::write(pair.origin.join(scene), "skin: gold\nanimation: run\n").unwrap();
    pair.git(&pair.origin, &["commit", "-am", "change animation"]);
    let result = pair.run(&pull);
    assert_eq!(pair.rev(&pair.work, "HEAD"), pair.rev(&pair.origin, "HEAD"));
    assert!(!pair.git(&pair.work, &["ls-files", "-u"]).is_empty());
    assert!(result.unwrap_err().contains("unmerged files"));
    assert!(!pair.git(&pair.work, &["stash", "list"]).is_empty());
}
