//! Running operations through the undo journal, interactive fallbacks and clone.
use super::*;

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
            Ok(msg) => OpOutcome {
                label,
                ok: true,
                message: msg,
                kind: None,
                journal_id: None,
                interactive_command: None,
            },
            Err(e) => OpOutcome {
                label,
                ok: false,
                message: e.to_string(),
                kind: None,
                journal_id: None,
                interactive_command: None,
            },
        };
    }
    let kind = op.journal_kind();
    let refs = affected_refs(repo, op, cancel);
    let id = kind.and_then(|k| journal.lock().begin(repo, k, label.clone(), &refs, cancel).ok());
    let backup_fail = |e| OpOutcome {
        label: label.clone(),
        ok: false,
        message: format!("safety backup failed, nothing was discarded: {e}"),
        kind: None,
        journal_id: id,
        interactive_command: None,
    };
    if let (Some(id), GitOp::Discard { tracked, untracked }) = (id, op) {
        let all: Vec<&str> = tracked.iter().chain(untracked).map(String::as_str).collect();
        if let Err(e) = journal.lock().backup_files(id, repo, &all, cancel) {
            return backup_fail(e);
        }
    }
    if let (Some(id), GitOp::DiscardLines { file, .. }) = (id, op)
        && let Err(e) = journal.lock().backup_files(id, repo, &[file.path()], cancel)
    {
        return backup_fail(e);
    }
    if let (Some(id), GitOp::Reset { mode, .. }) = (id, op) {
        journal.lock().record_reset_mode(id, *mode);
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
    OpOutcome {
        label,
        ok,
        message,
        kind: fkind,
        journal_id: id,
        interactive_command,
    }
}

pub(crate) fn affected_refs(repo: &Repo, op: &GitOp, cancel: &CancelToken) -> Vec<String> {
    let head = repo
        .git
        .run_unchecked(
            &git_core::GitCommand::read(&repo.root).args(["symbolic-ref", "-q", "HEAD"]),
            cancel,
        )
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

/// The Git command line equivalent to `op`, shown in the operation preview (learning
/// mode). `None` when the operation has no faithful one-line equivalent (line staging,
/// conflict resolution, interactive rebase plans, undo): showing a wrong command would
/// teach the wrong thing.
pub fn equivalent_command(op: &GitOp) -> Option<String> {
    let q = |s: &str| shell_quote(s);
    let words = |v: &[String]| v.iter().map(|p| q(p)).collect::<Vec<_>>().join(" ");
    Some(match op {
        GitOp::Stage(p) => format!("git add -- {}", words(p)),
        GitOp::StageAll => "git add -A".into(),
        GitOp::Rename { from, to } => format!("git mv -- {} {}", q(from), q(to)),
        GitOp::Unstage(p) => format!("git restore --staged -- {}", words(p)),
        GitOp::UnstageAll => "git reset".into(),
        GitOp::Commit {
            amend,
            signoff,
            no_verify,
            all,
            ..
        } => {
            let mut s = String::new();
            if *all {
                s.push_str("git add -A && ");
            }
            s.push_str("git commit");
            if *amend {
                s.push_str(" --amend");
            }
            if *signoff {
                s.push_str(" --signoff");
            }
            if *no_verify {
                s.push_str(" --no-verify");
            }
            s
        }
        GitOp::Checkout { target, .. } => format!("git switch {}", q(target)),
        GitOp::CheckoutRemote { remote_branch, local } => {
            format!("git switch -c {} --track {}", q(local), q(remote_branch))
        }
        GitOp::CheckoutDetached(r) => format!("git switch --detach {}", q(r)),
        GitOp::CreateBranch {
            name,
            start,
            checkout,
        } => {
            let mut s = if *checkout {
                format!("git switch -c {}", q(name))
            } else {
                format!("git branch {}", q(name))
            };
            if let Some(st) = start {
                s.push(' ');
                s.push_str(&q(st));
            }
            s
        }
        GitOp::RenameBranch { old, new } => format!("git branch -m {} {}", q(old), q(new)),
        GitOp::DeleteBranch { name, force } => {
            format!("git branch {} {}", if *force { "-D" } else { "-d" }, q(name))
        }
        GitOp::SetUpstream { branch, upstream } => {
            format!("git branch --set-upstream-to={} {}", q(upstream), q(branch))
        }
        GitOp::Merge { rev, mode } => format!(
            "git merge{} {}",
            match mode {
                MergeMode::FastForwardOnly => " --ff-only",
                MergeMode::Default => "",
                MergeMode::NoFastForward => " --no-ff",
                MergeMode::Squash => " --squash",
            },
            q(rev)
        ),
        GitOp::Rebase { onto } => format!("git rebase {}", q(onto)),
        GitOp::RebaseInteractive { base, .. } => format!("git rebase -i {}", q(base)),
        GitOp::CherryPick(r) => format!("git cherry-pick {}", q(r)),
        GitOp::Revert(r) => format!("git revert {}", q(r)),
        GitOp::Reset { rev, mode } => format!(
            "git reset --{} {}",
            match mode {
                ResetMode::Soft => "soft",
                ResetMode::Mixed => "mixed",
                ResetMode::Hard => "hard",
            },
            q(rev)
        ),
        GitOp::MarkResolved(p) => format!("git add -- {}", q(p)),
        GitOp::CreateTag { name, rev, message } => match message {
            Some(_) => format!("git tag -a {} {}", q(name), q(rev)),
            None => format!("git tag {} {}", q(name), q(rev)),
        },
        GitOp::DeleteTag(t) => format!("git tag -d {}", q(t)),
        GitOp::RemoveNote(r) => format!("git notes remove {}", q(r)),
        GitOp::StashPush {
            include_untracked, ..
        } => {
            format!("git stash push{}", if *include_untracked { " -u" } else { "" })
        }
        GitOp::StashApply { index, pop } => {
            format!(
                "git stash {} stash@{{{index}}}",
                if *pop { "pop" } else { "apply" }
            )
        }
        GitOp::StashDrop { index } => format!("git stash drop stash@{{{index}}}"),
        GitOp::RemoteAdd { name, url } => format!("git remote add {} {}", q(name), q(url)),
        GitOp::RemoteRename { old, new } => format!("git remote rename {} {}", q(old), q(new)),
        GitOp::RemoteRemove(n) => format!("git remote remove {}", q(n)),
        GitOp::RemoteSetUrl { name, url } => format!("git remote set-url {} {}", q(name), q(url)),
        GitOp::BisectStart { bad, good } => format!("git bisect start {} {}", q(bad), q(good)),
        GitOp::BisectReset => "git bisect reset".into(),
        GitOp::WorktreeRemove { path, force } => format!(
            "git worktree remove{} {}",
            if *force { " --force" } else { "" },
            q(&path.to_string_lossy())
        ),
        GitOp::WorktreePrune => "git worktree prune".into(),
        GitOp::SubmoduleSync => "git submodule sync --recursive".into(),
        GitOp::GcAuto => "git gc --auto".into(),
        GitOp::Maintenance => "git maintenance run".into(),
        GitOp::MaintenanceStart => "git maintenance start".into(),
        GitOp::MaintenanceStop => "git maintenance stop".into(),
        GitOp::Prune => "git prune".into(),
        GitOp::Fetch { .. }
        | GitOp::FetchAllBranches
        | GitOp::Pull(_)
        | GitOp::Push { .. }
        | GitOp::DeleteRemoteBranch { .. }
        | GitOp::SubmoduleUpdate { .. }
        | GitOp::RemotePrune(_)
        | GitOp::LfsLock(_)
        | GitOp::LfsUnlock { .. }
        | GitOp::LfsPull => interactive_command(op),
        _ => return None,
    })
}

/// The equivalent command a user can run in the integrated console.
/// Quote `s` as one shell word for commands typed into the integrated terminal.
/// Values come from repositories (ref, remote and path names), which may contain shell
/// metacharacters even when Git accepts them. Plain safe words are left unquoted.
pub fn shell_quote(s: &str) -> String {
    let clean = s.replace(['\r', '\n', '\0'], " ");
    let safe = !clean.is_empty()
        && clean.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '@' | ':' | '=' | '+' | '-' | ',')
        })
        && !clean.starts_with('-');
    if safe {
        return clean;
    }
    if cfg!(windows) {
        format!("\"{}\"", clean.replace('"', "\\\"").replace('%', "%%"))
    } else {
        format!("'{}'", clean.replace('\'', "'\\''"))
    }
}

pub fn interactive_command(op: &GitOp) -> String {
    match op {
        GitOp::Fetch { remote, prune } => {
            format!(
                "git fetch{}{}",
                if *prune { " --prune" } else { "" },
                remote
                    .as_ref()
                    .map_or(" --all".into(), |r| format!(" {}", shell_quote(r)))
            )
        }
        GitOp::FetchAllBranches => "git fetch --all --prune".into(),
        GitOp::Pull(s) => format!(
            "git pull{}",
            match s {
                PullStrategy::Configured => "",
                PullStrategy::FastForwardOnly => " --ff-only",
                PullStrategy::Merge => " --no-rebase",
                PullStrategy::Rebase => " --rebase",
            }
        ),
        GitOp::Push {
            remote,
            branch,
            set_upstream,
            force_with_lease,
            ..
        } => {
            let mut s = String::from("git push");
            if *force_with_lease {
                s.push_str(" --force-with-lease");
            }
            if *set_upstream {
                s.push_str(" --set-upstream");
            }
            if let Some(r) = remote {
                s.push(' ');
                s.push_str(&shell_quote(r));
            }
            if let Some(b) = branch {
                s.push(' ');
                s.push_str(&shell_quote(b));
            }
            s
        }
        GitOp::DeleteRemoteBranch { remote, branch } => {
            format!(
                "git push {} --delete {}",
                shell_quote(remote),
                shell_quote(branch)
            )
        }
        GitOp::SubmoduleUpdate { init } => format!(
            "git submodule update --recursive{}",
            if *init { " --init" } else { "" }
        ),
        GitOp::RemotePrune(r) => format!("git remote prune {}", shell_quote(r)),
        GitOp::LfsLock(p) => format!("git lfs lock -- {}", shell_quote(p)),
        GitOp::LfsUnlock { path, force } => format!(
            "git lfs unlock{} -- {}",
            if *force { " --force" } else { "" },
            shell_quote(path)
        ),
        GitOp::LfsPull => "git lfs pull".into(),
        _ => "git status".into(),
    }
}

pub(crate) fn execute(repo: &Repo, op: &GitOp, c: &CancelToken) -> Result<String, GitError> {
    fn strs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }
    let out = |o: git_core::GitOutput| -> String {
        let s = o.stdout_str();
        let msg = if s.trim().is_empty() {
            o.stderr.clone()
        } else {
            s.to_string()
        };
        msg.lines()
            .filter(|l| !l.trim().is_empty())
            .take(4)
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(match op {
        GitOp::Stage(p) => repo.stage(&strs(p), c).map(|_| String::new())?,
        GitOp::StageAll => repo.stage_all(c).map(|_| String::new())?,
        GitOp::Rename { from, to } => repo.rename_path(from, to, c).map(|_| String::new())?,
        GitOp::Unstage(p) => repo.unstage(&strs(p), c).map(|_| String::new())?,
        GitOp::UnstageAll => repo.unstage_all(c).map(|_| String::new())?,
        GitOp::StageLines {
            file,
            hunk,
            lines,
            reverse,
        } => {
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
        GitOp::Commit {
            message,
            amend,
            signoff,
            no_verify,
            all,
        } => {
            if *all {
                repo.stage_all(c)?;
            }
            let o = repo.commit(
                message,
                &CommitOptions {
                    amend: *amend,
                    allow_empty: false,
                    no_verify: *no_verify,
                    signoff: *signoff,
                },
                c,
            )?;
            out(o)
        }
        GitOp::Checkout { target, auto_stash } => {
            if *auto_stash && repo.status(c)?.is_dirty() {
                repo.stash_push(
                    Some(&format!("git-herder: auto-stash before checkout {target}")),
                    true,
                    &[],
                    c,
                )?;
                if let Err(err) = repo.checkout(target, c) {
                    let _ = repo.stash_apply(0, true, c);
                    return Err(err);
                }
                match repo.stash_apply(0, true, c) {
                    Ok(_) => "Switched; local changes re-applied".into(),
                    Err(e) => {
                        return Err(GitError::Failed {
                            code: 1,
                            kind: FailureKind::Conflict,
                            stderr: format!(
                                "switched, but re-applying the auto-stash conflicted (kept as stash@{{0}}): {e}"
                            ),
                        });
                    }
                }
            } else {
                if let Err(err) = repo.checkout(target, c) {
                    let _ = repo.stash_apply(0, true, c);
                    return Err(err);
                }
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
        GitOp::CreateBranch {
            name,
            start,
            checkout,
        } => {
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
        GitOp::DeleteRemoteBranch { remote, branch } => {
            repo.delete_remote_branch(remote, branch, c)?;
            String::new()
        }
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
            let dest = git_core::safe_repo_path(&repo.root, path)?;
            std::fs::write(dest, content)?;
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
        GitOp::SetNote { rev, text } => {
            repo.note_set(rev, text, c)?;
            String::new()
        }
        GitOp::RemoveNote(r) => {
            repo.note_remove(r, c)?;
            String::new()
        }
        GitOp::StashPush {
            message,
            include_untracked,
            paths,
        } => {
            repo.stash_push(message.as_deref(), *include_untracked, &strs(paths), c)?;
            String::new()
        }
        GitOp::StashApply { index, pop } => out(repo.stash_apply(*index, *pop, c)?),
        GitOp::StashDrop { index } => {
            repo.stash_drop(*index, c)?;
            "Dropped (undo available)".into()
        }
        GitOp::Fetch { remote, prune } => out(repo.fetch(remote.as_deref(), *prune, c)?),
        GitOp::FetchAllBranches => out(repo.fetch_all_branches(c)?),
        GitOp::Pull(s) => out(repo.pull(*s, c)?),
        GitOp::Push {
            remote,
            branch,
            set_upstream,
            force_with_lease,
            tags,
        } => {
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
        GitOp::WorktreeAdd {
            path,
            branch,
            new_branch,
        } => {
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
        GitOp::LfsLock(p) => out(repo.lfs_lock(p, c)?),
        GitOp::LfsUnlock { path, force } => out(repo.lfs_unlock(path, *force, c)?),
        GitOp::LfsPull => out(repo.lfs_pull(c)?),
        GitOp::GcAuto => out(repo.gc_auto(c)?),
        GitOp::Maintenance => out(repo.maintenance_run(c)?),
        GitOp::MaintenanceStart => out(repo.maintenance_start(c)?),
        GitOp::MaintenanceStop => out(repo.maintenance_stop(c)?),
        GitOp::Prune => {
            repo.prune(c)?;
            String::new()
        }
        GitOp::Undo(_) => unreachable!("handled in run_op"),
    })
}

/// Clone a repository (used by the clone dialog).
pub fn clone(
    git: &git_core::Git,
    url: &str,
    dest: &std::path::Path,
    depth: Option<u32>,
    blobless: bool,
    c: &CancelToken,
) -> Result<Repo, GitError> {
    let opts = CloneOptions {
        depth,
        blobless,
        recurse_submodules: true,
        background: true,
    };
    Repo::clone_repo(git, url, dest, &opts, c)
}
