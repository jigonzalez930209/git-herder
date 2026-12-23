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
    let failed = |message: String, journal_id| OpOutcome {
        label: label.clone(),
        ok: false,
        message,
        kind: None,
        journal_id,
        interactive_command: None,
    };
    let resolved = match resolve_push(repo, op, cancel) {
        Ok(r) => r,
        Err(e) => return failed(e.to_string(), None),
    };
    let op = resolved.as_ref().unwrap_or(op);
    let kind = op.journal_kind();
    let refs = affected_refs(repo, op, cancel);
    let begun = kind.map(|k| journal.lock().begin(repo, k, label.clone(), &refs, cancel));
    let id = match begun {
        Some(Ok(id)) => Some(id),
        // Never destroy work that could not be saved first.
        Some(Err(e)) if op.is_destructive() && op.is_undoable() => {
            return failed(format!("safety backup failed, nothing was changed: {e}"), None);
        }
        _ => None,
    };
    let backup_fail = |e| failed(format!("safety backup failed, nothing was discarded: {e}"), id);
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

/// Makes the target of a push explicit. `git push` without a remote ignores the branch the
/// user chose and pushes the checked-out one, so a chosen branch always gets its remote.
/// The current branch keeps plain `git push` (its upstream may have another name).
pub(crate) fn resolve_push(repo: &Repo, op: &GitOp, c: &CancelToken) -> Result<Option<GitOp>, GitError> {
    let GitOp::Push {
        remote: None,
        branch: Some(b),
        set_upstream,
        force_with_lease,
        tags,
    } = op
    else {
        return Ok(None);
    };
    let plain = !*set_upstream && current_branch(repo, c).as_deref() == Some(b.as_str());
    let (remote, branch) = if plain {
        (None, None)
    } else {
        (Some(repo.push_remote(b, c)?), Some(b.clone()))
    };
    Ok(Some(GitOp::Push {
        remote,
        branch,
        set_upstream: *set_upstream,
        force_with_lease: *force_with_lease,
        tags: *tags,
    }))
}

/// What a push would send, for the secret scan: `(base, tip)`; `None` when there is nothing
/// to compare with. `upstream` is that of the checked-out branch.
pub(crate) fn push_range(
    repo: &Repo,
    op: &GitOp,
    upstream: Option<String>,
    c: &CancelToken,
) -> Option<(String, String)> {
    match op {
        GitOp::Push { branch: Some(b), .. } if current_branch(repo, c).as_ref() != Some(b) => {
            let base = repo.read_ref(&format!("{b}@{{upstream}}"), c).ok().flatten()?;
            let tip = repo.read_ref(&format!("refs/heads/{b}"), c).ok().flatten()?;
            Some((base, tip))
        }
        _ => upstream.map(|u| (u, "HEAD".to_owned())),
    }
}

fn current_branch(repo: &Repo, c: &CancelToken) -> Option<String> {
    let head = affected_refs(repo, &GitOp::StageAll, c);
    head.first()
        .and_then(|r| r.strip_prefix("refs/heads/"))
        .map(str::to_owned)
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
