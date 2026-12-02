//! Workspace snapshots: record every repository's branch / commit / dirty state under a
//! name, compare two snapshots, see the workspace at a past date, and restore one —
//! uncommitted work is stashed first and every step goes through the operations journal
//! (so the whole restore can be undone).
use git_core::{CancelToken, Repo};
use repo_store::{ProjectId, RepoState};

use crate::ops::GitOp;

/// The state of one repository now.
pub fn capture(id: ProjectId, repo: &Repo, c: &CancelToken) -> Result<RepoState, String> {
    let s = repo.status(c).map_err(|e| e.to_string())?;
    Ok(RepoState {
        project: id,
        branch: s.branch.clone(),
        head: s.head_oid.clone().unwrap_or_default(),
        dirty: s.is_dirty(),
    })
}

/// How one repository differs between two snapshots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoDiff {
    pub project: ProjectId,
    pub from: Option<RepoState>,
    pub to: Option<RepoState>,
    /// Commits only in `to` / only in `from` (when both heads are known).
    pub ahead: usize,
    pub behind: usize,
}

/// Differences between two snapshots (repositories whose state changed).
pub fn diff(
    from: &[RepoState],
    to: &[RepoState],
    count: impl Fn(ProjectId, &str, &str) -> (usize, usize),
) -> Vec<RepoDiff> {
    let mut ids: Vec<ProjectId> = from.iter().chain(to).map(|r| r.project).collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| {
            let a = from.iter().find(|r| r.project == id).cloned();
            let b = to.iter().find(|r| r.project == id).cloned();
            if a == b {
                return None;
            }
            let (ahead, behind) = match (&a, &b) {
                (Some(a), Some(b)) if a.head != b.head => count(id, &a.head, &b.head),
                _ => (0, 0),
            };
            Some(RepoDiff {
                project: id,
                from: a,
                to: b,
                ahead,
                behind,
            })
        })
        .collect()
}

/// The operations that bring a repository back to `target`: stash its uncommitted work,
/// then check out the branch (if it still points at the recorded commit) or the commit
/// itself. Empty when it is already there.
pub fn restore_ops(now: &RepoState, target: &RepoState, branch_tip: Option<&str>, name: &str) -> Vec<GitOp> {
    let mut ops = Vec::new();
    let same_place = now.head == target.head && now.branch == target.branch;
    if same_place && !now.dirty {
        return ops;
    }
    if now.dirty && !same_place {
        ops.push(GitOp::StashPush {
            message: Some(format!("git-herder: before restoring snapshot {name}")),
            include_untracked: true,
            paths: Vec::new(),
        });
    }
    if !same_place {
        match &target.branch {
            Some(b) if branch_tip == Some(target.head.as_str()) => ops.push(GitOp::Checkout {
                target: b.clone(),
                auto_stash: false,
            }),
            _ => ops.push(GitOp::CheckoutDetached(target.head.clone())),
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(branch: Option<&str>, head: &str, dirty: bool) -> RepoState {
        RepoState {
            project: 1,
            branch: branch.map(str::to_owned),
            head: head.into(),
            dirty,
        }
    }

    #[test]
    fn restore_plans() {
        let target = st(Some("main"), "aaa", false);
        assert!(restore_ops(&st(Some("main"), "aaa", false), &target, Some("aaa"), "x").is_empty());
        // Elsewhere and dirty: stash, then the branch (still at the recorded commit).
        let ops = restore_ops(&st(Some("feat"), "bbb", true), &target, Some("aaa"), "x");
        assert!(matches!(ops[0], GitOp::StashPush { .. }));
        assert!(matches!(&ops[1], GitOp::Checkout { target, .. } if target == "main"));
        // The branch moved on since: the recorded commit, detached.
        let ops = restore_ops(&st(Some("feat"), "bbb", false), &target, Some("ccc"), "x");
        assert_eq!(ops.len(), 1);
        assert!(matches!(&ops[0], GitOp::CheckoutDetached(h) if h == "aaa"));
    }

    #[test]
    fn snapshot_diff() {
        let a = vec![st(Some("main"), "aaa", false)];
        let b = vec![st(Some("main"), "bbb", false)];
        let d = diff(&a, &b, |_, _, _| (3, 0));
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].ahead, d[0].behind), (3, 0));
        assert!(diff(&a, &a, |_, _, _| (0, 0)).is_empty());
    }
}
