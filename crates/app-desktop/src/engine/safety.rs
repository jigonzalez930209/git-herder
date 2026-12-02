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
                            if let Some(u) = &upstream {
                                files.extend(repo.diff_range(u, Some("HEAD"), c).map_err(err)?);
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
