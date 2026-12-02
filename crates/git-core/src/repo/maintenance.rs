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

/// A blob somewhere in the history, with one path it had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryBlob {
    pub path: String,
    pub size: u64,
    pub oid: String,
}

/// Biggest blobs of `git cat-file --batch-all-objects --batch-check` output, with the
/// path `git rev-list --objects --all` gives them.
pub fn largest_blobs(batch_check: &str, rev_list: &str, limit: usize) -> Vec<HistoryBlob> {
    let mut blobs: Vec<(u64, &str)> = batch_check
        .lines()
        .filter_map(|l| {
            let mut p = l.split_whitespace();
            let (kind, oid, size) = (p.next()?, p.next()?, p.next()?);
            (kind == "blob").then(|| Some((size.parse().ok()?, oid)))?
        })
        .collect();
    blobs.sort_by_key(|b| std::cmp::Reverse(b.0));
    blobs.truncate(limit);
    let paths: std::collections::HashMap<&str, &str> =
        rev_list.lines().filter_map(|l| l.split_once(' ')).collect();
    blobs
        .into_iter()
        .map(|(size, oid)| HistoryBlob {
            path: paths.get(oid).copied().unwrap_or("?").to_owned(),
            size,
            oid: oid.to_owned(),
        })
        .collect()
}

impl Repo {
    /// The `limit` biggest files ever committed (any branch, any time).
    pub fn largest_history_blobs(
        &self,
        limit: usize,
        cancel: &CancelToken,
    ) -> Result<Vec<HistoryBlob>, GitError> {
        let check = self.out(
            self.read()
                .args([
                    "cat-file",
                    "--batch-all-objects",
                    "--batch-check=%(objecttype) %(objectname) %(objectsize)",
                ])
                .timeout(Duration::from_secs(600)),
            cancel,
        )?;
        let objects = self.out(
            self.read()
                .args(["rev-list", "--objects", "--all"])
                .timeout(Duration::from_secs(600)),
            cancel,
        )?;
        Ok(largest_blobs(&check, &objects, limit))
    }

    /// Registers this repository for Git's scheduled background maintenance.
    pub fn maintenance_start(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(self.mutating().args(["maintenance", "start"]), cancel)
    }

    pub fn maintenance_stop(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(self.mutating().args(["maintenance", "unregister"]), cancel)
    }
}

#[cfg(test)]
mod large_tests {
    use super::*;

    #[test]
    fn largest_blobs_with_their_paths() {
        let check = "commit c1 200\nblob b1 10\nblob b2 5000\ntree t1 90\nblob b3 700\n";
        let objects = "c1\nb1 src/a.rs\nb2 assets/video.mp4\nb3 docs/big.pdf\nt1 src\n";
        let top = largest_blobs(check, objects, 2);
        assert_eq!(top.len(), 2);
        assert_eq!((top[0].path.as_str(), top[0].size), ("assets/video.mp4", 5000));
        assert_eq!(top[1].path, "docs/big.pdf");
    }
}
