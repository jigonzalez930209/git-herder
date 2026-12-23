//! "Needs attention": what in each repository is waiting for the user — work not pushed,
//! commits to pull, a half-finished merge or rebase, a detached HEAD, forgotten stashes,
//! branches whose upstream was deleted or that nobody touched for months — each with the
//! action that resolves it. Pure functions over the last known status and refs.
use git_core::{InProgressOp, RepoStatus};

use super::*;
use crate::engine::RepoInfo;
use crate::ops::GitOp;

/// A local branch untouched for this long (and not checked out) is "stale".
pub const STALE_DAYS: i64 = 90;
/// Stashes older than this are "forgotten".
pub const OLD_STASH_DAYS: i64 = 14;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Attention {
    // Ordered by urgency (most urgent first).
    Missing,
    InProgress(InProgressOp),
    Conflicts(usize),
    Detached,
    Unpushed(u32),
    Behind(u32),
    UpstreamGone(String),
    /// Other local branches with commits not pushed: (count of branches).
    BranchesAhead(usize),
    OldStashes(usize),
    StaleBranches(usize),
    Uncommitted(usize),
}

/// Everything that needs attention in one repository.
pub fn attention(missing: bool, s: Option<&RepoStatus>, info: Option<&RepoInfo>, now: i64) -> Vec<Attention> {
    let mut out = Vec::new();
    if missing {
        return vec![Attention::Missing];
    }
    if let Some(s) = s {
        if let Some(op) = s.operation {
            out.push(Attention::InProgress(op));
        }
        let conflicts = s.entries.iter().filter(|e| e.is_conflicted()).count();
        if conflicts > 0 {
            out.push(Attention::Conflicts(conflicts));
        }
        if s.detached && !s.unborn {
            out.push(Attention::Detached);
        }
        if s.ahead > 0 {
            out.push(Attention::Unpushed(s.ahead));
        }
        if s.behind > 0 {
            out.push(Attention::Behind(s.behind));
        }
        if s.is_dirty() && conflicts == 0 {
            out.push(Attention::Uncommitted(s.entries.len()));
        }
    }
    if let Some(i) = info {
        let local = i.branches.iter().filter(|b| !b.is_remote);
        for b in local.clone().filter(|b| b.is_head && b.upstream_gone) {
            out.push(Attention::UpstreamGone(b.name.clone()));
        }
        let ahead = local.clone().filter(|b| !b.is_head && b.ahead > 0).count();
        if ahead > 0 {
            out.push(Attention::BranchesAhead(ahead));
        }
        let stale = local
            .filter(|b| !b.is_head && now - b.committer_time > STALE_DAYS * 86_400)
            .count();
        if stale > 0 {
            out.push(Attention::StaleBranches(stale));
        }
        let old = i
            .stashes
            .iter()
            .filter(|x| now - x.time > OLD_STASH_DAYS * 86_400)
            .count();
        if old > 0 {
            out.push(Attention::OldStashes(old));
        }
    }
    out.sort();
    out
}

impl Attention {
    pub fn text(&self) -> String {
        match self {
            Attention::Missing => t("attention.missing").to_owned(),
            Attention::InProgress(op) => tf("attention.in_progress", &[&crate::ops::progress_text(*op)]),
            Attention::Conflicts(n) => tf("attention.conflicts", &[n]),
            Attention::Detached => t("attention.detached").to_owned(),
            Attention::Unpushed(n) => tf("attention.unpushed", &[n]),
            Attention::Behind(n) => tf("attention.behind", &[n]),
            Attention::UpstreamGone(b) => tf("attention.upstream_gone", &[b]),
            Attention::BranchesAhead(n) => tf("attention.branches_ahead", &[n]),
            Attention::OldStashes(n) => tf("attention.old_stashes", &[n, &OLD_STASH_DAYS]),
            Attention::StaleBranches(n) => tf("attention.stale_branches", &[n, &STALE_DAYS]),
            Attention::Uncommitted(n) => tf("attention.uncommitted", &[n]),
        }
    }

    /// `true` for what can block work or lose it; shown first and highlighted.
    pub fn urgent(&self) -> bool {
        matches!(
            self,
            Attention::Missing | Attention::InProgress(_) | Attention::Conflicts(_) | Attention::Detached
        )
    }

    /// The fix: its button label and the commands it sends.
    pub fn fix(&self, id: ProjectId) -> (String, Vec<Cmd>) {
        let open = |view: crate::state::InspectorTab| vec![Cmd::OpenTab(id), Cmd::ShowView(id, view)];
        use crate::state::InspectorTab as V;
        match self {
            Attention::Unpushed(_) => (
                t("attention.fix.push").to_owned(),
                vec![Cmd::Git(id, BulkOp::Push.git_op())],
            ),
            Attention::Behind(_) => (
                t("attention.fix.pull").to_owned(),
                vec![Cmd::Git(id, GitOp::Pull(PullStrategy::FastForwardOnly))],
            ),
            Attention::UpstreamGone(_) | Attention::BranchesAhead(_) | Attention::StaleBranches(_) => {
                (t("attention.fix.branches").to_owned(), open(V::Branches))
            }
            Attention::OldStashes(_) => (t("attention.fix.stashes").to_owned(), open(V::Stashes)),
            Attention::Uncommitted(_) | Attention::Conflicts(_) => {
                (t("attention.fix.changes").to_owned(), open(V::Changes))
            }
            Attention::Missing | Attention::InProgress(_) | Attention::Detached => {
                (t("attention.fix.open").to_owned(), vec![Cmd::OpenTab(id)])
            }
        }
    }
}

impl App {
    /// Every repository with something to look at, most urgent first.
    pub fn attention_board(&self) -> Vec<(ProjectId, Vec<Attention>)> {
        let now = crate::app::now_secs();
        let mut out: Vec<(ProjectId, Vec<Attention>)> = self
            .store
            .data
            .sorted_ids()
            .into_iter()
            .filter_map(|id| {
                let v = self.views.get(&id);
                let a = attention(
                    v.is_some_and(|v| v.missing),
                    v.and_then(|v| v.status.as_ref()),
                    v.and_then(|v| v.info.as_ref()),
                    now,
                );
                (!a.is_empty()).then_some((id, a))
            })
            .collect();
        out.sort_by_key(|(_, a)| a.first().cloned());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git_core::Branch;

    fn branch(name: &str, head: bool, ahead: u32, gone: bool, time: i64) -> Branch {
        Branch {
            name: name.into(),
            full_ref: format!("refs/heads/{name}"),
            oid: "0".into(),
            is_remote: false,
            is_head: head,
            upstream: Some(format!("origin/{name}")),
            ahead,
            behind: 0,
            upstream_gone: gone,
            committer_time: time,
            subject: String::new(),
        }
    }

    #[test]
    fn clean_repository_needs_nothing() {
        let s = RepoStatus {
            branch: Some("main".into()),
            ..Default::default()
        };
        assert!(attention(false, Some(&s), None, 0).is_empty());
    }

    #[test]
    fn findings_are_ordered_by_urgency() {
        let now = 1_000 * 86_400;
        let s = RepoStatus {
            detached: true,
            ahead: 2,
            behind: 1,
            operation: Some(InProgressOp::Rebase),
            ..Default::default()
        };
        let info = RepoInfo {
            branches: vec![
                branch("main", true, 0, true, now),
                branch("old", false, 0, false, now - 200 * 86_400),
                branch("wip", false, 3, false, now),
            ],
            ..Default::default()
        };
        let a = attention(false, Some(&s), Some(&info), now);
        assert_eq!(
            a,
            vec![
                Attention::InProgress(InProgressOp::Rebase),
                Attention::Detached,
                Attention::Unpushed(2),
                Attention::Behind(1),
                Attention::UpstreamGone("main".into()),
                Attention::BranchesAhead(1),
                Attention::StaleBranches(1),
            ]
        );
        assert!(a[0].urgent() && !a[2].urgent());
        assert_eq!(attention(true, Some(&s), None, now), vec![Attention::Missing]);
    }
}
