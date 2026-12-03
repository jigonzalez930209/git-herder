//! Which reader answers the views' questions (design: `docs/design/gix-readonly.md`).
//!
//! With system Git the CLI stays the single source of truth. Without it (or with
//! `GIT_HERDER_READ_ONLY=1`) the built-in gix reader serves the reads it can reproduce
//! exactly; everything else answers [`GitError::NeedsGit`].
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use git_core::gixr::GixRepo;
use git_core::{GitError, RepoRead};
use parking_lot::Mutex;

use super::Engine;

/// Forces read-only mode on a machine that has Git (tests, trying it out).
pub const FORCE_ENV: &str = "GIT_HERDER_READ_ONLY";

pub fn forced() -> bool {
    std::env::var_os(FORCE_ENV).is_some_and(|v| v == "1")
}

/// Open gix repositories by root: each keeps caches (config, commit graph) worth
/// reusing between reads.
#[derive(Default)]
pub struct GixCache(Mutex<HashMap<PathBuf, Arc<GixRepo>>>);

impl GixCache {
    fn get(&self, path: &Path) -> Result<Arc<GixRepo>, GitError> {
        let mut map = self.0.lock();
        if let Some(r) = map.get(path) {
            return Ok(r.clone());
        }
        let r = Arc::new(GixRepo::open(path)?);
        map.insert(path.to_owned(), r.clone());
        Ok(r)
    }
}

impl Engine {
    /// Read-only mode: no system Git, reads come from the built-in reader.
    pub fn read_only(&self) -> bool {
        self.git.is_none()
    }

    /// The reader for a repository: the CLI when Git is available, gix otherwise.
    pub fn reader(&self, path: &Path) -> Option<Arc<dyn RepoRead>> {
        if let Some(repo) = self.repo(path) {
            return Some(Arc::new(repo));
        }
        match self.gix.get(path) {
            Ok(r) => Some(r),
            Err(e) => {
                tracing::warn!("read-only reader for {}: {e}", path.display());
                None
            }
        }
    }
}

impl Engine {
    /// Branches, tags, stashes and remotes from the built-in reader; what needs Git
    /// (worktrees, submodules, signing, …) stays empty.
    pub(super) fn refresh_info_read_only(
        &self,
        id: repo_store::ProjectId,
        path: &Path,
        prio: git_scheduler::Priority,
    ) {
        let Some(repo) = self.reader(path) else { return };
        let lfs =
            std::fs::read_to_string(path.join(".gitattributes")).is_ok_and(|s| s.contains("filter=lfs"));
        self.submit(
            Some(id),
            prio,
            Some(format!("info:{id}")),
            format!("refs {}", super::short_name(path)),
            move |c| {
                let r = (|| -> Result<super::RepoInfo, GitError> {
                    Ok(super::RepoInfo {
                        branches: repo.branches(c)?,
                        tags: repo.tags(c)?,
                        stashes: repo.stashes(c)?,
                        remotes: repo.remotes(c)?,
                        lfs,
                        ..Default::default()
                    })
                })();
                super::Job::Info(id, r.map(Box::new).map_err(super::err))
            },
        );
    }
}
