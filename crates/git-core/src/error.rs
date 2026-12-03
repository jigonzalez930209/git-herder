use std::time::Duration;

/// Why a Git command failed, derived from its exit code and stderr.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum FailureKind {
    /// The remote needs credentials, a passphrase or 2FA that a background task cannot supply.
    AuthRequired,
    /// `safe.directory` / dubious ownership protection.
    DubiousOwnership,
    /// Another process holds `index.lock` (or another `.lock`).
    IndexLocked,
    NotARepository,
    NonFastForward,
    /// `--force-with-lease` rejected because the remote moved.
    StaleLease,
    Conflict,
    HookFailed,
    NothingToCommit,
    LocalChangesWouldBeOverwritten,
    Other,
}

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("git executable not found")]
    NotFound,
    #[error("git {found} is too old; {required} or newer is required")]
    TooOld { found: String, required: String },
    #[error("failed to start git: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("git timed out after {0:?}")]
    Timeout(Duration),
    #[error("cancelled")]
    Cancelled,
    #[error("invalid argument: {0}")]
    InvalidArgument(String),
    #[error("git failed ({code}): {stderr}")]
    Failed {
        code: i32,
        stderr: String,
        kind: FailureKind,
    },
    #[error("unexpected git output: {0}")]
    Parse(String),
    /// Read-only mode (no system Git): this needs Git ([`crate::read`]).
    #[error("needs Git: {0}")]
    NeedsGit(String),
}

impl GitError {
    pub fn kind(&self) -> Option<FailureKind> {
        match self {
            GitError::Failed { kind, .. } => Some(*kind),
            _ => None,
        }
    }
}

/// Classify a failed command's stderr. Stable English messages are forced via `LC_ALL=C`.
pub fn classify_failure(stderr: &str) -> FailureKind {
    let s = stderr.to_ascii_lowercase();
    let any = |needles: &[&str]| needles.iter().any(|n| s.contains(n));
    if any(&["dubious ownership", "safe.directory"]) {
        FailureKind::DubiousOwnership
    } else if any(&["index.lock", ".lock': file exists", "unable to create '"]) && s.contains("lock") {
        FailureKind::IndexLocked
    } else if any(&[
        "terminal prompts disabled",
        "could not read username",
        "could not read password",
        "permission denied (publickey",
        "authentication failed",
        "host key verification failed",
        "enter passphrase",
        "batchmode",
        "invalid username or password",
    ]) {
        FailureKind::AuthRequired
    } else if s.contains("stale info") {
        FailureKind::StaleLease
    } else if any(&[
        "non-fast-forward",
        "fetch first",
        "[rejected]",
        "not possible to fast-forward",
    ]) {
        FailureKind::NonFastForward
    } else if any(&["not a git repository"]) {
        FailureKind::NotARepository
    } else if any(&["conflict", "unmerged files", "fix conflicts"]) {
        FailureKind::Conflict
    } else if any(&["hook", "pre-commit", "commit-msg"]) && any(&["failed", "declined", "exit"]) {
        FailureKind::HookFailed
    } else if any(&[
        "nothing to commit",
        "nothing added to commit",
        "no changes added to commit",
    ]) {
        FailureKind::NothingToCommit
    } else if any(&["would be overwritten"]) {
        FailureKind::LocalChangesWouldBeOverwritten
    } else {
        FailureKind::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_common_failures() {
        assert_eq!(
            classify_failure("fatal: detected dubious ownership in repository at '/x'"),
            FailureKind::DubiousOwnership
        );
        assert_eq!(
            classify_failure("fatal: Unable to create '/r/.git/index.lock': File exists."),
            FailureKind::IndexLocked
        );
        assert_eq!(
            classify_failure("fatal: could not read Username for 'https://x': terminal prompts disabled"),
            FailureKind::AuthRequired
        );
        assert_eq!(
            classify_failure("git@x: Permission denied (publickey)."),
            FailureKind::AuthRequired
        );
        assert_eq!(
            classify_failure(" ! [rejected]        main -> main (stale info)"),
            FailureKind::StaleLease
        );
        assert_eq!(
            classify_failure(" ! [rejected] main -> main (non-fast-forward)"),
            FailureKind::NonFastForward
        );
        assert_eq!(
            classify_failure("CONFLICT (content): Merge conflict in a"),
            FailureKind::Conflict
        );
        assert_eq!(classify_failure("weird"), FailureKind::Other);
    }
}
