//! Bisect, worktrees, submodules and maintenance.
use super::*;

impl Repo {
    // ----------------------------------------------------------------- bisect

    pub fn bisect_start(&self, bad: &str, good: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(bad).map_err(inv)?;
        validate_revision(good).map_err(inv)?;
        self.run(self.mutating().args(["bisect", "start", bad, good, "--"]), cancel)
    }

    pub fn bisect_mark(&self, mark: BisectMark, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let m = match mark {
            BisectMark::Good => "good",
            BisectMark::Bad => "bad",
            BisectMark::Skip => "skip",
        };
        self.run(self.mutating().args(["bisect", m]), cancel)
    }

    pub fn bisect_reset(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["bisect", "reset"]), cancel)
            .map(drop)
    }

    /// `refs/bisect/bad` and `refs/bisect/good-*` for highlighting.
    pub fn bisect_refs(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        self.list_refs("refs/bisect", cancel)
    }

    // ----------------------------------------------------------------- worktrees & submodules

    pub fn worktree_add(
        &self,
        path: &Path,
        branch: Option<&str>,
        new_branch: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        let mut c = self.mutating().args(["worktree", "add"]);
        if let Some(nb) = new_branch {
            validate_branch_name(nb).map_err(inv)?;
            c = c.args(["-b", nb]);
        }
        c = c.arg("--").arg(path);
        if let Some(b) = branch {
            validate_revision(b).map_err(inv)?;
            c = c.arg(b);
        }
        self.run(c, cancel).map(drop)
    }

    pub fn worktree_remove(&self, path: &Path, force: bool, cancel: &CancelToken) -> Result<(), GitError> {
        let mut c = self.mutating().args(["worktree", "remove"]);
        if force {
            c = c.arg("--force");
        }
        self.run(c.arg("--").arg(path), cancel).map(drop)
    }

    pub fn worktree_prune(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["worktree", "prune"]), cancel)
            .map(drop)
    }

    pub fn submodule_update(&self, init: bool, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["submodule", "update", "--recursive"]);
        if init {
            c = c.arg("--init");
        }
        self.run(c, cancel)
    }

    pub fn submodule_sync(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["submodule", "sync", "--recursive"]), cancel)
            .map(drop)
    }

    // ----------------------------------------------------------------- maintenance

    pub fn gc_auto(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(
            self.mutating()
                .args(["gc", "--auto", "--quiet"])
                .timeout(Duration::from_secs(3600)),
            cancel,
        )
    }

    pub fn maintenance_run(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(
            self.mutating()
                .args(["maintenance", "run"])
                .timeout(Duration::from_secs(3600)),
            cancel,
        )
    }

    pub fn prune_preview(&self, cancel: &CancelToken) -> Result<String, GitError> {
        self.out(self.read().args(["prune", "--dry-run", "--verbose"]), cancel)
    }

    pub fn prune(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["prune"]), cancel).map(drop)
    }

    /// `git clean -n` preview (never deletes).
    pub fn clean_preview(
        &self,
        include_ignored: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, GitError> {
        let mut c = self.read().args(["clean", "-n", "-d"]);
        if include_ignored {
            c = c.arg("-x");
        }
        Ok(self
            .out(c, cancel)?
            .lines()
            .filter_map(|l| l.strip_prefix("Would remove "))
            .map(str::to_owned)
            .collect())
    }

    pub fn fsck(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(
            self.read().args(["fsck", "--no-progress", "--no-dangling"]),
            cancel,
        )
    }

    pub fn count_objects(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.out(self.read().args(["count-objects", "-v"]), cancel)?;
        Ok(o.lines()
            .filter_map(|l| l.split_once(": "))
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect())
    }

    /// Repository-scoped config keys (local, worktree and their includes) that run
    /// programs: what an untrusted repository has neutralised ([`super::trust`]).
    pub fn risky_local_config(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.git.run_unchecked(
            &GitCommand::read(&self.root).args(["config", "--list", "--show-scope", "--includes", "-z"]),
            cancel,
        )?;
        let none = std::path::Path::new("");
        Ok(super::trust::parse_scoped_list(&o.stdout)
            .into_iter()
            .filter(|(scope, k, v)| {
                // Overridden for this one entry beyond the two always-on keys.
                super::trust::overrides_for(&[(scope.clone(), k.clone(), v.clone())], none).len() > 2
                    || (k.eq_ignore_ascii_case("core.hooksPath") || k.eq_ignore_ascii_case("core.fsmonitor"))
                        && (scope == "local" || scope == "worktree")
                        && v != "false"
            })
            .map(|(_, k, v)| (k.to_ascii_lowercase(), v))
            .collect())
    }
}
