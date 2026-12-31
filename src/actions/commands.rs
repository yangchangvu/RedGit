use super::*;

fn value<'a>(s: &'a str, field: &str) -> Result<&'a str, String> {
    let s = s.trim();
    if s.is_empty() || s.starts_with('-') || s.contains(['\n', '\r', '\0']) {
        return Err(format!("Enter a valid {field}."));
    }
    Ok(s)
}

pub(super) fn name<'a>(s: &'a str, field: &str) -> Result<&'a str, String> {
    let s = value(s, field)?;
    if s.starts_with('+')
        || s.contains([' ', ':', '*', '\\', '?', '[', '^', '~'])
        || s.contains("..")
    {
        return Err(format!("Invalid {field}."));
    }
    Ok(s)
}

// Network dialogs take a single branch, never a revision expression,
// wildcard, negative fetch refspec, or a push deletion refspec. Keep every
// component after refs/heads/, including any slashes in the branch name.
pub(super) fn network_branch<'a>(input: &'a str, field: &str) -> Result<&'a str, String> {
    let raw = input.trim();
    let short = raw.strip_prefix("refs/heads/").unwrap_or(raw);
    let branch = name(short, field)?;
    if (raw.starts_with("refs/") && !raw.starts_with("refs/heads/"))
        || matches!(branch, "HEAD" | "@")
        || branch.ends_with('.')
        || branch.contains("@{")
        || input.chars().any(char::is_control)
        || branch
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
    {
        return Err(format!(
            "Enter a valid {field}, such as main or feature/login."
        ));
    }
    Ok(branch)
}

fn location(s: &str) -> Result<&str, String> {
    let s = value(s, "repository URL or local path")?;
    if s.contains("::") && !s.contains("://") {
        return Err("Use a Git URL or a local path.".into());
    }
    if let Some((scheme, rest)) = s.split_once("://") {
        if !matches!(scheme, "http" | "https" | "ssh" | "git" | "file") {
            return Err("Unsupported repository URL scheme.".into());
        }
        if matches!(scheme, "http" | "https")
            && rest.split('/').next().is_some_and(|s| s.contains('@'))
        {
            return Err(
                "Use a URL without credentials. Git will use your credential helper.".into(),
            );
        }
    }
    Ok(s)
}

impl Dialog {
    fn remote(&self) -> Result<&str, String> {
        if !self.remotes.contains(&self.remote) {
            return Err("Add a remote first.".into());
        }
        name(&self.remote, "remote name")
    }

    pub(super) fn build(&self) -> Result<Job, String> {
        use Action::*;
        let [a, b, c, d] = self.flags;
        let title = self.action.label();
        let target = || value(&self.target, "target");
        let branch = || name(&self.name, "branch name");
        let mut more = vec![];
        let mut open = None;
        let cmd = Step::cmd;
        let step = match self.action {
            Clone => {
                let source = location(&self.name)?;
                let dest = self.destination.path(source, &self.target)?;
                let mut s = cmd(&["clone", "--progress"]);
                s.option(a, "--recurse-submodules");
                s.option(b, "--depth=1");
                if !self.note.trim().is_empty() {
                    s.push("--branch");
                    s.push(name(&self.note, "branch")?);
                }
                s.push("--");
                s.push(source);
                s.push(dest.to_str().ok_or("Invalid destination path.")?);
                open = Some(dest);
                s
            }
            Init => {
                let dest = value(&self.target, "destination folder")?;
                if !Path::new(dest).is_absolute() {
                    return Err("Use an absolute destination path.".into());
                }
                open = Some(PathBuf::from(dest));
                cmd(&["init", "--initial-branch", branch()?, "--", dest])
            }
            Fetch => {
                if self.remotes.is_empty() {
                    return Err("Add a remote first.".into());
                }
                let mut s = cmd(&["fetch", "--progress"]);
                s.push(if a { "--tags" } else { "--no-tags" });
                s.push(if b { "--prune" } else { "--no-prune" });
                // Pruning remote branches must not imply pruning local tags.
                s.push("--no-prune-tags");
                s.option(c, "--force");
                if d {
                    s.push("--all");
                } else {
                    let remote = self.remote()?;
                    if self.target.trim().is_empty() {
                        s.push(remote);
                    } else {
                        let branch = network_branch(&self.target, "remote branch")?;
                        // Do not also update additional destinations from an
                        // overlapping remote.<name>.fetch rule (e.g. a mirror).
                        s.push("--refmap=");
                        s.push(remote);
                        s.push(&format!(
                            "refs/heads/{branch}:refs/remotes/{remote}/{branch}"
                        ));
                    }
                }
                s
            }
            Pull => {
                network_branch(&self.branch, "checked-out branch")?;
                let source = network_branch(&self.target, "remote branch")?;
                if self.choice == 3 {
                    if !b {
                        return Err("Confirm the replacement of local history first.".into());
                    }
                    return Ok(Job {
                        title: "Match remote".into(),
                        expected_branch: Some(self.branch.clone()),
                        match_target: Some((self.remote()?.to_owned(), source.into())),
                        ..Default::default()
                    });
                }
                let mut s = cmd(&["pull", "--progress", "--no-edit"]);
                match self.choice {
                    0 => s.push("--rebase"),
                    1 => {
                        s.push("--no-rebase");
                        s.push("--ff");
                    }
                    2 => {
                        s.push("--no-rebase");
                        s.push("--ff-only");
                    }
                    _ => return Err("Choose a pull strategy.".into()),
                }
                s.push(if a { "--autostash" } else { "--no-autostash" });
                s.push(self.remote()?);
                s.push(&format!("refs/heads/{source}"));
                s
            }
            Push => {
                let source = network_branch(&self.branch, "local source branch")?;
                if !self.refs.local.is_empty()
                    && !self.refs.local.iter().any(|local| local == source)
                {
                    return Err("Select an existing local branch to push.".into());
                }
                let dest = network_branch(&self.target, "destination branch")?;
                let mut s = cmd(&["push", "--progress"]);
                s.option(a, "--set-upstream");
                s.option(b, "--tags");
                if c {
                    // Only the selected branch may be force-updated, even
                    // when the user also elects to push tags.
                    s.push(&format!("--force-with-lease=refs/heads/{dest}"));
                }
                s.option(d, "--no-verify");
                s.push(self.remote()?);
                s.push(&format!("refs/heads/{source}:refs/heads/{dest}"));
                s
            }
            GetBranch => {
                let remote = self.remote()?;
                let source = network_branch(&self.target, "remote branch")?;
                let local = if self.name.trim().is_empty() {
                    source
                } else {
                    network_branch(&self.name, "local branch")?
                };
                let short = format!("{remote}/{source}");
                let reference = format!("refs/remotes/{short}");
                let switch = if self.refs.local.iter().any(|name| name == local) {
                    if self.refs.tracking.get(local) != Some(&short) {
                        return Err(
                            "That name belongs to a different local branch. Choose another name."
                                .into(),
                        );
                    }
                    if local == self.branch {
                        return Err("Already on this branch. Use Pull to update it.".into());
                    }
                    cmd(&["switch", "--no-overwrite-ignore", "--no-guess", local])
                } else {
                    cmd(&[
                        "switch",
                        "--no-overwrite-ignore",
                        "--track",
                        "-c",
                        local,
                        &reference,
                    ])
                };
                more.push(switch);
                cmd(&[
                    "fetch",
                    "--progress",
                    "--no-tags",
                    "--no-prune",
                    "--no-recurse-submodules",
                    "--refmap=",
                    remote,
                    &format!("refs/heads/{source}:{reference}"),
                ])
            }
            Branch => {
                let mut s = if a {
                    cmd(&["switch", "-c"])
                } else {
                    cmd(&["branch"])
                };
                s.push(branch()?);
                s.push(target()?);
                s
            }
            Checkout => {
                let revision = target()?;
                let tracking = revision
                    .split_once('/')
                    .is_some_and(|(remote, _)| self.remotes.iter().any(|r| r == remote));
                if a {
                    cmd(&["switch", "--detach", revision])
                } else if tracking {
                    cmd(&["switch", "--track", revision])
                } else {
                    cmd(&["switch", revision])
                }
            }
            RenameBranch => cmd(&["branch", "-m", target()?, branch()?]),
            DeleteBranch => cmd(&["branch", if a { "-D" } else { "-d" }, target()?]),
            Tag => {
                let mut s = cmd(&["tag"]);
                if !self.note.trim().is_empty() {
                    s.push("-a");
                    s.push("-m");
                    s.push(self.note.trim());
                }
                s.push(name(&self.name, "tag name")?);
                s.push(target()?);
                s
            }
            DeleteTag => cmd(&["tag", "-d", target()?]),
            Merge => {
                let mut s = cmd(&["merge", "--no-edit"]);
                match self.choice {
                    1 => s.push("--no-ff"),
                    2 => s.push("--ff-only"),
                    3 => s.push("--squash"),
                    _ => {}
                }
                s.option(a, "--autostash");
                s.push(target()?);
                s
            }
            Rebase => {
                let mut s = cmd(&["rebase"]);
                s.option(a, "--autostash");
                s.option(b, "--rebase-merges");
                s.push(target()?);
                s
            }
            CherryPick | Revert => {
                let mut s = if self.action == CherryPick {
                    cmd(&["cherry-pick"])
                } else {
                    cmd(&["revert", "--no-edit"])
                };
                s.option(a, "--no-commit");
                if b {
                    s.push("-m");
                    s.push("1");
                }
                s.push(target()?);
                s
            }
            Reset => cmd(&[
                "reset",
                ["--mixed", "--soft", "--hard", "--keep"][self.choice],
                target()?,
                "--",
            ]),
            Stash => {
                let mut s = cmd(&["stash", "push"]);
                s.option(a, "--include-untracked");
                s.option(self.choice == 1, "--keep-index");
                if !self.note.trim().is_empty() {
                    s.push("-m");
                    s.push(self.note.trim());
                }
                s
            }
            StashBranch | StashPop | StashApply | StashDrop | StashRename | StashPatch => {
                return self.stash_job();
            }
            Discard | DeleteFile | Ours | Theirs => {
                let file = &self.target;
                if !valid_path(file) {
                    return Err("Select a file inside this repository.".into());
                }
                match self.action {
                    Discard => return Ok(Job::discard(vec![file.clone()])),
                    DeleteFile => cmd(&["clean", "-f", "--", file]),
                    _ => {
                        more.push(Job::stage(vec![file.clone()], true).steps.remove(0));
                        cmd(&[
                            "restore",
                            if self.action == Ours {
                                "--ours"
                            } else {
                                "--theirs"
                            },
                            "--",
                            file,
                        ])
                    }
                }
            }
            AddRemote => cmd(&[
                "remote",
                "add",
                name(&self.name, "remote name")?,
                location(&self.note)?,
            ]),
            EditRemote => cmd(&[
                "remote",
                "set-url",
                name(&self.target, "remote name")?,
                location(&self.note)?,
            ]),
            RemoveRemote => cmd(&["remote", "remove", name(&self.target, "remote name")?]),
            AddWorktree => {
                let mut s = cmd(&["worktree", "add"]);
                if !self.name.trim().is_empty() {
                    s.push("-b");
                    s.push(branch()?);
                }
                s.push(value(&self.note, "worktree directory")?);
                s.push(target()?);
                s
            }
            RemoveWorktree => cmd(&["worktree", "remove", target()?]),
            UpdateSubmodules => {
                let mut s = cmd(&["submodule", "update", "--init", "--progress"]);
                s.option(a, "--recursive");
                s.option(b, "--remote");
                if !self.target.is_empty() {
                    s.push("--");
                    s.push(target()?);
                }
                s
            }
            AddSubmodule => {
                let mut s = cmd(&["submodule", "add", location(&self.note)?]);
                if !self.name.trim().is_empty() {
                    s.push(value(&self.name, "path")?);
                }
                s
            }
            Bisect => match self.choice {
                0 => cmd(&[
                    "bisect",
                    "start",
                    target()?,
                    value(&self.name, "known good commit")?,
                ]),
                1 => cmd(&["bisect", "good"]),
                2 => cmd(&["bisect", "bad"]),
                3 => cmd(&["bisect", "skip"]),
                _ => cmd(&["bisect", "reset"]),
            },
            ApplyPatch => {
                let patch = target()?;
                match self.choice {
                    1 => cmd(&["apply", "--index", patch]),
                    2 => cmd(&["am", "--3way", patch]),
                    3 => cmd(&["apply", "--check", patch]),
                    _ => cmd(&["apply", patch]),
                }
            }
            FormatPatch => cmd(&[
                "format-patch",
                "-1",
                "-o",
                value(&self.name, "output directory")?,
                target()?,
            ]),
            Archive => cmd(&[
                "archive",
                "--format=zip",
                "-o",
                value(&self.name, "ZIP file path")?,
                target()?,
            ]),
            Lfs => match self.choice {
                0 => cmd(&["lfs", "pull"]),
                1 => cmd(&["lfs", "fetch"]),
                2 => cmd(&["lfs", "install", "--local"]),
                3 => cmd(&["lfs", "track", value(&self.name, "pattern")?]),
                4 => cmd(&["lfs", "untrack", value(&self.name, "pattern")?]),
                _ => cmd(&[
                    "lfs",
                    "push",
                    self.remote()?,
                    name(&self.branch, "branch name")?,
                ]),
            },
            GarbageCollect => cmd(&["gc"]),
            Continue | Abort | Skip => {
                let op = target()?;
                if !matches!(op, "merge" | "rebase" | "cherry-pick" | "am" | "revert")
                    || (self.action == Skip && op == "merge")
                {
                    return Err("This operation is unavailable.".into());
                }
                cmd(&[
                    op,
                    match self.action {
                        Continue => "--continue",
                        Abort => "--abort",
                        _ => "--skip",
                    },
                ])
            }
            Identity => {
                let email = value(&self.note, "commit email")?;
                if !email.contains('@') || email.contains([' ', '<', '>']) {
                    return Err("Enter a valid commit email.".into());
                }
                let author = value(&self.name, "commit name")?;
                if author.contains(['<', '>']) {
                    return Err("Enter a name without angle brackets.".into());
                }
                more.push(cmd(&["config", "--local", "user.email", email]));
                cmd(&["config", "--local", "user.name", author])
            }
        };
        let mut job = Job::from_step(title, step);
        job.steps.extend(more);
        let stash_before_switch =
            b && (matches!(self.action, Checkout | GetBranch) || (self.action == Branch && a));
        if stash_before_switch {
            // Fetch must succeed before touching the working tree.
            job.steps.insert(
                job.steps.len() - 1,
                cmd(&[
                    "stash",
                    "push",
                    "--include-untracked",
                    "-m",
                    "RedGit auto-stash before checkout",
                ]),
            );
        }
        job.restore_stash = (self.action == Stash && self.choice == 2) || stash_before_switch;
        if self.action == Pull {
            job.expected_branch =
                Some(network_branch(&self.branch, "checked-out branch")?.to_owned());
        }
        job.open = open;
        Ok(job)
    }
}
