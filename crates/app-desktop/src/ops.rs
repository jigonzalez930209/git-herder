//! Every user-triggered mutating Git action, executed through the journal so it can be
//! undone. This module has no UI dependency and is covered by integration tests.
use std::collections::BTreeSet;
use std::path::PathBuf;

use git_core::diff::{FileDiff, build_partial_patch};
use git_core::repo::{CloneOptions, CommitOptions, PushOptions, SequencerAction};
use git_core::{
    BisectMark, CancelToken, ConflictSide, FailureKind, GitError, InProgressOp, MergeMode, PullStrategy, RebaseTodoItem,
    Repo, ResetMode,
};
use git_ops_journal::{Journal, OpKind};
use parking_lot::Mutex;

/// A mutating action requested by the user.
#[derive(Clone, Debug)]
pub enum GitOp {
    Stage(Vec<String>),
    StageAll,
    Unstage(Vec<String>),
    UnstageAll,
    /// Stage (or unstage with `reverse`) selected lines of one hunk.
    StageLines { file: Box<FileDiff>, hunk: usize, lines: BTreeSet<usize>, reverse: bool },
    /// Discard selected lines of an unstaged hunk.
    DiscardLines { file: Box<FileDiff>, hunk: usize, lines: BTreeSet<usize> },
    Discard { tracked: Vec<String>, untracked: Vec<String> },
    Ignore { pattern: String, local: bool },
    Commit { message: String, amend: bool, signoff: bool, no_verify: bool },
    Checkout { target: String, auto_stash: bool },
    CheckoutRemote { remote_branch: String, local: String },
    CheckoutDetached(String),
    CreateBranch { name: String, start: Option<String>, checkout: bool },
    RenameBranch { old: String, new: String },
    DeleteBranch { name: String, force: bool },
    DeleteRemoteBranch { remote: String, branch: String },
    SetUpstream { branch: String, upstream: String },
    Merge { rev: String, mode: MergeMode },
    Rebase { onto: String },
    RebaseInteractive { base: String, todo: Vec<RebaseTodoItem> },
    CherryPick(String),
    Revert(String),
    Reset { rev: String, mode: ResetMode },
    Sequencer { op: InProgressOp, action: SequencerAction },
    ResolveSide { path: String, side: ConflictSide },
    ResolveWith { path: String, content: String },
    MarkResolved(String),
    CreateTag { name: String, rev: String, message: Option<String> },
    DeleteTag(String),
    StashPush { message: Option<String>, include_untracked: bool, paths: Vec<String> },
    StashApply { index: usize, pop: bool },
    StashDrop { index: usize },
    Fetch { remote: Option<String>, prune: bool },
    Pull(PullStrategy),
    Push { remote: Option<String>, branch: Option<String>, set_upstream: bool, force_with_lease: bool, tags: bool },
    RemoteAdd { name: String, url: String },
    RemoteRename { old: String, new: String },
    RemoteRemove(String),
    RemoteSetUrl { name: String, url: String },
    RemotePrune(String),
    BisectStart { bad: String, good: String },
    BisectMark(BisectMark),
    BisectReset,
    WorktreeAdd { path: PathBuf, branch: Option<String>, new_branch: Option<String> },
    WorktreeRemove { path: PathBuf, force: bool },
    WorktreePrune,
    SubmoduleUpdate { init: bool },
    SubmoduleSync,
    GcAuto,
    Maintenance,
    Prune,
    Undo(u64),
}

impl GitOp {
    /// Short label for the operations list and the scheduler monitor.
    pub fn label(&self) -> String {
        match self {
            GitOp::Stage(p) => format!("Stage {}", count(p)),
            GitOp::StageAll => "Stage all".into(),
            GitOp::Unstage(p) => format!("Unstage {}", count(p)),
            GitOp::UnstageAll => "Unstage all".into(),
            GitOp::StageLines { reverse, file, .. } => {
                format!("{} lines in {}", if *reverse { "Unstage" } else { "Stage" }, file.path())
            }
            GitOp::DiscardLines { file, .. } => format!("Discard lines in {}", file.path()),
            GitOp::Discard { tracked, untracked } => format!("Discard {} file(s)", tracked.len() + untracked.len()),
            GitOp::Ignore { pattern, .. } => format!("Ignore {pattern}"),
            GitOp::Commit { amend: true, .. } => "Amend commit".into(),
            GitOp::Commit { .. } => "Commit".into(),
            GitOp::Checkout { target, .. } => format!("Checkout {target}"),
            GitOp::CheckoutRemote { local, .. } => format!("Checkout {local}"),
            GitOp::CheckoutDetached(r) => format!("Checkout {}", short(r)),
            GitOp::CreateBranch { name, .. } => format!("Create branch {name}"),
            GitOp::RenameBranch { old, new } => format!("Rename {old} → {new}"),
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
            GitOp::StashPush { .. } => "Stash changes".into(),
            GitOp::StashApply { index, pop: true } => format!("Pop stash@{{{index}}}"),
            GitOp::StashApply { index, .. } => format!("Apply stash@{{{index}}}"),
            GitOp::StashDrop { index } => format!("Drop stash@{{{index}}}"),
            GitOp::Fetch { .. } => "Fetch".into(),
            GitOp::Pull(_) => "Pull".into(),
            GitOp::Push { force_with_lease: true, .. } => "Force push (with lease)".into(),
            GitOp::Push { .. } => "Push".into(),
            GitOp::RemoteAdd { name, .. } => format!("Add remote {name}"),
            GitOp::RemoteRename { old, new } => format!("Rename remote {old} → {new}"),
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
            GitOp::GcAuto => "git gc --auto".into(),
            GitOp::Maintenance => "git maintenance run".into(),
            GitOp::Prune => "git prune".into(),
            GitOp::Undo(_) => "Undo".into(),
        }
    }

    /// Network operations must never be retried silently and may need credentials.
    pub fn is_network(&self) -> bool {
        matches!(
            self,
            GitOp::Fetch { .. }
                | GitOp::Pull(_)
                | GitOp::Push { .. }
                | GitOp::DeleteRemoteBranch { .. }
                | GitOp::RemotePrune(_)
                | GitOp::SubmoduleUpdate { .. }
        )
    }

    /// Operations that require an explicit confirmation in the UI.
    pub fn is_destructive(&self) -> bool {
        matches!(
            self,
            GitOp::Discard { .. }
                | GitOp::DiscardLines { .. }
                | GitOp::Reset { mode: ResetMode::Hard, .. }
                | GitOp::DeleteBranch { .. }
                | GitOp::DeleteRemoteBranch { .. }
                | GitOp::StashDrop { .. }
                | GitOp::Push { force_with_lease: true, .. }
                | GitOp::WorktreeRemove { .. }
                | GitOp::RemoteRemove(_)
                | GitOp::Prune
                | GitOp::DeleteTag(_)
        )
    }

    fn journal_kind(&self) -> Option<OpKind> {
        Some(match self {
            GitOp::Commit { amend: true, .. } => OpKind::Amend,
            GitOp::Commit { .. } => OpKind::Commit,
            GitOp::Reset { .. } => OpKind::Reset,
            GitOp::Checkout { .. } | GitOp::CheckoutRemote { .. } | GitOp::CheckoutDetached(_) => OpKind::Checkout,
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
            GitOp::Fetch { .. } => OpKind::Fetch,
            GitOp::CreateTag { .. } | GitOp::DeleteTag(_) => OpKind::Tag,
            GitOp::Undo(_) | GitOp::Stage(_) | GitOp::StageAll | GitOp::Unstage(_) | GitOp::UnstageAll | GitOp::StageLines { .. } => {
                return None;
            }
            _ => OpKind::Other,
        })
    }
}

fn count(p: &[String]) -> String {
    if p.len() == 1 { p[0].clone() } else { format!("{} files", p.len()) }
}

fn short(r: &str) -> &str {
    if r.len() == 40 || r.len() == 64 { &r[..7] } else { r }
}

/// Outcome of an operation, shown in toasts and the operations log.
#[derive(Clone, Debug)]
pub struct OpOutcome {
    pub label: String,
    pub ok: bool,
    pub message: String,
    pub kind: Option<FailureKind>,
    pub journal_id: Option<u64>,
    /// Command line to run interactively when credentials are needed.
    pub interactive_command: Option<String>,
}

/// Run an operation (on a scheduler worker). Records it in the journal.
pub fn run_op(repo: &Repo, op: &GitOp, journal: &Mutex<Journal>, cancel: &CancelToken) -> OpOutcome {
    let label = op.label();
    if let GitOp::Undo(id) = op {
        let r = journal.lock().undo(*id, repo, cancel);
        return match r {
            Ok(msg) => OpOutcome { label, ok: true, message: msg, kind: None, journal_id: None, interactive_command: None },
            Err(e) => OpOutcome { label, ok: false, message: e.to_string(), kind: None, journal_id: None, interactive_command: None },
        };
    }
    let kind = op.journal_kind();
    let refs = affected_refs(repo, op, cancel);
    let id = kind.and_then(|k| journal.lock().begin(repo, k, label.clone(), &refs, cancel).ok());
    if let (Some(id), GitOp::Discard { tracked, untracked }) = (id, op) {
        let all: Vec<&str> = tracked.iter().chain(untracked).map(String::as_str).collect();
        if let Err(e) = journal.lock().backup_files(id, repo, &all, cancel) {
            return OpOutcome {
                label,
                ok: false,
                message: format!("safety backup failed, nothing was discarded: {e}"),
                kind: None,
                journal_id: Some(id),
                interactive_command: None,
            };
        }
    }
    if let (Some(id), GitOp::DiscardLines { file, .. }) = (id, op) {
        let _ = journal.lock().backup_files(id, repo, &[file.path()], cancel);
    }
    if let (Some(id), GitOp::StashDrop { index }) = (id, op)
        && let Ok(stashes) = repo.stashes(cancel)
        && let Some(s) = stashes.iter().find(|s| s.index == *index)
    {
        journal.lock().record_stash(id, s.oid.clone(), s.message.clone());
    }
    let result = execute(repo, op, cancel);
    let (ok, message, fkind) = match &result {
        Ok(m) => (true, m.clone(), None),
        Err(e) => (false, e.to_string(), e.kind()),
    };
    if let Some(id) = id {
        let _ = journal.lock().finish(id, repo, ok, Some(message.clone()), cancel);
    }
    let interactive_command = (fkind == Some(FailureKind::AuthRequired)).then(|| interactive_command(op));
    OpOutcome { label, ok, message, kind: fkind, journal_id: id, interactive_command }
}

fn affected_refs(repo: &Repo, op: &GitOp, cancel: &CancelToken) -> Vec<String> {
    let head = repo
        .git
        .run_unchecked(&git_core::GitCommand::read(&repo.root).args(["symbolic-ref", "-q", "HEAD"]), cancel)
        .ok()
        .filter(|o| o.code == 0)
        .map(|o| o.stdout_str().trim().to_owned());
    match op {
        GitOp::DeleteBranch { name, .. } => vec![format!("refs/heads/{name}")],
        GitOp::CreateBranch { name, .. } => vec![format!("refs/heads/{name}")],
        GitOp::RenameBranch { old, new } => vec![format!("refs/heads/{old}"), format!("refs/heads/{new}")],
        _ => head.into_iter().collect(),
    }
}

/// The equivalent command a user can run in the integrated console.
pub fn interactive_command(op: &GitOp) -> String {
    match op {
        GitOp::Fetch { remote, prune } => {
            format!("git fetch{}{}", if *prune { " --prune" } else { "" }, remote.as_ref().map_or(" --all".into(), |r| format!(" {r}")))
        }
        GitOp::Pull(s) => format!(
            "git pull{}",
            match s {
                PullStrategy::Configured => "",
                PullStrategy::FastForwardOnly => " --ff-only",
                PullStrategy::Merge => " --no-rebase",
                PullStrategy::Rebase => " --rebase",
            }
        ),
        GitOp::Push { remote, branch, set_upstream, force_with_lease, .. } => {
            let mut s = String::from("git push");
            if *force_with_lease {
                s.push_str(" --force-with-lease");
            }
            if *set_upstream {
                s.push_str(" --set-upstream");
            }
            if let Some(r) = remote {
                s.push(' ');
                s.push_str(r);
            }
            if let Some(b) = branch {
                s.push(' ');
                s.push_str(b);
            }
            s
        }
        GitOp::DeleteRemoteBranch { remote, branch } => format!("git push {remote} --delete {branch}"),
        GitOp::SubmoduleUpdate { init } => format!("git submodule update --recursive{}", if *init { " --init" } else { "" }),
        GitOp::RemotePrune(r) => format!("git remote prune {r}"),
        _ => "git status".into(),
    }
}

fn execute(repo: &Repo, op: &GitOp, c: &CancelToken) -> Result<String, GitError> {
    let strs = |v: &[String]| v.iter().map(String::as_str).collect::<Vec<_>>();
    let out = |o: git_core::GitOutput| {
        let s = o.stdout_str();
        let msg = if s.trim().is_empty() { o.stderr } else { s };
        msg.lines().filter(|l| !l.trim().is_empty()).take(4).collect::<Vec<_>>().join("\n")
    };
    Ok(match op {
        GitOp::Stage(p) => repo.stage(&strs(p), c).map(|_| String::new())?,
        GitOp::StageAll => repo.stage_all(c).map(|_| String::new())?,
        GitOp::Unstage(p) => repo.unstage(&strs(p), c).map(|_| String::new())?,
        GitOp::UnstageAll => repo.unstage_all(c).map(|_| String::new())?,
        GitOp::StageLines { file, hunk, lines, reverse } => {
            let patch = build_partial_patch(file, *hunk, lines, *reverse)
                .ok_or_else(|| GitError::InvalidArgument("no changed lines selected".into()))?;
            repo.apply_cached(&patch, *reverse, c)?;
            String::new()
        }
        GitOp::DiscardLines { file, hunk, lines } => {
            let patch = build_partial_patch(file, *hunk, lines, false)
                .ok_or_else(|| GitError::InvalidArgument("no changed lines selected".into()))?;
            repo.apply_worktree_reverse(&patch, c)?;
            String::new()
        }
        GitOp::Discard { tracked, untracked } => {
            repo.discard(&strs(tracked), &strs(untracked), c)?;
            "Discarded (undo available)".into()
        }
        GitOp::Ignore { pattern, local } => {
            repo.add_to_ignore(pattern, *local, c)?;
            String::new()
        }
        GitOp::Commit { message, amend, signoff, no_verify } => {
            let o = repo.commit(message, &CommitOptions { amend: *amend, allow_empty: false, no_verify: *no_verify, signoff: *signoff }, c)?;
            out(o)
        }
        GitOp::Checkout { target, auto_stash } => {
            if *auto_stash && repo.status(c)?.is_dirty() {
                repo.stash_push(Some(&format!("git-herder: auto-stash before checkout {target}")), true, &[], c)?;
                repo.checkout(target, c)?;
                match repo.stash_apply(0, true, c) {
                    Ok(_) => "Switched; local changes re-applied".into(),
                    Err(e) => return Err(GitError::Failed { code: 1, kind: FailureKind::Conflict, stderr: format!("switched, but re-applying the auto-stash conflicted (kept as stash@{{0}}): {e}") }),
                }
            } else {
                repo.checkout(target, c)?;
                String::new()
            }
        }
        GitOp::CheckoutRemote { remote_branch, local } => {
            repo.checkout_tracking(remote_branch, local, c)?;
            String::new()
        }
        GitOp::CheckoutDetached(r) => {
            repo.checkout_detached(r, c)?;
            String::new()
        }
        GitOp::CreateBranch { name, start, checkout } => {
            repo.create_branch(name, start.as_deref(), *checkout, c)?;
            String::new()
        }
        GitOp::RenameBranch { old, new } => {
            repo.rename_branch(old, new, c)?;
            String::new()
        }
        GitOp::DeleteBranch { name, force } => {
            repo.delete_branch(name, *force, c)?;
            "Deleted (undo available)".into()
        }
        GitOp::DeleteRemoteBranch { remote, branch } => out(repo.git.run(
            &git_core::GitCommand::network(&repo.root).args(["push", remote, "--delete", branch]),
            c,
        )?),
        GitOp::SetUpstream { branch, upstream } => {
            repo.set_upstream(branch, upstream, c)?;
            String::new()
        }
        GitOp::Merge { rev, mode } => out(repo.merge(rev, *mode, c)?),
        GitOp::Rebase { onto } => out(repo.rebase_onto(onto, c)?),
        GitOp::RebaseInteractive { base, todo } => out(repo.rebase_interactive(base, todo, c)?),
        GitOp::CherryPick(r) => out(repo.cherry_pick(r, c)?),
        GitOp::Revert(r) => out(repo.revert(r, c)?),
        GitOp::Reset { rev, mode } => {
            repo.reset(rev, *mode, c)?;
            "Reset (undo available)".into()
        }
        GitOp::Sequencer { op, action } => out(repo.sequencer(*op, *action, c)?),
        GitOp::ResolveSide { path, side } => {
            repo.checkout_side(path, *side, c)?;
            String::new()
        }
        GitOp::ResolveWith { path, content } => {
            std::fs::write(repo.root.join(path), content)?;
            repo.mark_resolved(path, c)?;
            String::new()
        }
        GitOp::MarkResolved(p) => {
            repo.mark_resolved(p, c)?;
            String::new()
        }
        GitOp::CreateTag { name, rev, message } => {
            repo.create_tag(name, rev, message.as_deref(), c)?;
            String::new()
        }
        GitOp::DeleteTag(n) => {
            repo.delete_tag(n, c)?;
            String::new()
        }
        GitOp::StashPush { message, include_untracked, paths } => {
            repo.stash_push(message.as_deref(), *include_untracked, &strs(paths), c)?;
            String::new()
        }
        GitOp::StashApply { index, pop } => out(repo.stash_apply(*index, *pop, c)?),
        GitOp::StashDrop { index } => {
            repo.stash_drop(*index, c)?;
            "Dropped (undo available)".into()
        }
        GitOp::Fetch { remote, prune } => out(repo.fetch(remote.as_deref(), *prune, c)?),
        GitOp::Pull(s) => out(repo.pull(*s, c)?),
        GitOp::Push { remote, branch, set_upstream, force_with_lease, tags } => {
            // Lease against the remote-tracking ref we last saw.
            let expected = if *force_with_lease {
                match (remote, branch) {
                    (Some(r), Some(b)) => repo.read_ref(&format!("refs/remotes/{r}/{b}"), c)?,
                    _ => None,
                }
            } else {
                None
            };
            out(repo.push(
                &PushOptions {
                    remote: remote.clone(),
                    branch: branch.clone(),
                    set_upstream: *set_upstream,
                    force_with_lease: *force_with_lease,
                    expected_remote_oid: expected,
                    tags: *tags,
                },
                c,
            )?)
        }
        GitOp::RemoteAdd { name, url } => {
            repo.remote_add(name, url, c)?;
            String::new()
        }
        GitOp::RemoteRename { old, new } => {
            repo.remote_rename(old, new, c)?;
            String::new()
        }
        GitOp::RemoteRemove(n) => {
            repo.remote_remove(n, c)?;
            String::new()
        }
        GitOp::RemoteSetUrl { name, url } => {
            repo.remote_set_url(name, url, c)?;
            String::new()
        }
        GitOp::RemotePrune(n) => out(repo.remote_prune(n, c)?),
        GitOp::BisectStart { bad, good } => out(repo.bisect_start(bad, good, c)?),
        GitOp::BisectMark(m) => {
            let o = repo.bisect_mark(*m, c)?;
            match git_core::repo::parse_bisect_result(&o.stdout_str()) {
                Some(oid) => format!("First bad commit: {}", short(&oid)),
                None => out(o),
            }
        }
        GitOp::BisectReset => {
            repo.bisect_reset(c)?;
            String::new()
        }
        GitOp::WorktreeAdd { path, branch, new_branch } => {
            repo.worktree_add(path, branch.as_deref(), new_branch.as_deref(), c)?;
            String::new()
        }
        GitOp::WorktreeRemove { path, force } => {
            repo.worktree_remove(path, *force, c)?;
            String::new()
        }
        GitOp::WorktreePrune => {
            repo.worktree_prune(c)?;
            String::new()
        }
        GitOp::SubmoduleUpdate { init } => out(repo.submodule_update(*init, c)?),
        GitOp::SubmoduleSync => {
            repo.submodule_sync(c)?;
            String::new()
        }
        GitOp::GcAuto => out(repo.gc_auto(c)?),
        GitOp::Maintenance => out(repo.maintenance_run(c)?),
        GitOp::Prune => {
            repo.prune(c)?;
            String::new()
        }
        GitOp::Undo(_) => unreachable!("handled in run_op"),
    })
}

/// Clone a repository (used by the clone dialog).
pub fn clone(git: &git_core::Git, url: &str, dest: &std::path::Path, depth: Option<u32>, blobless: bool, c: &CancelToken) -> Result<Repo, GitError> {
    Repo::clone_repo(git, url, dest, &CloneOptions { depth, blobless, recurse_submodules: true, background: true }, c)
}

/// Pre-commit warnings (never blocking).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommitWarning {
    LargeFile(String, u64),
    PossibleSecret(String, String),
    ConflictMarkers(String),
    MixedLineEndings(String),
}

impl CommitWarning {
    pub fn text(&self) -> String {
        match self {
            CommitWarning::LargeFile(p, s) => format!("{p} is large ({:.1} MB)", *s as f64 / 1_048_576.0),
            CommitWarning::PossibleSecret(p, k) => format!("{p} may contain a secret ({k})"),
            CommitWarning::ConflictMarkers(p) => format!("{p} contains conflict markers"),
            CommitWarning::MixedLineEndings(p) => format!("{p} mixes CRLF and LF line endings"),
        }
    }
}

const SECRET_PATTERNS: &[(&str, &str)] = &[
    ("-----BEGIN RSA PRIVATE KEY-----", "private key"),
    ("-----BEGIN OPENSSH PRIVATE KEY-----", "private key"),
    ("-----BEGIN PRIVATE KEY-----", "private key"),
    ("-----BEGIN EC PRIVATE KEY-----", "private key"),
    ("AKIA", "AWS access key id"),
    ("ghp_", "GitHub token"),
    ("github_pat_", "GitHub token"),
    ("glpat-", "GitLab token"),
    ("xoxb-", "Slack token"),
    ("sk_live_", "Stripe key"),
    ("AIza", "Google API key"),
];

/// Lightweight scan of staged additions.
pub fn commit_warnings(staged: &[FileDiff], root: &std::path::Path, large_mb: u64) -> Vec<CommitWarning> {
    let mut w = Vec::new();
    for f in staged {
        let path = f.path().to_owned();
        if let Ok(m) = std::fs::metadata(root.join(&path))
            && m.len() > large_mb * 1_048_576
        {
            w.push(CommitWarning::LargeFile(path.clone(), m.len()));
        }
        let added: Vec<&str> = f
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .filter(|l| l.kind == git_core::diff::LineKind::Added)
            .map(|l| l.content.as_str())
            .collect();
        if let Some((_, kind)) = SECRET_PATTERNS.iter().find(|(pat, _)| {
            added.iter().any(|l| match l.find(pat) {
                // Token prefixes must be followed by enough token characters.
                Some(i) if pat.len() < 10 => l[i + pat.len()..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').count() >= 16,
                Some(_) => true,
                None => false,
            })
        }) {
            w.push(CommitWarning::PossibleSecret(path.clone(), (*kind).to_owned()));
        }
        if added.iter().any(|l| l.starts_with("<<<<<<< ") || l.starts_with(">>>>>>> ") || *l == "=======") {
            w.push(CommitWarning::ConflictMarkers(path.clone()));
        }
        let crlf = added.iter().filter(|l| l.ends_with('\r')).count();
        if crlf > 0 && crlf < added.len() {
            w.push(CommitWarning::MixedLineEndings(path));
        }
    }
    w
}

/// Conventional Commits check of the first line; `None` when valid.
pub fn lint_conventional(subject: &str) -> Option<String> {
    const TYPES: &[&str] = &["feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert"];
    let Some((head, desc)) = subject.split_once(": ") else {
        return Some("expected `type(scope): description`".into());
    };
    let ty = head.trim_end_matches('!').split('(').next().unwrap_or("");
    if !TYPES.contains(&ty) {
        return Some(format!("unknown type `{ty}` (use one of {})", TYPES.join(", ")));
    }
    if head.contains('(') && !head.trim_end_matches('!').ends_with(')') {
        return Some("unclosed scope parenthesis".into());
    }
    if desc.trim().is_empty() {
        return Some("description is empty".into());
    }
    None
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
    }

    #[test]
    fn warnings() {
        let d = git_core::diff::parse_diff(
            "diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1,3 @@\n+token = ghp_abcdefghijklmnopqrstuvwxyz0123\n+<<<<<<< HEAD\n+x\r\n",
        );
        let w = commit_warnings(&d, std::path::Path::new("/nonexistent"), 5);
        assert!(w.iter().any(|x| matches!(x, CommitWarning::PossibleSecret(_, k) if k == "GitHub token")));
        assert!(w.iter().any(|x| matches!(x, CommitWarning::ConflictMarkers(_))));
        assert!(w.iter().any(|x| matches!(x, CommitWarning::MixedLineEndings(_))));
        let clean = git_core::diff::parse_diff("diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1 @@\n+AKIA is a word\n");
        assert!(commit_warnings(&clean, std::path::Path::new("/x"), 5).is_empty());
    }

    #[test]
    fn destructive_flags() {
        assert!(GitOp::Reset { rev: "HEAD".into(), mode: ResetMode::Hard }.is_destructive());
        assert!(!GitOp::Reset { rev: "HEAD".into(), mode: ResetMode::Soft }.is_destructive());
        assert!(GitOp::Push { remote: None, branch: None, set_upstream: false, force_with_lease: true, tags: false }.is_destructive());
        assert_eq!(
            interactive_command(&GitOp::Push { remote: Some("origin".into()), branch: Some("main".into()), set_upstream: true, force_with_lease: false, tags: false }),
            "git push --set-upstream origin main"
        );
    }
}
