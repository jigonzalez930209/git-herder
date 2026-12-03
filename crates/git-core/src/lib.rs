//! `git-core`: the Git layer of Git Herder.
//!
//! Every Git interaction goes through [`Git::run`], which never uses a shell, always
//! passes paths after `--`, disables interactive prompts for background work, enforces
//! per-command timeouts and supports cooperative cancellation. Machine-readable
//! formats (`--porcelain=v2 -z`, record separators) are parsed by the pure functions in
//! the parser modules so they can be fuzzed without a repository.

mod binary;
mod cancel;
mod error;
mod proc_util;
mod runner;

pub mod blame;
pub mod diff;
#[cfg(feature = "gix")]
pub mod gixr;
pub mod log;
pub mod model;
pub mod read;
pub mod refname;
pub mod repo;
pub mod status;
pub mod walk;
pub mod worktree;

pub use binary::{GitBinary, GitVersion, MIN_GIT_VERSION};
pub use cancel::CancelToken;
pub use error::{FailureKind, GitError, classify_failure};
pub use model::*;
pub use read::RepoRead;
pub use refname::{validate_branch_name, validate_ref_name};
pub use repo::Repo;
pub use runner::{CommandKind, CommandObserver, CommandRecord, Git, GitCommand, GitOutput};
