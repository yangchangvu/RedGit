use super::*;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(repo: &Path, args: &[&str]) {
    let output = command(repo)
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "tag.gpgsign=false",
            "-c",
            "core.hooksPath=.git/no-hooks",
        ])
        .args(args)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", repo.join("no-global-config"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?} {}",
        failure(&output.stderr)
    );
}

fn sandbox() -> Sandbox {
    static SEQ: AtomicUsize = AtomicUsize::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("redgit-engine-{}-{id}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let sandbox = Sandbox(dir);
    let repo = &sandbox.0;
    git(repo, &["init", "--template=", "-b", "main", "."]);
    git(repo, &["config", "user.email", "sample@example.invalid"]);
    git(repo, &["config", "user.name", "Sample User"]);
    git(repo, &["config", "core.autocrlf", "false"]);
    sandbox
}

#[test]
fn preserves_names_and_conflicts() {
    let records = concat!(
        "1 M. N... 100644 100644 100644 h i  path with leading space\0",
        "2 RM N... 100644 100644 100644 h i R100  new\né\0  original\tname\0",
        "u UU N... 100644 100644 100644 100644 a b c README.md\0",
        "? a [1].md\0"
    );
    let changes = parse_status(records).unwrap();
    let rename = changes.iter().find(|c| c.index == 'R').unwrap();
    assert_eq!(rename.old, "  original\tname");
    assert_eq!(rename.path, " new\né");
    assert_eq!(rename.worktree, 'M');
    assert_eq!(changes.len(), 4);
    assert!(
        changes
            .iter()
            .any(|c| c.index == 'M' && c.path.starts_with(" path"))
    );
    assert!(changes.iter().any(|c| c.conflict && c.worktree == 'U'));
    assert_eq!(parse_names("R100\0a b\0b c\0M\0z\0").unwrap()[0].old, "a b");
}

#[test]
fn draws_diverging_and_joining_tracks() {
    let mut rows = [("m", "a b"), ("a", "base"), ("b", "base"), ("base", "")]
        .into_iter()
        .map(|(sha, parents)| Commit {
            sha: sha.into(),
            parents: parents.split_whitespace().map(str::to_owned).collect(),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    graph(&mut rows);
    assert_eq!(rows[0].edges.len(), 2);
    assert_eq!(rows[0].edges[1].1, rows[2].lane);
    assert_eq!(rows[2].lane, 1);
    assert_eq!(rows[2].edges.len(), 2);
    assert!(rows[2].edges.iter().all(|(_, to, _)| *to == 0));
    assert!(rows[3].edges.is_empty());
}

#[test]
fn literal_paths_and_commits() {
    let temp = sandbox();
    let repo = &temp.0;
    assert!(history(repo, 10, "", "").unwrap().is_empty());
    assert_eq!(refs(repo).unwrap().branch, "main");
    let name = "Tệp [1].ini";
    let file = repo.join(name);
    fs::write(&file, "before\n").unwrap();
    fs::write(repo.join("Tệp 1.ini"), "untouched\n").unwrap();
    assert_eq!(status(repo).unwrap().len(), 2);
    assert!(
        diff(repo, "untracked", "", name, "")
            .unwrap()
            .contains("+before")
    );
    git(repo, &["add", "."]);
    assert_eq!(
        diff(repo, "staged", "", name, "")
            .unwrap()
            .matches("diff --git")
            .count(),
        1
    );
    git(repo, &["commit", "-m", "First", "-m", "Second paragraph"]);
    fs::create_dir(repo.join("inner")).unwrap();
    assert_eq!(
        fs::canonicalize(root(&repo.join("inner")).unwrap()).unwrap(),
        fs::canonicalize(repo).unwrap()
    );
    let initial = detail(repo, "HEAD").unwrap();
    assert_eq!(initial.changes.len(), 2);
    assert!(initial.changes.iter().all(|c| c.index == 'A'));
    assert!(initial.message.contains("\n\nSecond paragraph"));
    assert_eq!(initial.email, "sample@example.invalid");
    assert!(initial.parents.is_empty());
    assert!(
        diff(repo, "history", "HEAD", name, "")
            .unwrap()
            .contains("+before")
    );
    fs::write(&file, "after\n").unwrap();
    assert!(
        diff(repo, "unstaged", "", name, "")
            .unwrap()
            .contains("+after")
    );
    git(repo, &["add", name]);
    fs::write(&file, "again\n").unwrap();
    let changed = status(repo).unwrap();
    assert_eq!((changed[0].index, changed[0].worktree), ('M', 'M'));
    assert!(
        diff(repo, "staged", "", name, "")
            .unwrap()
            .contains("+after")
    );
    assert!(
        diff(repo, "unstaged", "", name, "")
            .unwrap()
            .contains("+again")
    );
    git(repo, &["commit", "-m", "Next"]);
    let commits = history(repo, 5, "", "").unwrap();
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].parents[0], commits[1].sha);
    assert!(commits[0].refs.contains("main"));
    assert_eq!(history(repo, 5, "FiRsT", "main").unwrap().len(), 1);
    assert_eq!(file_history(repo, name, 10).unwrap().len(), 2);
    assert_eq!(tree(repo, "HEAD").unwrap().len(), 2);
    assert_eq!(diff(repo, "tree", "HEAD", name, "").unwrap(), "after\n");
    assert!(blame(repo, "HEAD", name).unwrap().contains("after"));
    assert!(diff(repo, "untracked", "", "../outside", "").is_err());
    assert!(detail(repo, "--output=example").is_err());
}

#[test]
fn rename_stash_and_binary() {
    let temp = sandbox();
    let repo = &temp.0;
    fs::write(repo.join("before"), "first\n").unwrap();
    git(repo, &["add", "."]);
    git(repo, &["commit", "-m", "Base"]);
    git(repo, &["mv", "before", "after"]);
    assert_eq!(status(repo).unwrap()[0].old, "before");
    git(repo, &["commit", "-m", "Rename"]);
    let changes = detail(repo, "HEAD").unwrap().changes;
    assert_eq!(changes[0].old, "before");
    assert_eq!(changes[0].path, "after");
    assert!(
        diff(repo, "history", "HEAD", "after", "before")
            .unwrap()
            .contains("rename from")
    );
    fs::write(repo.join("img.bin"), [0, 1, 0, 255]).unwrap();
    fs::write(repo.join("after"), "modified\n").unwrap();
    git(repo, &["stash", "push", "-u", "-m", "Sample"]);
    let r = refs(repo).unwrap();
    assert_eq!(r.name, "Sample User");
    assert_eq!(r.email, "sample@example.invalid");
    assert_eq!(r.worktrees.len(), 1);
    assert_eq!(r.stashes.len(), 1);
    assert_eq!(r.stashes[0].refs, "stash@{0}");
    assert_eq!(r.stashes[0].stash_label(), "Sample");
    assert_eq!(
        read_detail(repo, &r.stashes[0].sha, true)
            .unwrap()
            .changes
            .len(),
        2
    );
    let details = detail(repo, "stash@{0}").unwrap();
    assert_eq!(details.changes.len(), 2);
    assert!(
        diff(repo, "stash", "stash@{0}", "after", "")
            .unwrap()
            .contains("+modified")
    );
    assert!(
        diff(repo, "stash", "stash@{0}", "img.bin", "")
            .unwrap()
            .contains("Binary")
    );
}

#[test]
fn merge_first_parent_and_local_tracking() {
    let tmp = sandbox();
    let repo = &tmp.0;
    git(
        repo,
        &[
            "commit",
            "--allow-empty",
            "-m",
            "Base",
            "-m",
            "Needle in body",
        ],
    );
    git(repo, &["switch", "-c", "topic"]);
    fs::write(repo.join("feature"), "change\n").unwrap();
    git(repo, &["add", "feature"]);
    git(repo, &["commit", "-m", "Add feature"]);
    git(repo, &["switch", "main"]);
    fs::write(repo.join("main.txt"), "main\n").unwrap();
    git(repo, &["add", "main.txt"]);
    git(repo, &["commit", "-m", "Main"]);
    git(repo, &["merge", "--no-ff", "topic", "-m", "Merge"]);
    git(repo, &["branch", "--set-upstream-to=topic", "main"]);
    git(repo, &["tag", "version-1"]);
    git(
        repo,
        &["remote", "add", "origin", "https://example.invalid/test"],
    );
    git(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(
        repo,
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    let info = refs(repo).unwrap();
    assert_eq!(info.branch, "main");
    assert_eq!(info.upstream, "topic");
    assert_eq!((info.ahead, info.behind), (2, 0));
    assert_eq!(info.tags, vec!["version-1"]);
    assert_eq!(info.remote_branches, vec!["origin/main"]);
    assert_eq!(info.remotes, vec!["origin"]);
    let merged = detail(repo, "HEAD").unwrap();
    assert_eq!(merged.parents.len(), 2);
    assert_eq!(merged.changes.len(), 1);
    assert_eq!(merged.changes[0].path, "feature");
    assert!(
        diff(repo, "history", "HEAD", "feature", "")
            .unwrap()
            .contains("+change")
    );
    assert!(detail(repo, "HEAD~2").unwrap().changes.is_empty());
    let search = history(repo, 20, "needLE", "").unwrap();
    assert_eq!(search.len(), 1);
    assert_eq!(search[0].subject, "Base");
    git(repo, &["switch", "--detach", "HEAD"]);
    assert_eq!(refs(repo).unwrap().branch, "HEAD");
}

#[test]
fn current_scope_skips_disconnected_archives_but_keeps_incoming_commits() {
    let temp = sandbox();
    let repo = &temp.0;
    assert!(current_history(repo, 50, "", "").unwrap().is_empty());
    git(repo, &["commit", "--allow-empty", "-m", "base"]);
    git(repo, &["commit", "--allow-empty", "-m", "incoming"]);
    git(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(repo, &["reset", "--soft", "HEAD~1"]);
    git(repo, &["switch", "--orphan", "legacy"]);
    git(repo, &["commit", "--allow-empty", "-m", "old roots"]);
    git(repo, &["tag", "old-release"]);
    git(repo, &["switch", "main"]);
    let rows = current_history(repo, 50, "", "refs/remotes/origin/main").unwrap();
    assert_eq!(
        rows.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(),
        ["incoming", "base"]
    );
    assert_eq!(
        current_history(repo, 50, "", "refs/remotes/origin/missing")
            .unwrap()
            .len(),
        1
    );
    assert!(
        current_history(repo, 50, "old roots", "refs/remotes/origin/main")
            .unwrap()
            .is_empty()
    );
    assert_eq!(history(repo, 50, "", "").unwrap().len(), 3);
    assert_eq!(
        history(repo, 50, "", "refs/tags/old-release")
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn stashes_join_their_base_without_extra_index_lanes_or_duplicates() {
    let row = |sha: &str, parent: &str, refs: &str| Commit {
        sha: sha.into(),
        refs: refs.into(),
        parents: (!parent.is_empty())
            .then(|| parent.to_owned())
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let mut rows = vec![row("tip", "base", "HEAD"), row("base", "", "")];
    graph(&mut rows);
    let original = rows.clone();
    let stashes = vec![
        row("first", "base", "stash@{0}"),
        row("second", "base", "stash@{1}"),
        row("old", "other", "stash@{2}"),
    ];
    for _ in 0..2 {
        place_stashes(&mut rows, &stashes, "first");
        assert_eq!(
            rows.iter().map(|r| r.sha.as_str()).collect::<Vec<_>>(),
            ["tip", "first", "second", "base"]
        );
        assert_eq!(rows[0].edges.len(), 1);
        assert_eq!(rows[1].edges.len(), 2);
        assert_eq!(rows[1].edges[0].1, rows[3].lane);
    }
    place_stashes(&mut rows, &stashes, "old");
    assert_eq!(rows[0].sha, "old");
    assert!(rows[0].edges.is_empty());
    place_stashes(&mut rows, &[], "");
    assert_eq!(rows, original);
}

#[test]
fn overview_reads_local_checkout_without_exposing_remote_urls() {
    let fixture = sandbox();
    let root = &fixture.0;
    let before = overview::overview(root).unwrap();
    assert_eq!(before.total, Some(0));
    assert_eq!(before.branch, "main");
    assert!(before.recent.is_empty());
    fs::write(root.join("README.md"), "Hello from the checkout").unwrap();
    git(root, &["add", "README.md"]);
    git(root, &["commit", "-m", "First local revision"]);
    git(root, &["tag", "v1"]);
    git(root, &["branch", "feature/inspector"]);
    git(
        root,
        &[
            "remote",
            "add",
            "origin",
            "https://example.invalid/demo.git",
        ],
    );
    let info = overview::overview(root).unwrap();
    assert_eq!(info.total, Some(1));
    assert_eq!(info.remotes, ["origin"]);
    assert_eq!(info.recent[0].subject, "First local revision");
    assert_eq!(info.tags[0].name, "v1");
    assert_eq!(info.branches.len(), 2);
    assert_eq!(info.readme, "Hello from the checkout");
    assert_eq!(overview::change_count(root), Some(0));
    fs::write(root.join("README.md"), vec![b'x'; 100_000]).unwrap();
    assert!(overview::overview(root).unwrap().readme.len() < 33000);
    assert_eq!(overview::change_count(root), Some(1));
    fs::create_dir(root.join("nested")).unwrap();
    assert!(overview::overview(&root.join("nested")).is_err());
    git(root, &["switch", "--detach", "HEAD"]);
    assert!(
        overview::overview(root)
            .unwrap()
            .branch
            .starts_with("Detached")
    );
}
