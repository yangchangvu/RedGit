use super::{Commit, DATE, Result, text};
use std::{collections::HashMap, path::Path};

impl Commit {
    pub fn is_stash(&self) -> bool {
        // Git forbids "@{" in branch and tag names.
        self.refs.starts_with("stash@{")
    }

    pub fn stash_label(&self) -> &str {
        if (self.subject.starts_with("On ") || self.subject.starts_with("WIP on "))
            && let Some((_, label)) = self.subject.split_once(": ")
            && !label.is_empty()
        {
            return label;
        }
        &self.subject
    }
}

pub(super) fn list(repo: &Path) -> Result<Vec<Commit>> {
    // %gs is the reflog label (which can change independently of the commit).
    // Number from the unfiltered log; --date changes Git's %gd into a timestamp.
    let data = text(
        repo,
        &[
            "stash",
            "list",
            "-z",
            "--no-show-signature",
            "--no-notes",
            DATE,
            "--format=%H%x00%P%x00%aN%x00%aE%x00%cd%x00%gs",
        ],
    )?;
    let mut fields = data.split_terminator('\0');
    let mut rows = Vec::new();
    while let Some(sha) = fields.next() {
        let mut field = || fields.next().ok_or("Incomplete stash metadata.");
        // The other parents are the index and untracked snapshots, not history lanes.
        let parents = field()?
            .split_whitespace()
            .take(1)
            .map(str::to_owned)
            .collect();
        rows.push(Commit {
            sha: sha.to_owned(),
            parents,
            author: field()?.into(),
            email: field()?.into(),
            date: field()?.into(),
            subject: field()?.into(),
            refs: format!("stash@{{{}}}", rows.len()),
            ..Default::default()
        });
    }
    Ok(rows)
}

/// Only weave into a complete, unfiltered graph. For an explicitly selected
/// stash outside the loaded history, show a standalone row until its base loads.
pub fn place_stashes(rows: &mut Vec<Commit>, stashes: &[Commit], selected: &str) {
    rows.retain(|row| !row.is_stash());
    if stashes.is_empty() {
        return;
    }
    let mut by_base = HashMap::new();
    for stash in stashes {
        if let Some(base) = stash.parents.first() {
            by_base
                .entry(base.as_str())
                .or_insert_with(Vec::new)
                .push(stash);
        }
    }
    let mut merged: Vec<Commit> = Vec::with_capacity(rows.len() + stashes.len());
    for row in rows.drain(..) {
        if let Some(entries) = by_base.remove(row.sha.as_str()) {
            // Keep the worker's original lanes and colors intact. Only bridge
            // the edges that cross these extra rows, including at a merge.
            let mut carry = Vec::new();
            if let Some(previous) = merged.last() {
                for &(_, to, color) in &previous.edges {
                    if !carry.iter().any(|&(_, end, _)| end == to) {
                        carry.push((to, to, color));
                    }
                }
            }
            let lane = carry
                .iter()
                .map(|&(_, to, _)| to)
                .max()
                .unwrap_or(0)
                .max(row.lane)
                + 1;
            for entry in entries {
                let mut node = entry.clone();
                node.lane = lane;
                node.lanes = lane + 1;
                node.color = row.color + 1;
                node.edges.push((lane, row.lane, row.color));
                node.edges.extend_from_slice(&carry);
                merged.push(node);
                if !carry.iter().any(|&(_, end, _)| end == row.lane) {
                    carry.push((row.lane, row.lane, row.color));
                }
            }
        }
        merged.push(row);
    }
    if let Some(stash) = stashes.iter().find(|s| s.sha == selected)
        && !merged.iter().any(|c| c.sha == selected)
    {
        merged.insert(0, stash.clone());
    }
    *rows = merged;
}
