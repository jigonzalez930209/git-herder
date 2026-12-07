//! Small helpers: short oids, blob-keeping trees and file modes.
use super::*;

pub(crate) fn short(oid: &str) -> &str {
    &oid[..oid.len().min(7)]
}

pub(crate) fn keep_blobs_tree(
    repo: &Repo,
    files: &[FileBackup],
    cancel: &CancelToken,
) -> Result<String, GitError> {
    let mut input = String::new();
    for (i, f) in files.iter().enumerate() {
        if let Some(b) = &f.blob {
            input.push_str(&format!("100644 blob {b}\tf{i}\n"));
        }
    }
    let tree = repo.mktree(input.into_bytes(), cancel)?;
    repo.commit_tree(&tree, "git-herder discard backup", cancel)
}

#[cfg(unix)]
pub(crate) fn is_executable(m: Option<std::fs::Metadata>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.is_some_and(|m| m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
pub(crate) fn is_executable(_: Option<std::fs::Metadata>) -> bool {
    false
}
#[cfg(unix)]
pub(crate) fn set_executable(p: &Path, exec: bool) {
    use std::os::unix::fs::PermissionsExt;
    if exec {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
    }
}
#[cfg(not(unix))]
pub(crate) fn set_executable(_: &Path, _: bool) {}
