//! Every user-triggered mutating Git action, executed through the journal so it can be
//! undone. This module has no UI dependency and is covered by integration tests.
mod run;
#[allow(unused_imports)]
pub use run::*;
pub mod sandbox;
pub mod secrets;
mod warnings;
use std::collections::BTreeSet;
use std::path::PathBuf;
#[allow(unused_imports)]
pub use warnings::*;

use git_core::diff::{FileDiff, build_partial_patch};
use git_core::repo::{CloneOptions, CommitOptions, PushOptions, SequencerAction};
use git_core::{
    BisectMark, CancelToken, ConflictSide, FailureKind, GitError, InProgressOp, MergeMode, PullStrategy,
    RebaseTodoItem, Repo, ResetMode,
};
use git_ops_journal::{Journal, OpKind};
use parking_lot::Mutex;

/// A mutating action requested by the user.
#[derive(Clone, Debug)]
pub enum GitOp {
    Stage(Vec<String>),
    StageAll,
    /// Rename or move a tracked file (`git mv`; also case-only renames).
    Rename {
        from: String,
        to: String,
    },
    Unstage(Vec<String>),
    UnstageAll,
    /// Stage (or unstage with `reverse`) selected lines of one hunk.
    StageLines {
        file: Box<FileDiff>,
        hunk: usize,
        lines: BTreeSet<usize>,
        reverse: bool,
    },
    /// Discard selected lines of an unstaged hunk.
    DiscardLines {
        file: Box<FileDiff>,
        hunk: usize,
        lines: BTreeSet<usize>,
    },
    Discard {
        tracked: Vec<String>,
        untracked: Vec<String>,
    },
    Ignore {
        pattern: String,
        local: bool,
    },
    Commit {
        message: String,
        amend: bool,
        signoff: bool,
        no_verify: bool,
        /// Stage every change first (`add -A`): one click when nothing is staged.
        all: bool,
    },
    Checkout {
        target: String,
        auto_stash: bool,
    },
    CheckoutRemote {
        remote_branch: String,
        local: String,
    },
    CheckoutDetached(String),
    CreateBranch {
        name: String,
        start: Option<String>,
        checkout: bool,
    },
    RenameBranch {
        old: String,
        new: String,
    },
    DeleteBranch {
        name: String,
        force: bool,
    },
    DeleteRemoteBranch {
        remote: String,
        branch: String,
    },
    SetUpstream {
        branch: String,
        upstream: String,
    },
    Merge {
        rev: String,
        mode: MergeMode,
    },
    Rebase {
        onto: String,
    },
    RebaseInteractive {
        base: String,
        todo: Vec<RebaseTodoItem>,
    },
    CherryPick(String),
    Revert(String),
    Reset {
        rev: String,
        mode: ResetMode,
    },
    Sequencer {
        op: InProgressOp,
        action: SequencerAction,
    },
    ResolveSide {
        path: String,
        side: ConflictSide,
    },
    ResolveWith {
        path: String,
        content: String,
    },
    MarkResolved(String),
    CreateTag {
        name: String,
        rev: String,
        message: Option<String>,
    },
    DeleteTag(String),
    /// Add or replace the note of a commit.
    SetNote {
        rev: String,
        text: String,
    },
    RemoveNote(String),
    StashPush {
        message: Option<String>,
        include_untracked: bool,
        paths: Vec<String>,
    },
    StashApply {
        index: usize,
        pop: bool,
    },
    StashDrop {
        index: usize,
    },
    Fetch {
        remote: Option<String>,
        prune: bool,
    },
    FetchAllBranches,
    Pull(PullStrategy),
    Push {
        remote: Option<String>,
        branch: Option<String>,
        set_upstream: bool,
        force_with_lease: bool,
        tags: bool,
    },
    RemoteAdd {
        name: String,
        url: String,
    },
    RemoteRename {
        old: String,
        new: String,
    },
    RemoteRemove(String),
    RemoteSetUrl {
        name: String,
        url: String,
    },
    RemotePrune(String),
    BisectStart {
        bad: String,
        good: String,
    },
    BisectMark(BisectMark),
    BisectReset,
    WorktreeAdd {
        path: PathBuf,
        branch: Option<String>,
        new_branch: Option<String>,
    },
    WorktreeRemove {
        path: PathBuf,
        force: bool,
    },
    WorktreePrune,
    SubmoduleUpdate {
        init: bool,
    },
    SubmoduleSync,
    /// Git LFS: lock / unlock a file on the server, download the checked-out content.
    LfsLock(String),
    LfsUnlock {
        path: String,
        force: bool,
    },
    LfsPull,
    GcAuto,
    Maintenance,
    /// Register / unregister scheduled background maintenance.
    MaintenanceStart,
    MaintenanceStop,
    Prune,
    Undo(u64),
}

impl GitOp {
    /// Short label for the operations list and the scheduler monitor.
    pub fn label(&self) -> String {
        match self {
            GitOp::Stage(p) => format!("Stage {}", count(p)),
            GitOp::StageAll => "Stage all".into(),
            GitOp::Rename { from, to } => format!("Rename {from} -> {to}"),
            GitOp::Unstage(p) => format!("Unstage {}", count(p)),
            GitOp::UnstageAll => "Unstage all".into(),
            GitOp::StageLines { reverse, file, .. } => {
                format!(
                    "{} lines in {}",
                    if *reverse { "Unstage" } else { "Stage" },
                    file.path()
                )
            }
            GitOp::DiscardLines { file, .. } => format!("Discard lines in {}", file.path()),
            GitOp::Discard { tracked, untracked } => {
                format!("Discard {} file(s)", tracked.len() + untracked.len())
            }
            GitOp::Ignore { pattern, .. } => format!("Ignore {pattern}"),
            GitOp::Commit { amend: true, .. } => "Amend commit".into(),
            GitOp::Commit { .. } => "Commit".into(),
            GitOp::Checkout { target, .. } => format!("Checkout {target}"),
            GitOp::CheckoutRemote { local, .. } => format!("Checkout {local}"),
            GitOp::CheckoutDetached(r) => format!("Checkout {}", short(r)),
            GitOp::CreateBranch { name, .. } => format!("Create branch {name}"),
            GitOp::RenameBranch { old, new } => format!("Rename {old} -> {new}"),
            GitOp::DeleteBranch { name, .. } => format!("Delete branch {name}"),
            GitOp::DeleteRemoteBranch { remote, branch } => format!("Delete {remote}/{branch}"),
            GitOp::SetUpstream { branch, upstream } => format!("Track {upstream} from {branch}"),
            GitOp::Merge { rev, .. } => format!("Merge {}", short(rev)),
            GitOp::Rebase { onto } => format!("Rebase onto {}", short(onto)),
            GitOp::RebaseInteractive { base, .. } => format!("Interactive rebase onto {}", short(base)),
            GitOp::CherryPick(r) => format!("Cherry-pick {}", short(r)),
            GitOp::Revert(r) => format!("Revert {}", short(r)),
            GitOp::Reset { rev, mode } => format!("Reset {mode:?} to {}", short(rev)),
            GitOp::Sequencer { op, action } => format!("{action:?} {}", op.label().to_lowercase()),
            GitOp::ResolveSide { path, side } => format!("Accept {side:?} for {path}"),
            GitOp::ResolveWith { path, .. } | GitOp::MarkResolved(path) => format!("Resolve {path}"),
            GitOp::CreateTag { name, .. } => format!("Tag {name}"),
            GitOp::DeleteTag(n) => format!("Delete tag {n}"),
            GitOp::SetNote { rev, .. } => format!("Note on {}", short(rev)),
            GitOp::RemoveNote(r) => format!("Note removed from {}", short(r)),
            GitOp::StashPush { .. } => "Stash changes".into(),
            GitOp::StashApply { index, pop: true } => format!("Pop stash@{{{index}}}"),
            GitOp::StashApply { index, .. } => format!("Apply stash@{{{index}}}"),
            GitOp::StashDrop { index } => format!("Drop stash@{{{index}}}"),
            GitOp::Fetch { .. } => "Fetch".into(),
            GitOp::FetchAllBranches => "Fetch & update all branches".into(),
            GitOp::Pull(_) => "Pull".into(),
            GitOp::Push {
                force_with_lease: true,
                ..
            } => "Force push (with lease)".into(),
            GitOp::Push { .. } => "Push".into(),
            GitOp::RemoteAdd { name, .. } => format!("Add remote {name}"),
            GitOp::RemoteRename { old, new } => format!("Rename remote {old} -> {new}"),
            GitOp::RemoteRemove(n) => format!("Remove remote {n}"),
            GitOp::RemoteSetUrl { name, .. } => format!("Set URL of {name}"),
            GitOp::RemotePrune(n) => format!("Prune {n}"),
            GitOp::BisectStart { .. } => "Start bisect".into(),
            GitOp::BisectMark(m) => format!("Bisect {m:?}"),
            GitOp::BisectReset => "Reset bisect".into(),
            GitOp::WorktreeAdd { path, .. } => format!("Add worktree {}", path.display()),
            GitOp::WorktreeRemove { path, .. } => format!("Remove worktree {}", path.display()),
            GitOp::WorktreePrune => "Prune worktrees".into(),
            GitOp::SubmoduleUpdate { .. } => "Update submodules".into(),
            GitOp::SubmoduleSync => "Sync submodules".into(),
            GitOp::LfsLock(p) => format!("LFS lock {p}"),
            GitOp::LfsUnlock { path, force: true } => format!("LFS force unlock {path}"),
            GitOp::LfsUnlock { path, .. } => format!("LFS unlock {path}"),
            GitOp::LfsPull => "LFS pull".into(),
            GitOp::GcAuto => "git gc --auto".into(),
            GitOp::Maintenance => "git maintenance run".into(),
            GitOp::MaintenanceStart => "git maintenance start".into(),
            GitOp::MaintenanceStop => "git maintenance unregister".into(),
            GitOp::Prune => "git prune".into(),
            GitOp::Undo(_) => "Undo".into(),
        }
    }

    /// Network operations must never be retried silently and may need credentials.
    pub fn is_network(&self) -> bool {
        matches!(
            self,
            GitOp::Fetch { .. }
                | GitOp::FetchAllBranches
                | GitOp::Pull(_)
                | GitOp::Push { .. }
                | GitOp::DeleteRemoteBranch { .. }
                | GitOp::RemotePrune(_)
                | GitOp::SubmoduleUpdate { .. }
                | GitOp::LfsLock(_)
                | GitOp::LfsUnlock { .. }
                | GitOp::LfsPull
        )
    }

    /// Operations that require an explicit confirmation in the UI.
    pub fn is_destructive(&self) -> bool {
        matches!(
            self,
            GitOp::Discard { .. }
                | GitOp::DiscardLines { .. }
                | GitOp::Reset {
                    mode: ResetMode::Hard,
                    ..
                }
                | GitOp::DeleteBranch { .. }
                | GitOp::DeleteRemoteBranch { .. }
                | GitOp::StashDrop { .. }
                | GitOp::Push {
                    force_with_lease: true,
                    ..
                }
                | GitOp::WorktreeRemove { .. }
                | GitOp::RemoteRemove(_)
                | GitOp::Prune
                | GitOp::DeleteTag(_)
                | GitOp::LfsUnlock { force: true, .. }
        )
    }

    fn journal_kind(&self) -> Option<OpKind> {
        Some(match self {
            GitOp::Commit { amend: true, .. } => OpKind::Amend,
            GitOp::Commit { .. } => OpKind::Commit,
            GitOp::Reset { .. } => OpKind::Reset,
            GitOp::Checkout { .. } | GitOp::CheckoutRemote { .. } | GitOp::CheckoutDetached(_) => {
                OpKind::Checkout
            }
            GitOp::CreateBranch { .. } => OpKind::BranchCreate,
            GitOp::DeleteBranch { .. } => OpKind::BranchDelete,
            GitOp::RenameBranch { .. } => OpKind::BranchRename,
            GitOp::Discard { .. } | GitOp::DiscardLines { .. } => OpKind::Discard,
            GitOp::StashPush { .. } => OpKind::StashPush,
            GitOp::StashApply { pop: true, .. } => OpKind::StashPop,
            GitOp::StashDrop { .. } => OpKind::StashDrop,
            GitOp::Merge { .. } => OpKind::Merge,
            GitOp::Rebase { .. } | GitOp::RebaseInteractive { .. } => OpKind::Rebase,
            GitOp::CherryPick(_) => OpKind::CherryPick,
            GitOp::Revert(_) => OpKind::Revert,
            GitOp::Pull(_) => OpKind::Pull,
            GitOp::Push { .. } => OpKind::Push,
            GitOp::Fetch { .. } | GitOp::FetchAllBranches => OpKind::Fetch,
            GitOp::CreateTag { .. } | GitOp::DeleteTag(_) => OpKind::Tag,
            GitOp::Undo(_)
            | GitOp::Stage(_)
            | GitOp::StageAll
            | GitOp::Unstage(_)
            | GitOp::UnstageAll
            | GitOp::StageLines { .. } => {
                return None;
            }
            _ => OpKind::Other,
        })
    }
}

fn count(p: &[String]) -> String {
    if p.len() == 1 {
        p[0].clone()
    } else {
        format!("{} files", p.len())
    }
}

fn short(r: &str) -> &str {
    if (r.len() == 40 || r.len() == 64) && r.bytes().all(|b| b.is_ascii_hexdigit()) {
        &r[..7]
    } else {
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventional() {
        assert_eq!(lint_conventional("feat(ui): add graph"), None);
        assert_eq!(lint_conventional("fix!: breaking"), None);
        assert!(lint_conventional("added stuff").is_some());
        assert!(lint_conventional("feet: x").is_some());
        assert!(lint_conventional("feat(ui: x").is_some());
        let s = "á".repeat(20);
        let oid = format!("{}01234567", "0123456789abcdef".repeat(2));
        assert_eq!((s.len(), short(&s), short(&oid)), (40, s.as_str(), "0123456"));
    }

    #[test]
    fn warnings() {
        let d = git_core::diff::parse_diff(
            "diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1,3 @@\n+token = ghp_abcdefghijklmnopqrstuvwxyz0123\n+<<<<<<< HEAD\n+x\r\n",
        );
        let w = commit_warnings(&d, std::path::Path::new("/nonexistent"), 5);
        assert!(
            w.iter()
                .any(|x| matches!(x, CommitWarning::PossibleSecret(_, k) if k == "GitHub token"))
        );
        assert!(w.iter().any(|x| matches!(x, CommitWarning::ConflictMarkers(_))));
        assert!(w.iter().any(|x| matches!(x, CommitWarning::MixedLineEndings(_))));
        let clean = git_core::diff::parse_diff(
            "diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1 @@\n+AKIA is a word\n",
        );
        assert!(commit_warnings(&clean, std::path::Path::new("/x"), 5).is_empty());
    }

    #[test]
    fn destructive_flags() {
        assert!(
            GitOp::Reset {
                rev: "HEAD".into(),
                mode: ResetMode::Hard
            }
            .is_destructive()
        );
        assert!(
            !GitOp::Reset {
                rev: "HEAD".into(),
                mode: ResetMode::Soft
            }
            .is_destructive()
        );
        assert!(
            GitOp::Push {
                remote: None,
                branch: None,
                set_upstream: false,
                force_with_lease: true,
                tags: false
            }
            .is_destructive()
        );
        assert_eq!(
            interactive_command(&GitOp::Push {
                remote: Some("origin".into()),
                branch: Some("main".into()),
                set_upstream: true,
                force_with_lease: false,
                tags: false
            }),
            "git push --set-upstream origin main"
        );
    }

    #[test]
    fn preview_shows_the_real_command_or_none() {
        let reset = GitOp::Reset {
            rev: "v1.0.0".into(),
            mode: ResetMode::Hard,
        };
        assert_eq!(
            equivalent_command(&reset).as_deref(),
            Some("git reset --hard v1.0.0")
        );
        let merge = GitOp::Merge {
            rev: "feature/ui".into(),
            mode: MergeMode::NoFastForward,
        };
        assert_eq!(
            equivalent_command(&merge).as_deref(),
            Some("git merge --no-ff feature/ui")
        );
        assert_eq!(
            equivalent_command(&GitOp::CherryPick("abc123".into())).as_deref(),
            Some("git cherry-pick abc123")
        );
        assert_eq!(
            equivalent_command(&GitOp::Pull(PullStrategy::Rebase)).as_deref(),
            Some("git pull --rebase")
        );
        // No faithful one-liner: the preview hides the line instead of showing `git status`.
        assert_eq!(
            equivalent_command(&GitOp::MarkResolved("a".into())).as_deref(),
            Some("git add -- a")
        );
        assert_eq!(equivalent_command(&GitOp::Undo(1)), None);
    }

    #[test]
    fn shell_quote_keeps_hostile_names_literal() {
        assert_eq!(shell_quote("main"), "main");
        assert_eq!(shell_quote("feature/ui-2"), "feature/ui-2");
        // cmd.exe takes double quotes; POSIX shells take single quotes.
        let q = |s: &str| {
            if cfg!(windows) {
                format!("\"{s}\"")
            } else {
                format!("'{s}'")
            }
        };
        assert_eq!(shell_quote("-n"), q("-n"));
        assert_eq!(shell_quote(""), q(""));
        let cmd = interactive_command(&GitOp::DeleteRemoteBranch {
            remote: "origin".into(),
            branch: "x;rm${IFS}-rf~".into(),
        });
        assert!(cmd.ends_with(&q("x;rm${IFS}-rf~")), "{cmd}");
        #[cfg(unix)]
        for hostile in [
            "a'b",
            "$(touch pwned)",
            "x;echo hi",
            "` id `",
            "tab\there",
            "ñandú dir/it's",
        ] {
            let out = std::process::Command::new("sh")
                .args(["-c", &format!("printf %s {}", shell_quote(hostile))])
                .output()
                .unwrap();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                hostile,
                "round-trip of {hostile:?}"
            );
        }
    }
}
