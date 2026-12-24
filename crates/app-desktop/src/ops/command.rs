//! Operations as Git command lines: shown in previews and run in the console.
use super::*;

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
        GitOp::Rebase { onto } => format!("git rebase --autostash {}", q(onto)),
        GitOp::RebaseInteractive { base, .. } => format!("git rebase -i --autostash {}", q(base)),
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

/// The equivalent command a user can run in the integrated console.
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
