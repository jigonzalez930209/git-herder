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
pub use proc_util::scrub_url_creds;
pub use read::RepoRead;
pub use refname::{validate_branch_name, validate_ref_name};
pub use repo::Repo;
pub use runner::{CommandKind, CommandObserver, CommandRecord, Git, GitCommand, GitOutput};

/// Resolves `rel` inside `root`, rejecting empty/absolute paths, `..`, NUL bytes,
/// and any symlink along the path (or at the target) so writes cannot escape `root`.
pub fn safe_repo_path(root: &std::path::Path, rel: &str) -> std::io::Result<std::path::PathBuf> {
    use std::io::{Error, ErrorKind};
    use std::path::{Component, Path};

    if rel.is_empty() || rel.contains('\0') {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid relative path"));
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(Error::new(ErrorKind::InvalidInput, "absolute path not allowed"));
    }
    let mut cur = root.to_path_buf();
    for comp in p.components() {
        match comp {
            Component::Normal(part) => {
                cur.push(part);
                match std::fs::symlink_metadata(&cur) {
                    Ok(m) if m.file_type().is_symlink() => {
                        return Err(Error::new(
                            ErrorKind::PermissionDenied,
                            "symlink traversal not allowed",
                        ));
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(e),
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::new(ErrorKind::InvalidInput, "path escapes repository"));
            }
        }
    }
    if cur == root {
        return Err(Error::new(ErrorKind::InvalidInput, "empty relative path"));
    }
    Ok(cur)
}
