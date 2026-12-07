//! File views (blame, history, conflict versions, rebase plan), reflog, tree browsing
//! and exporting a file as it was at a commit, on the scheduler.
use super::*;

/// Entries of the reflog shown in the Tools view.
pub const REFLOG_LIMIT: usize = 200;

impl Engine {
    pub fn load_blame(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Blame(id, file, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("blame:{id}")),
            format!("blame {file}"),
            move |c| Job::Blame(id, file.clone(), repo.blame(&file, Some("HEAD"), c).map_err(err)),
        );
    }

    pub fn load_history(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::History(id, file, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("history:{id}")),
            format!("history {file}"),
            move |c| Job::History(id, file.clone(), repo.file_history(&file, 500, c).map_err(err)),
        );
    }

    pub fn load_conflict(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Conflict(id, file, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P0,
            None,
            format!("conflict {file}"),
            move |c| Job::Conflict(id, file.clone(), repo.conflict_versions(&file, c).map_err(err)),
        );
    }

    pub fn load_rebase_plan(&self, id: ProjectId, path: &Path, base: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::RebasePlan(id, base, Err(e)));
        };
        self.submit(Some(id), Priority::P0, None, "rebase plan".into(), move |c| {
            Job::RebasePlan(id, base.clone(), repo.rebase_plan(&base, c).map_err(err))
        });
    }

    pub fn load_reflog(&self, id: ProjectId, path: &Path) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Reflog(id, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("reflog:{id}")),
            format!("reflog {}", short_name(path)),
            move |c| Job::Reflog(id, repo.head_reflog(REFLOG_LIMIT, c).map_err(err)),
        );
    }

    /// LFS files (always) and locks (needs the server; its error is kept, not fatal).
    pub fn load_lfs(&self, id: ProjectId, path: &Path) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P2,
            Some(format!("lfs:{id}")),
            format!("lfs {}", short_name(path)),
            move |c| {
                let mut s = crate::state::LfsState::default();
                match repo.lfs_files(c) {
                    Ok(f) => s.files = f,
                    Err(e) => s.error = Some(err(e)),
                }
                if s.error.is_none() {
                    match repo.lfs_locks(c) {
                        Ok(l) => s.locks = l,
                        Err(e) => s.error = Some(err(e)),
                    }
                }
                Job::Lfs(id, Box::new(s))
            },
        );
    }

    pub fn load_range_diff(&self, id: ProjectId, path: &Path, ranges: Vec<String>) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::RangeDiff(id, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("range-diff:{id}")),
            format!("range-diff {}", short_name(path)),
            move |c| Job::RangeDiff(id, repo.range_diff(&ranges, c).map_err(err)),
        );
    }

    pub fn load_tree(&self, id: ProjectId, path: &Path, rev: String, dir: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Tree(id, rev, dir, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("tree:{id}")),
            format!("ls-tree {}", short_name(path)),
            move |c| {
                let r = repo.ls_tree(&rev, &dir, c).map_err(err);
                Job::Tree(id, rev, dir, r)
            },
        );
    }

    /// Writes `file` as it was at `rev` to `dest`; `open` then opens it.
    pub fn export_file(
        &self,
        id: ProjectId,
        path: &Path,
        rev: String,
        file: String,
        dest: PathBuf,
        open: bool,
    ) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Exported(Err(e), open));
        };
        self.submit(
            Some(id),
            Priority::P1,
            None,
            format!("show {}:{file}", &rev[..rev.len().min(7)]),
            move |c| {
                let r = repo.show_file(&rev, &file, c).map_err(err).and_then(|bytes| {
                    if let Some(dir) = dest.parent() {
                        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::PermissionsExt;
                            let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
                        }
                    }
                    std::fs::write(&dest, bytes).map_err(|e| e.to_string())?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o600));
                    }
                    Ok(dest)
                });
                Job::Exported(r, open)
            },
        );
    }
}
