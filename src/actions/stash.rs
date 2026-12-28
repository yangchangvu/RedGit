use super::*;
use std::{fs, process::Command};

#[derive(Clone)]
pub(super) struct Target {
    index: usize,
    sha: String,
    pub(super) subject: String,
}

impl Target {
    fn key(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }

    // A background refresh or a terminal can renumber stash@{n} while a dialog is open.
    pub(super) fn verify(&self, dir: &Path, env: &[(String, String)]) -> Result<(), String> {
        let output = runner::git(dir, env)
            .args([
                "stash",
                "list",
                "--no-show-signature",
                "--no-notes",
                "--format=%H%x00%gs",
            ])
            .output()
            .map_err(|e| e.to_string())?;
        let raw = String::from_utf8_lossy(&output.stdout);
        let row = raw.lines().nth(self.index).and_then(|s| s.split_once('\0'));
        if !output.status.success() || row != Some((&self.sha, &self.subject)) {
            return Err("The stash list changed. Refresh and select the stash again.".into());
        }
        Ok(())
    }
}

impl Dialog {
    pub(super) fn attach_stash(&mut self, refs: &crate::engine::Refs) {
        use Action::*;
        if !matches!(
            self.action,
            StashBranch | StashDrop | StashApply | StashPop | StashPatch | StashRename
        ) {
            return;
        }
        if let Some((index, row)) = refs
            .stashes
            .iter()
            .enumerate()
            .find(|(_, s)| s.refs == self.target)
        {
            self.stash = Some(Target {
                index,
                sha: row.sha.clone(),
                subject: row.subject.clone(),
            });
            if self.action == StashRename {
                self.name = row.stash_label().into();
            }
        }
    }

    pub(super) fn stash_job(&self) -> Result<Job, String> {
        use Action::*;
        let stash = self.stash.as_ref().ok_or("Select an existing stash.")?;
        let key = stash.key();
        let mut steps = Vec::new();
        let mut step = match self.action {
            StashApply | StashPop => {
                let mut step = Step::cmd(&[
                    "stash",
                    if self.action == StashApply {
                        "apply"
                    } else {
                        "pop"
                    },
                ]);
                step.option(self.flags[0], "--index");
                step.push(&key);
                step
            }
            StashBranch => Step::cmd(&[
                "stash",
                "branch",
                commands::name(&self.name, "branch name")?,
                &key,
            ]),
            StashDrop => Step::cmd(&["stash", "drop", &key]),
            StashPatch => {
                if self.name.trim().is_empty() {
                    return Err("Choose a new patch file.".into());
                }
                let mut step = Step::cmd(&[
                    "stash",
                    "show",
                    "--include-untracked",
                    "--patch",
                    "--binary",
                    "--full-index",
                    "--no-color",
                    "--no-ext-diff",
                    "--no-textconv",
                    &stash.sha,
                ]);
                step.patch = Some(self.name.trim().into());
                step
            }
            StashRename => {
                let name = self.name.trim();
                if name.is_empty() || name.chars().any(char::is_control) {
                    return Err("Enter a stash name on one line.".into());
                }
                let subject = match stash.subject.split_once(": ") {
                    Some((prefix, _))
                        if prefix.starts_with("On ") || prefix.starts_with("WIP on ") =>
                    {
                        format!("{prefix}: {name}")
                    }
                    _ => name.into(),
                };
                if subject == stash.subject {
                    return Err("Enter a different stash name.".into());
                }
                // Store before dropping. A failure must never lose the original snapshot.
                // 'stash store' alone is a no-op if the object is already the tip.
                let mut previous = stash.clone();
                previous.index += 1;
                let mut drop = Step::cmd(&["stash", "drop", &previous.key()]);
                drop.stash_guard = Some(previous);
                steps.push(drop);
                if stash.index == 0 {
                    Step::cmd(&[
                        "reflog",
                        "write",
                        "refs/stash",
                        &stash.sha,
                        &stash.sha,
                        &subject,
                    ])
                } else {
                    Step::cmd(&["stash", "store", "-m", &subject, &stash.sha])
                }
            }
            _ => unreachable!(),
        };
        step.stash_guard = Some(stash.clone());
        steps.insert(0, step);
        Ok(Job {
            title: self.action.label().into(),
            steps,
            ..Job::default()
        })
    }
}

// Stream binary patches directly to a new file. Never put patch contents into the UI log.
pub(super) struct Patch {
    path: PathBuf,
    pub(super) complete: bool,
}

impl Patch {
    pub(super) fn open(dir: &Path, path: &Path, cmd: &mut Command) -> Result<Self, String> {
        let path = dir.join(path);
        let output =
            fs::File::create_new(&path).map_err(|e| format!("Cannot create patch: {e}"))?;
        cmd.stdout(output);
        Ok(Self {
            path,
            complete: false,
        })
    }
}

impl Drop for Patch {
    fn drop(&mut self) {
        if !self.complete {
            let _ = fs::remove_file(&self.path);
        }
    }
}
