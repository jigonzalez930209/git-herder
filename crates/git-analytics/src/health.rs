use git_core::{CancelToken, Repo};
use serde::{Deserialize, Serialize};

use crate::AnalyticsError;
use crate::disk::DiskUsage;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Info,
    Warning,
}

/// Every [`Alert::kind`] (the UI has a title and detail translation for each).
pub const ALERT_KINDS: [&str; 7] = [
    "merged_branches",
    "upstream_gone",
    "stale_worktrees",
    "stashes",
    "loose_objects",
    "packfiles",
    "large_files",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alert {
    pub severity: Severity,
    /// English title and detail (logs, diagnostics, caches written before `kind`).
    pub title: String,
    pub detail: String,
    /// Stable id for translations: `merged_branches`, `upstream_gone`, `stale_worktrees`,
    /// `stashes`, `loose_objects`, `packfiles`, `large_files`.
    #[serde(default)]
    pub kind: String,
    /// Values for the `{}` placeholders of the translated detail, in order.
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub total_commits: u64,
    pub local_branches: usize,
    pub remote_branches: usize,
    pub stale_branches: usize,
    pub merged_branches: Vec<String>,
    pub gone_branches: Vec<String>,
    pub stashes: usize,
    pub tags: usize,
    pub worktrees: usize,
    pub stale_worktrees: usize,
    pub last_commit: Option<i64>,
    pub alerts: Vec<Alert>,
}

pub const LARGE_FILE: u64 = 5 * 1024 * 1024;
const STALE_AFTER: i64 = 90 * 86_400;

pub fn analyze_health(
    repo: &Repo,
    disk: Option<&DiskUsage>,
    now: i64,
    cancel: &CancelToken,
) -> Result<Health, AnalyticsError> {
    let g = AnalyticsError::from_git;
    let mut h = Health {
        total_commits: repo.commit_count(cancel).map_err(g)?,
        ..Default::default()
    };
    let branches = repo.branches(cancel).map_err(g)?;
    let head = branches.iter().find(|b| b.is_head).map(|b| b.name.clone());
    for b in &branches {
        if b.is_remote {
            h.remote_branches += 1;
            continue;
        }
        h.local_branches += 1;
        if now - b.committer_time > STALE_AFTER {
            h.stale_branches += 1;
        }
        if b.upstream_gone {
            h.gone_branches.push(b.name.clone());
        }
        h.last_commit = Some(
            h.last_commit
                .map_or(b.committer_time, |x| x.max(b.committer_time)),
        );
    }
    if let Some(head) = &head {
        h.merged_branches = repo.merged_branches(head, cancel).map_err(g)?;
    }
    h.stashes = repo.stashes(cancel).map_err(g)?.len();
    h.tags = repo.tags(cancel).map_err(g)?.len();
    let wts = repo.worktrees(cancel).map_err(g)?;
    h.worktrees = wts.len();
    h.stale_worktrees = wts.iter().filter(|w| w.prunable).count();

    let mut alert = |severity, kind: &str, args: Vec<String>, title: &str, detail: String| {
        debug_assert!(ALERT_KINDS.contains(&kind), "unlisted alert kind {kind}");
        h.alerts.push(Alert {
            severity,
            title: title.to_owned(),
            detail,
            kind: kind.to_owned(),
            args,
        })
    };
    if !h.merged_branches.is_empty() {
        alert(
            Severity::Info,
            "merged_branches",
            vec![h.merged_branches.len().to_string(), h.merged_branches.join(", ")],
            "Merged branches",
            format!(
                "{} local branches are already merged: {}",
                h.merged_branches.len(),
                h.merged_branches.join(", ")
            ),
        );
    }
    if !h.gone_branches.is_empty() {
        alert(
            Severity::Warning,
            "upstream_gone",
            vec![h.gone_branches.len().to_string(), h.gone_branches.join(", ")],
            "Upstream gone",
            format!(
                "{} branches track a deleted remote branch: {}",
                h.gone_branches.len(),
                h.gone_branches.join(", ")
            ),
        );
    }
    if h.stale_worktrees > 0 {
        alert(
            Severity::Warning,
            "stale_worktrees",
            vec![h.stale_worktrees.to_string()],
            "Stale worktrees",
            format!(
                "{} worktrees point to missing directories (prune them)",
                h.stale_worktrees
            ),
        );
    }
    if h.stashes >= 5 {
        alert(
            Severity::Info,
            "stashes",
            vec![h.stashes.to_string()],
            "Accumulated stashes",
            format!("{} stashes are stored", h.stashes),
        );
    }
    if let Some(d) = disk {
        if d.git.loose_count > 6_700 {
            alert(
                Severity::Warning,
                "loose_objects",
                vec![d.git.loose_count.to_string()],
                "Fragmented .git",
                format!("{} loose objects: run `git gc`", d.git.loose_count),
            );
        }
        if d.git.pack_count > 50 {
            alert(
                Severity::Warning,
                "packfiles",
                vec![d.git.pack_count.to_string()],
                "Many packfiles",
                format!("{} packs: run `git maintenance run`", d.git.pack_count),
            );
        }
        let large: Vec<String> = d
            .largest_tracked
            .iter()
            .filter(|(_, s)| *s > LARGE_FILE)
            .map(|(p, s)| format!("{p} ({:.1} MB)", *s as f64 / 1_048_576.0))
            .collect();
        if !large.is_empty() {
            alert(
                Severity::Warning,
                "large_files",
                vec![large.join(", ")],
                "Large tracked files",
                format!("Consider Git LFS for: {}", large.join(", ")),
            );
        }
    }
    Ok(h)
}
