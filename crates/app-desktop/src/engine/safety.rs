//! Pre-flight secret scan of a commit (what it will contain) or a push (the commits it
//! sends), on the worker.
use super::*;
use crate::ops::secrets::{Finding, scan};

/// Untracked files scanned at most when committing everything.
const MAX_UNTRACKED: usize = 200;

impl Engine {
    pub fn preflight(&self, id: ProjectId, path: &Path, op: GitOp, upstream: Option<String>) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            None,
            format!("secret scan {}", short_name(path)),
            move |c| {
                let r: Result<Vec<Finding>, String> = (|| {
                    let mut files = Vec::new();
                    match &op {
                        GitOp::Commit { all, .. } => {
                            files.extend(repo.diff_staged(None, false, c).map_err(err)?);
                            if *all {
                                files.extend(repo.diff_worktree(None, false, c).map_err(err)?);
                                let st = repo.status(c).map_err(err)?;
                                for e in st.entries.iter().filter(|e| e.is_untracked()).take(MAX_UNTRACKED) {
                                    files.extend(repo.diff_untracked(&e.path, c).map_err(err)?);
                                }
                            }
                        }
                        GitOp::Push { .. } => {
                            if let Some((base, tip)) = crate::ops::push_range(&repo, &op, upstream, c) {
                                files.extend(repo.diff_range(&base, Some(&tip), c).map_err(err)?);
                            }
                        }
                        _ => {}
                    }
                    Ok(scan(&files))
                })();
                Job::Preflight(id, Box::new(op), r)
            },
        );
    }
}

/// The hooks of a repository: (folder, hooks, pre-commit framework configured).
pub type HooksInfo = (PathBuf, Vec<git_core::repo::Hook>, bool);

impl Engine {
    pub fn load_hooks(&self, id: ProjectId, path: &Path) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Hooks(id, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("hooks:{id}")),
            format!("hooks {}", short_name(path)),
            move |c| {
                let r = repo
                    .hooks(c)
                    .map(|(d, h)| (d, h, repo.uses_pre_commit()))
                    .map_err(err);
                Job::Hooks(id, r)
            },
        );
    }

    /// Enables / disables a hook (a rename), then reads the hooks again.
    pub fn toggle_hook(&self, id: ProjectId, path: &Path, hook: git_core::repo::Hook, enable: bool) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P1,
            None,
            format!("hook {}", hook.name),
            move |c| {
                let r = git_core::repo::set_hook_enabled(&hook, enable)
                    .map_err(|e| e.to_string())
                    .and_then(|_| repo.hooks(c).map_err(err))
                    .map(|(d, h)| (d, h, repo.uses_pre_commit()));
                Job::Hooks(id, r)
            },
        );
    }
}
