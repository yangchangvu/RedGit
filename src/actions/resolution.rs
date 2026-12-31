//! Working file checks shared by the conflict editor and the Git worker.
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
const MAX_TEXT: usize = 2 * 1024 * 1024;

fn check_link(info: &fs::Metadata) -> Result<(), String> {
    if info.is_symlink() {
        return Err("Symbolic links cannot be resolved here.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes() & 0x400 != 0 {
            return Err("Linked directories and reparse points are not supported.".into());
        }
    }
    Ok(())
}

pub fn read_resolution_file(
    root: &Path,
    path: &str,
) -> Result<(PathBuf, String, fs::Permissions), String> {
    if path.is_empty()
        || path.contains([':', '\\', '\0'])
        || path.split('/').any(|part| {
            part.is_empty()
                || part.ends_with([' ', '.'])
                || part.eq_ignore_ascii_case(".git")
                || !matches!(
                    Path::new(part).components().next(),
                    Some(std::path::Component::Normal(_))
                )
        })
    {
        return Err("Expected a file inside this worktree.".into());
    }
    check_link(&root.symlink_metadata().map_err(|e| e.to_string())?)?;
    let mut file = root.to_owned();
    for segment in path.split('/') {
        file.push(segment);
        check_link(&file.symlink_metadata().map_err(|e| e.to_string())?)?;
    }
    let real = file.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(root.canonicalize().map_err(|e| e.to_string())?) {
        return Err("Cannot edit a file outside this worktree.".into());
    }
    let meta = real.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.permissions().readonly() {
        return Err("Expected a writable regular file.".into());
    }
    if meta.len() > MAX_TEXT as u64 {
        return Err("Use an external editor for files over 2 MiB.".into());
    }
    let mut text = String::new();
    fs::File::open(&real)
        .map_err(|e| e.to_string())?
        .take(MAX_TEXT as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "Expected a UTF-8 text file.".to_string())?;
    if text.len() > MAX_TEXT || text.contains('\0') {
        return Err("Expected a UTF-8 text file up to 2 MiB.".into());
    }
    Ok((real, text, meta.permissions()))
}

// Snapshot the exact unmerged entries too. Git may have replaced either
// side of this conflict without changing the working file.
pub(super) struct Resolution {
    root: PathBuf,
    path: String,
    content: String,
    stages: Vec<u8>,
}

impl Resolution {
    pub(super) fn verify(&self, root: &Path) -> Result<(), String> {
        let stale =
            "The file or its conflict changed. Reopen Resolve conflicts to review it again.";
        if root != self.root
            || read_resolution_file(root, &self.path)?.1 != self.content
            || crate::engine::unmerged(root, &self.path)? != self.stages
        {
            return Err(stale.into());
        }
        Ok(())
    }
}

impl super::Job {
    /// Prepare read-only diffs. Only running the returned job stages the file.
    pub fn review_resolution(
        root: &Path,
        path: &str,
        content: String,
    ) -> Result<(Self, [Option<String>; 2]), String> {
        let stages = crate::engine::unmerged(root, path)?;
        if stages.is_empty() {
            return Err("This file is no longer unmerged. Refresh Local Changes.".into());
        }
        let mut sides = [None, None];
        for (i, mode) in ["ours", "theirs"].iter().enumerate() {
            let stage = b'2' + i as u8;
            if !stages.split(|b| *b == 0).any(|row| {
                row.split(|b| *b == b'\t')
                    .next()
                    .is_some_and(|s| s.last() == Some(&stage))
            }) {
                continue;
            }
            let patch = crate::engine::diff(root, mode, "", path, "")?;
            let patch = if patch.starts_with("* Unmerged path ") {
                patch
                    .split_once('\n')
                    .map_or("", |(_, rest)| rest)
                    .to_owned()
            } else {
                patch
            };
            sides[i] = Some(patch);
        }
        if sides.iter().all(Option::is_none) {
            return Err("No file versions available for comparison.".into());
        }
        let snapshot = Resolution {
            root: root.to_owned(),
            path: path.into(),
            content,
            stages,
        };
        snapshot.verify(root)?;
        let mut job = Self::from_step("Mark resolved", super::Step::cmd(&["add", "--", path]));
        job.resolution = Some(Box::new(snapshot));
        Ok((job, sides))
    }
}
