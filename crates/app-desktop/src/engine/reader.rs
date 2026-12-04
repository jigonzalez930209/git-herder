//! Which reader answers the views' questions (design: `docs/design/gix-readonly.md`).
//!
//! With system Git the CLI stays the single source of truth. Without it (or with
//! `GIT_HERDER_READ_ONLY=1`) the built-in gix reader serves the reads it can reproduce
//! exactly; everything else answers [`GitError::NeedsGit`].
use std::collections::{HashMap, HashSet};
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
pub struct GixCache(Mutex<GixSlots>);

#[derive(Default)]
struct GixSlots {
    open: HashMap<PathBuf, Arc<GixRepo>>,
    /// Repositories that failed to open and were already reported: the next refresh
    /// tries again but does not repeat the same error.
    failed: HashSet<(PathBuf, &'static str)>,
}

const MAX_OPEN: usize = 16;

impl GixCache {
    /// The open repository, or the error to report to view `view` (`None` when that
    /// view was already told).
    fn get(&self, path: &Path, view: &'static str) -> Result<Arc<GixRepo>, Option<GitError>> {
        let mut slots = self.0.lock();
        if let Some(r) = slots.open.get(path) {
            return Ok(r.clone());
        }
        match GixRepo::open(path) {
            Ok(r) => {
                let r = Arc::new(r);
                slots.failed.retain(|(p, _)| p != path);
                if slots.open.len() >= MAX_OPEN
                    && let Some(evict) = slots.open.keys().next().cloned()
                {
                    slots.open.remove(&evict);
                }
                slots.open.insert(path.to_owned(), r.clone());
                Ok(r)
            }
            Err(e) => Err(slots.failed.insert((path.to_owned(), view)).then_some(e)),
        }
    }

    fn forget(&self, path: &Path) {
        let mut slots = self.0.lock();
        slots.open.remove(path);
        slots.failed.retain(|(p, _)| p != path);
    }
}

impl Engine {
    /// A repository left the workspace: close what the built-in reader keeps open.
    pub fn forget_repo(&self, path: &Path) {
        self.gix.forget(path);
    }

    /// Read-only mode: no system Git, reads come from the built-in reader.
    pub fn read_only(&self) -> bool {
        self.git.is_none() && self.builtin_reader
    }

    /// The reader for a repository: the CLI when Git is available, gix otherwise.
    /// When the built-in reader cannot open the repository, `failed` tells view `view`
    /// why (once, until it opens).
    pub(super) fn reader(
        &self,
        id: repo_store::ProjectId,
        path: &Path,
        view: &'static str,
        failed: impl FnOnce(String) -> super::Job + Send + 'static,
    ) -> Option<Arc<dyn RepoRead>> {
        if let Some(repo) = self.repo(path) {
            return Some(Arc::new(repo));
        }
        if !self.builtin_reader {
            return None;
        }
        match self.gix.get(path, view) {
            Ok(r) => Some(r),
            Err(None) => None,
            Err(Some(e)) => {
                tracing::warn!("read-only reader for {}: {e}", path.display());
                let msg = super::err(e);
                self.submit(
                    Some(id),
                    git_scheduler::Priority::P0,
                    None,
                    "open".into(),
                    move |_| failed(msg),
                );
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
        let Some(repo) = self.reader(id, path, "info", move |e| super::Job::Info(id, Err(e))) else {
            return;
        };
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

impl Engine {
    /// Without Git, a view that needs it gets its answer at once — *Needs Git* — instead
    /// of waiting forever: the error is shown where the result would be.
    pub(super) fn needs_git(
        &self,
        id: repo_store::ProjectId,
        job: impl FnOnce(String) -> super::Job + Send + 'static,
    ) {
        let msg = crate::i18n::t("error.needs_git").to_owned();
        self.submit(
            Some(id),
            git_scheduler::Priority::P0,
            None,
            "needs git".into(),
            move |_| job(msg),
        );
    }
}
