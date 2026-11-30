//! `git-analytics`: heavy, cancellable analysis that always runs at `P3`.
//!
//! * [`disk::analyze_disk`] classifies **every byte** under the working tree into
//!   tracked / `.git` / ignored / temporary-and-untracked, using Git's own ignore rules
//!   (`ls-files --others --ignored --exclude-standard`, which honours nested
//!   `.gitignore`, `.git/info/exclude` and the global excludes file).
//! * [`activity::analyze_activity`] computes commit frequency, a weekday × hour heatmap,
//!   churn and `.mailmap`-normalized authors.
//! * [`health::analyze_health`] produces KPI cards and alerts.

pub mod activity;
pub mod disk;
pub mod health;

#[derive(Debug, thiserror::Error)]
pub enum AnalyticsError {
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Git(#[from] git_core::GitError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl AnalyticsError {
    fn from_git(e: git_core::GitError) -> Self {
        match e {
            git_core::GitError::Cancelled => Self::Cancelled,
            e => Self::Git(e),
        }
    }
}
