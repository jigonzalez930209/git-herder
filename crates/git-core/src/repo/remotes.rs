//! Tags, stashes and remotes (fetch, pull, push, clone).
use super::*;

impl Repo {
    // ----------------------------------------------------------------- tags & stashes

    pub fn create_tag(
        &self,
        name: &str,
        rev: &str,
        message: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        validate_revision(rev).map_err(inv)?;
        let c = match message {
            Some(m) => self
                .mutating()
                .args(["tag", "-a", name, rev, "-F", "-"])
                .stdin(m.as_bytes().to_vec()),
            None => self.mutating().args(["tag", name, rev]),
        };
        self.run(c, cancel).map(drop)
    }

    pub fn delete_tag(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["tag", "-d", name]), cancel)
            .map(drop)
    }

    pub fn stash_push(
        &self,
        message: Option<&str>,
        include_untracked: bool,
        paths: &[&str],
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        let mut c = self.mutating().args(["stash", "push", "--quiet"]);
        if include_untracked {
            c = c.arg("--include-untracked");
        }
        if let Some(m) = message {
            c = c.args(["-m", m]);
        }
        if !paths.is_empty() {
            c = c.paths(paths);
        }
        self.run(c, cancel).map(drop)
    }

    pub fn stash_apply(&self, index: usize, pop: bool, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(
            self.mutating().args([
                "stash",
                if pop { "pop" } else { "apply" },
                "--index",
                &format!("stash@{{{index}}}"),
            ]),
            cancel,
        )
    }

    pub fn stash_drop(&self, index: usize, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(
            self.mutating()
                .args(["stash", "drop", "--quiet", &format!("stash@{{{index}}}")]),
            cancel,
        )
        .map(drop)
    }

    /// Re-insert a stash commit (undo of drop).
    pub fn stash_store(&self, oid: &str, message: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(oid).map_err(inv)?;
        self.run(
            self.mutating().args(["stash", "store", "-m", message, oid]),
            cancel,
        )
        .map(drop)
    }

    pub fn format_patch(&self, oid: &str, cancel: &CancelToken) -> Result<String, GitError> {
        validate_revision(oid).map_err(inv)?;
        self.out(self.read().args(["format-patch", "-1", "--stdout", oid]), cancel)
    }

    // ----------------------------------------------------------------- remotes

    pub fn fetch(
        &self,
        remote: Option<&str>,
        prune: bool,
        cancel: &CancelToken,
    ) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["fetch", "--progress"]);
        if prune {
            c = c.arg("--prune");
        }
        match remote {
            Some(r) => {
                validate_ref_name(r).map_err(inv)?;
                c = c.arg(r);
            }
            None => c = c.arg("--all"),
        }
        self.run(c, cancel)
    }

    /// Fetch all remotes with `--prune` and fast-forward every local tracking branch.
    pub fn fetch_all_branches(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut out = self.fetch(None, true, cancel)?;
        let branches = self.branches(cancel)?;
        let linked: std::collections::HashSet<String> = self
            .worktrees(cancel)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|w| w.branch)
            .collect();
        let mut notes = Vec::new();
        for b in branches
            .iter()
            .filter(|b| !b.is_remote && !b.upstream_gone && b.behind > 0)
        {
            let Some(up) = b.upstream.as_deref() else {
                continue;
            };
            if b.ahead > 0 {
                notes.push(format!("skipped {} (diverged)", b.name));
                continue;
            }
            if b.is_head {
                if self.status(cancel)?.is_dirty() {
                    notes.push(format!("skipped {} (uncommitted changes)", b.name));
                } else {
                    match self.pull(PullStrategy::FastForwardOnly, cancel) {
                        Ok(_) => notes.push(format!("updated {} -> {up}", b.name)),
                        Err(e) => notes.push(format!("skipped {} ({e})", b.name)),
                    }
                }
                continue;
            }
            if linked.contains(&b.name) {
                notes.push(format!("skipped {} (checked out in another worktree)", b.name));
                continue;
            }
            validate_ref_name(&b.name).map_err(inv)?;
            validate_ref_name(up).map_err(inv)?;
            let local_ref = format!("refs/heads/{}", b.name);
            let remote_ref = format!("refs/remotes/{up}");
            if self
                .run(
                    self.read()
                        .args(["merge-base", "--is-ancestor", &local_ref, &remote_ref]),
                    cancel,
                )
                .is_ok()
            {
                self.run(
                    self.mutating().args(["update-ref", &local_ref, &remote_ref]),
                    cancel,
                )?;
                notes.push(format!("updated {} -> {up}", b.name));
            } else {
                notes.push(format!("skipped {} (not fast-forward)", b.name));
            }
        }
        if !notes.is_empty() {
            if !out.stdout.is_empty() && !out.stdout.ends_with(b"\n") {
                out.stdout.push(b'\n');
            }
            out.stdout.extend_from_slice(notes.join("\n").as_bytes());
        }
        Ok(out)
    }

    pub fn pull(&self, strategy: PullStrategy, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["pull", "--progress"]);
        c = match strategy {
            PullStrategy::Configured => c,
            PullStrategy::FastForwardOnly => c.arg("--ff-only"),
            PullStrategy::Merge => c.args(["--no-rebase", "--no-edit"]),
            PullStrategy::Rebase => c.arg("--rebase"),
        };
        self.run(c, cancel)
    }

    /// The remote a branch is pushed to when none is given, like `git push` chooses it.
    pub fn push_remote(&self, branch: &str, cancel: &CancelToken) -> Result<String, GitError> {
        for key in [
            format!("branch.{branch}.pushRemote"),
            "remote.pushDefault".into(),
            format!("branch.{branch}.remote"),
        ] {
            if let Some(r) = self.config_get(&key, cancel)?
                && !r.is_empty()
                && r != "."
            {
                return Ok(r);
            }
        }
        let remotes = self.remotes(cancel)?;
        remotes
            .iter()
            .find(|r| r.name == "origin")
            .or(match remotes.as_slice() {
                [only] => Some(only),
                _ => None,
            })
            .map(|r| r.name.clone())
            .ok_or_else(|| inv(format!("no remote to push {branch} to: add or choose one first")))
    }

    /// Push. Forcing always uses `--force-with-lease` (never bare `--force`).
    pub fn push(&self, opts: &PushOptions, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["push", "--progress"]);
        if opts.force_with_lease {
            match &opts.expected_remote_oid {
                Some(oid) => {
                    validate_revision(oid).map_err(inv)?;
                    c = c.arg(format!(
                        "--force-with-lease={}:{}",
                        opts.branch.as_deref().unwrap_or("HEAD"),
                        oid
                    ));
                }
                None => c = c.arg("--force-with-lease"),
            }
        }
        if opts.set_upstream {
            c = c.arg("--set-upstream");
        }
        if opts.tags {
            c = c.arg("--follow-tags");
        }
        if let Some(r) = &opts.remote {
            validate_ref_name(r).map_err(inv)?;
            c = c.arg(r);
            if let Some(b) = &opts.branch {
                validate_branch_name(b).map_err(inv)?;
                c = c.arg(b);
            }
        }
        self.run(c, cancel)
    }

    pub fn clone_repo(
        git: &Git,
        url: &str,
        dest: &Path,
        opts: &CloneOptions,
        cancel: &CancelToken,
    ) -> Result<Repo, GitError> {
        check_url(url)?;
        let parent = dest.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let mut c = GitCommand::network(parent).args(["clone", "--progress"]);
        if let Some(depth) = opts.depth {
            c = c.arg(format!("--depth={depth}"));
        }
        if opts.blobless {
            c = c.arg("--filter=blob:none");
        }
        if opts.recurse_submodules {
            c = c.arg("--recurse-submodules");
        }
        c.background = opts.background;
        // Git removes what it downloaded when it fails, not when it is stopped.
        let ours = std::fs::read_dir(dest).map_or(!dest.exists(), |mut d| d.next().is_none());
        if let Err(e) = git.run(&c.arg("--").arg(url).arg(dest), cancel) {
            if ours && cancel.is_cancelled() {
                // Windows lets go of a stopped process's files a moment later.
                for _ in 0..20 {
                    if std::fs::remove_dir_all(dest).is_ok() || !dest.exists() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
            return Err(e);
        }
        Ok(Repo::new(git.clone(), dest))
    }

    pub fn remote_add(&self, name: &str, url: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        check_url(url)?;
        self.run(self.mutating().args(["remote", "add", name, url]), cancel)
            .map(drop)
    }

    pub fn remote_rename(&self, old: &str, new: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(old).map_err(inv)?;
        validate_ref_name(new).map_err(inv)?;
        self.run(self.mutating().args(["remote", "rename", old, new]), cancel)
            .map(drop)
    }

    pub fn remote_remove(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["remote", "remove", name]), cancel)
            .map(drop)
    }

    pub fn remote_set_url(&self, name: &str, url: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        check_url(url)?;
        self.run(self.mutating().args(["remote", "set-url", name, url]), cancel)
            .map(drop)
    }

    pub fn remote_prune(&self, name: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.network().args(["remote", "prune", name]), cancel)
    }
}

/// A remote URL typed or pasted by the user: never an option, never a transport that
/// runs commands (`ext::`, `fd::`), even if the user's config enabled them.
pub fn check_url(url: &str) -> Result<(), GitError> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    if u.is_empty() || u.starts_with('-') || lower.starts_with("ext::") || lower.starts_with("fd::") {
        return Err(inv(format!("invalid url: {url}")));
    }
    Ok(())
}

#[cfg(test)]
mod url_tests {
    #[test]
    fn command_transports_and_options_are_refused() {
        for bad in [
            "",
            "  ",
            "--upload-pack=touch x",
            "ext::sh -c touch% x",
            "EXT::sh",
            "fd::3",
        ] {
            assert!(super::check_url(bad).is_err(), "{bad:?}");
        }
        for ok in [
            "https://github.com/a/b.git",
            "git@github.com:a/b.git",
            "/srv/repo.git",
            "file:///r",
        ] {
            assert!(super::check_url(ok).is_ok(), "{ok:?}");
        }
    }
}
