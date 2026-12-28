//! Read-only, local preview for one repository. Listing directories never invokes Git.
use super::{Commit, Result, command, current_history, status};
use std::{fs, io::Read, path::Path};

#[derive(Default)]
pub struct Tip {
    pub name: String,
    pub subject: String,
    pub date: String,
}

#[derive(Default)]
pub struct Overview {
    pub branch: String,
    pub remotes: Vec<String>,
    pub branches: Vec<Tip>,
    pub tags: Vec<Tip>,
    pub total: Option<usize>,
    pub recent: Vec<Commit>,
    pub readme: String,
}

fn readme(root: &Path) -> String {
    for name in ["README.md", "README.rst", "README.txt", "README"] {
        let path = root.join(name);
        if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
            continue;
        }
        if let Ok(file) = fs::File::open(path) {
            let mut buf = Vec::new();
            if file.take(32769).read_to_end(&mut buf).is_ok() && !buf.contains(&0) {
                let mut text = String::from_utf8_lossy(&buf).into_owned();
                if buf.len() > 32768 {
                    text.push_str("\n…");
                }
                return text;
            }
        }
    }
    String::new()
}

pub fn overview(root: &Path) -> Result<Overview> {
    // Never fall through to Git's discovery of an unrelated parent checkout.
    if !root.join(".git").exists() {
        return Err("This checkout is no longer available at this location.".into());
    }
    let query = |args: &[&str]| {
        let output = command(root)
            .env("GIT_NO_LAZY_FETCH", "1")
            .args(args)
            .output()
            .map_err(|_| "Cannot start Git.")?;
        if !output.status.success() {
            return Err("Cannot read repository metadata.".to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let mut info = Overview::default();
    let refs = query(&[
        "for-each-ref",
        "--sort=-creatordate",
        "--format=%(refname)%00%(creatordate:short)%00%(subject)",
        "refs/heads",
        "refs/remotes",
        "refs/tags",
    ])?;
    for line in refs.lines() {
        let mut fields = line.splitn(3, '\0');
        let (Some(reference), Some(date), Some(subject)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (list, name) = if let Some(name) = reference.strip_prefix("refs/tags/") {
            (&mut info.tags, name)
        } else if let Some(name) = reference.strip_prefix("refs/heads/") {
            (&mut info.branches, name)
        } else if let Some(name) = reference.strip_prefix("refs/remotes/") {
            if name.ends_with("/HEAD") {
                continue;
            }
            (&mut info.branches, name)
        } else {
            continue;
        };
        list.push(Tip {
            name: name.into(),
            date: date.into(),
            subject: subject.into(),
        });
    }
    info.branch = query(&["symbolic-ref", "--short", "-q", "HEAD"])
        .unwrap_or_default()
        .trim_end()
        .into();
    info.recent = current_history(root, 100, "", "")?;
    if info.branch.is_empty()
        && let Some(tip) = info.recent.first()
    {
        info.branch = format!("Detached · {}", &tip.sha[..8]);
    }
    info.total = if info.recent.len() < 100 {
        Some(info.recent.len())
    } else {
        query(&["rev-list", "--count", "HEAD"])
            .ok()
            .and_then(|s| s.trim().parse().ok())
    };
    info.remotes = query(&["remote"])
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    info.readme = readme(root);
    Ok(info)
}

// Run separately so a large working tree cannot delay the summary.
pub fn change_count(root: &Path) -> Option<usize> {
    if !root.join(".git").exists() {
        return None;
    }
    status(root).ok().map(|changes| changes.len())
}
