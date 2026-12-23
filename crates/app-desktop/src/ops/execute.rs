//! Maps each [`GitOp`] to the repository calls that perform it.
use super::*;

/// Text decoded from Git shows bytes that are not UTF-8 as U+FFFD: writing it back would
/// replace them for good.
fn require_text(s: &str) -> Result<(), GitError> {
    if s.contains('\u{FFFD}') {
        return Err(GitError::InvalidArgument(
            "this file is not UTF-8 text, so it cannot be changed line by line without damaging it: use the whole file"
                .into(),
        ));
    }
    Ok(())
}

fn partial_patch(
    file: &FileDiff,
    hunk: usize,
    lines: &BTreeSet<usize>,
    reverse: bool,
) -> Result<String, GitError> {
    let patch = build_partial_patch(file, hunk, lines, reverse)
        .ok_or_else(|| GitError::InvalidArgument("no changed lines selected".into()))?;
    require_text(&patch)?;
    Ok(patch)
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
        GitOp::Unstage(p) => {
            // Both halves of a rename, or the old name stays staged as deleted.
            let st = repo.status(c)?;
            let old = st
                .entries
                .iter()
                .filter(|e| e.is_staged() && p.contains(&e.path))
                .filter_map(|e| e.orig_path.as_deref().filter(|_| e.index == 'R'));
            let mut all = strs(p);
            all.extend(old);
            repo.unstage(&all, c).map(|_| String::new())?
        }
        GitOp::UnstageAll => repo.unstage_all(c).map(|_| String::new())?,
        GitOp::StageLines {
            file,
            hunk,
            lines,
            reverse,
        } => {
            let patch = partial_patch(file, *hunk, lines, *reverse)?;
            repo.apply_cached(&patch, *reverse, c)?;
            String::new()
        }
        GitOp::DiscardLines { file, hunk, lines } => {
            let patch = partial_patch(file, *hunk, lines, false)?;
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
                // `add -A` would mark conflicted files as resolved, markers included.
                let n = repo.status(c)?.conflicted();
                if n > 0 {
                    return Err(GitError::InvalidArgument(format!(
                        "{n} file(s) still in conflict: resolve them before committing"
                    )));
                }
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
            if !*auto_stash || !repo.status(c)?.is_dirty() {
                repo.checkout(target, c)?;
                return Ok(String::new());
            }
            // `stash push` may save nothing (changes inside a submodule): then the latest
            // stash is the user's own and must not be touched.
            let before = repo.read_ref("refs/stash", c)?;
            repo.stash_push(
                Some(&format!("git-herder: auto-stash before checkout {target}")),
                true,
                &[],
                c,
            )?;
            let stashed = repo.read_ref("refs/stash", c)? != before;
            if let Err(err) = repo.checkout(target, c) {
                if stashed {
                    let _ = repo.stash_apply(0, true, c);
                }
                return Err(err);
            }
            if !stashed {
                return Ok(String::new());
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
        }
        GitOp::CheckoutRemote { remote_branch, local } => {
            if repo.read_ref(&format!("refs/heads/{local}"), c)?.is_some() {
                repo.checkout(local, c)?;
                return Ok(format!("switched to your local branch {local}"));
            }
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
            require_text(content)?;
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
