//! Refs, working-tree changes (stage, discard, ignore) and commits.
use super::*;

impl Repo {
    // ----------------------------------------------------------------- refs

    pub fn branches(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError> {
        let o = self.out(
            self.read()
                .args(["for-each-ref", BRANCH_FORMAT, "refs/heads", "refs/remotes"]),
            cancel,
        )?;
        Ok(parse_branches(&o))
    }

    pub fn tags(&self, cancel: &CancelToken) -> Result<Vec<Tag>, GitError> {
        Ok(parse_tags(&self.out(
            self.read().args(["for-each-ref", TAG_FORMAT, "refs/tags"]),
            cancel,
        )?))
    }

    pub fn stashes(&self, cancel: &CancelToken) -> Result<Vec<Stash>, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["stash", "list", STASH_FORMAT]), cancel)?;
        Ok(parse_stashes(&o.stdout_str()))
    }

    pub fn remotes(&self, cancel: &CancelToken) -> Result<Vec<Remote>, GitError> {
        Ok(parse_remotes(
            &self.out(self.read().args(["remote", "-v"]), cancel)?,
        ))
    }

    pub fn worktrees(&self, cancel: &CancelToken) -> Result<Vec<Worktree>, GitError> {
        let o = self.run(
            self.read().args(["worktree", "list", "--porcelain", "-z"]),
            cancel,
        )?;
        Ok(parse_worktrees(&o.stdout))
    }

    pub fn submodules(&self, cancel: &CancelToken) -> Result<Vec<Submodule>, GitError> {
        if !self.root.join(".gitmodules").exists() {
            return Ok(Vec::new());
        }
        Ok(parse_submodules(
            &self.out(self.read().args(["submodule", "status"]), cancel)?,
        ))
    }

    /// Local branches fully merged into `target`.
    pub fn merged_branches(&self, target: &str, cancel: &CancelToken) -> Result<Vec<String>, GitError> {
        validate_revision(target).map_err(inv)?;
        let o = self.out(
            self.read().args([
                "for-each-ref",
                "--format=%(refname:short)",
                "--merged",
                target,
                "refs/heads",
            ]),
            cancel,
        )?;
        Ok(o.lines().filter(|b| *b != target).map(str::to_owned).collect())
    }

    pub fn reflog(
        &self,
        refname: &str,
        limit: usize,
        cancel: &CancelToken,
    ) -> Result<Vec<(String, String)>, GitError> {
        let o = self.git.run_unchecked(
            &self.read().args([
                "reflog",
                "show",
                "--format=%H%x1f%gs",
                &format!("-n{limit}"),
                refname,
                "--",
            ]),
            cancel,
        )?;
        Ok(o.stdout_str()
            .lines()
            .filter_map(|l| l.split_once('\x1f'))
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect())
    }

    pub fn uses_lfs(&self) -> bool {
        std::fs::read_to_string(self.root.join(".gitattributes")).is_ok_and(|s| s.contains("filter=lfs"))
    }

    /// `git lfs ls-files` (pointer vs downloaded) when LFS is installed.
    pub fn lfs_files(&self, cancel: &CancelToken) -> Result<Vec<(String, bool)>, GitError> {
        let o = self.out(self.read().args(["lfs", "ls-files"]), cancel)?;
        // "<oid> * path" (downloaded) or "<oid> - path" (pointer only)
        Ok(o.lines()
            .filter_map(|l| {
                let mut p = l.splitn(3, ' ');
                let _oid = p.next()?;
                let mark = p.next()?;
                Some((p.next()?.to_owned(), mark == "*"))
            })
            .collect())
    }

    // ----------------------------------------------------------------- working tree

    pub fn stage(&self, paths: &[&str], cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["add", "-A"]).paths(paths), cancel)
            .map(drop)
    }

    pub fn stage_all(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["add", "-A"]), cancel).map(drop)
    }

    /// Rename (or move) a tracked file and stage it. Also records case-only renames
    /// (`Readme.md` → `README.md`), which `add -A` cannot on case-insensitive file systems
    /// (macOS, Windows), and works whether or not the file was already renamed on disk.
    pub fn rename_path(&self, from: &str, to: &str, cancel: &CancelToken) -> Result<(), GitError> {
        if from.trim().is_empty() || to.trim().is_empty() || from == to {
            return Err(inv("invalid rename".into()));
        }
        let case_only = from.eq_ignore_ascii_case(to);
        if case_only {
            // Make the name on disk exactly `to`: a two-step rename also works where the
            // file system ignores case.
            let target = self.root.join(to);
            if disk_name(&target).as_deref() != Some(file_name(to)) {
                let tmp = self.root.join(format!("{to}.git-herder-rename"));
                std::fs::rename(self.root.join(from), &tmp)?;
                std::fs::rename(&tmp, &target)?;
            }
        }
        if case_only || !self.root.join(from).exists() {
            // Already renamed on disk: replace the index entry.
            self.run(
                self.mutating().args(["rm", "--cached", "-q"]).paths([from]),
                cancel,
            )?;
            return self.stage(&[to], cancel);
        }
        self.run(self.mutating().args(["mv", "-f", "--"]).arg(from).arg(to), cancel)
            .map(drop)
    }

    pub fn unstage(&self, paths: &[&str], cancel: &CancelToken) -> Result<(), GitError> {
        if self.head_oid(cancel)?.is_none() {
            return self
                .run(
                    self.mutating().args(["rm", "--cached", "-r", "-q"]).paths(paths),
                    cancel,
                )
                .map(drop);
        }
        self.run(self.mutating().args(["restore", "--staged"]).paths(paths), cancel)
            .map(drop)
    }

    pub fn unstage_all(&self, cancel: &CancelToken) -> Result<(), GitError> {
        if self.head_oid(cancel)?.is_none() {
            return self
                .run(self.mutating().args(["rm", "--cached", "-r", "-q", "."]), cancel)
                .map(drop);
        }
        self.run(self.mutating().args(["reset", "-q"]), cancel).map(drop)
    }

    /// Apply a patch to the index (`reverse` to unstage).
    pub fn apply_cached(&self, patch: &str, reverse: bool, cancel: &CancelToken) -> Result<(), GitError> {
        let mut c = self
            .mutating()
            .args(["apply", "--cached", "--whitespace=nowarn", "--unidiff-zero"]);
        if reverse {
            c = c.arg("-R");
        }
        self.run(c.arg("-").stdin(patch.as_bytes().to_vec()), cancel)
            .map(drop)
    }

    /// Reverse-apply a patch to the working tree (discard hunk/lines).
    pub fn apply_worktree_reverse(&self, patch: &str, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(
            self.mutating()
                .args(["apply", "-R", "--whitespace=nowarn", "--unidiff-zero", "-"])
                .stdin(patch.as_bytes().to_vec()),
            cancel,
        )
        .map(drop)
    }

    /// Restore tracked paths from the index and delete untracked ones. Callers must
    /// create a safety snapshot first (see `git-ops-journal`).
    pub fn discard(
        &self,
        tracked: &[&str],
        untracked: &[&str],
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        if !tracked.is_empty() {
            self.run(
                self.mutating().args(["restore", "--worktree"]).paths(tracked),
                cancel,
            )?;
        }
        if !untracked.is_empty() {
            self.run(
                self.mutating().args(["clean", "-f", "-q"]).paths(untracked),
                cancel,
            )?;
        }
        Ok(())
    }

    /// Create a commit object for the current working tree state *without* touching
    /// the index, refs or files (`git stash create`). Returns `None` when clean.
    pub fn snapshot_worktree(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let create = || {
            self.mutating()
                .args(["stash", "create", "git-herder safety snapshot"])
        };
        let o = match self.out(create(), cancel) {
            Ok(o) => o,
            Err(e) => {
                // `stash create` refuses unmerged files: snapshot them as they are on disk,
                // through a throw-away copy of the index.
                let unmerged = self.out(self.read().args(["ls-files", "--unmerged"]), cancel)?;
                if unmerged.is_empty() {
                    return Err(e);
                }
                let dir = self.git_dir(cancel)?;
                let tmp = dir.join(format!("git-herder-snapshot-{}.index", std::process::id()));
                std::fs::copy(dir.join("index"), &tmp)?;
                let r = self
                    .run(
                        self.mutating().args(["add", "-u"]).env("GIT_INDEX_FILE", &tmp),
                        cancel,
                    )
                    .and_then(|_| self.out(create().env("GIT_INDEX_FILE", &tmp), cancel));
                let _ = std::fs::remove_file(&tmp);
                r?
            }
        };
        let oid = o.trim();
        Ok((!oid.is_empty()).then(|| oid.to_owned()))
    }

    pub fn add_to_ignore(
        &self,
        pattern: &str,
        local_exclude: bool,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        if pattern.contains('\n') {
            return Err(inv("pattern contains a newline".into()));
        }
        let file = if local_exclude {
            // Shared by every worktree: Git does not read `info/exclude` of a linked one.
            let p = self.common_dir(cancel)?.join("info").join("exclude");
            std::fs::create_dir_all(p.parent().expect("has parent"))?;
            p
        } else {
            self.root.join(".gitignore")
        };
        // Bytes, not text: the file may not be UTF-8, and its lines must survive. Any read
        // error other than "no file yet" stops here instead of overwriting it.
        let mut content = match std::fs::read(&file) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        if !content.is_empty() && !content.ends_with(b"\n") {
            content.push(b'\n');
        }
        content.extend_from_slice(pattern.as_bytes());
        content.push(b'\n');
        std::fs::write(file, content)?;
        Ok(())
    }

    // ----------------------------------------------------------------- commit

    pub fn commit(
        &self,
        message: &str,
        opts: &CommitOptions,
        cancel: &CancelToken,
    ) -> Result<GitOutput, GitError> {
        if message.trim().is_empty() && !opts.amend {
            return Err(inv("commit message is empty".into()));
        }
        let mut c = self.mutating().args(["commit", "--cleanup=whitespace"]);
        if opts.amend {
            c = c.arg("--amend");
        }
        if opts.allow_empty {
            c = c.arg("--allow-empty");
        }
        if opts.no_verify {
            c = c.arg("--no-verify");
        }
        if opts.signoff {
            c = c.arg("--signoff");
        }
        if message.trim().is_empty() {
            c = c.arg("--no-edit");
        } else {
            c = c.args(["-F", "-"]).stdin(message.as_bytes().to_vec());
        }
        // Hooks and signing can be slow (pinentry, pre-commit suites).
        self.run(c.timeout(Duration::from_secs(900)), cancel)
    }

    pub fn last_commit_message(&self, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self
            .out(self.read().args(["log", "-1", "--format=%B"]), cancel)?
            .trim_end()
            .to_owned())
    }

    pub fn commit_template(&self, cancel: &CancelToken) -> Option<String> {
        if self.untrusted.is_some() {
            return None;
        }
        let path = self.config_get("commit.template", cancel).ok()??;
        let path = if let Some(rest) = path.strip_prefix("~/") {
            dirs_home()?.join(rest)
        } else {
            self.root.join(path)
        };
        std::fs::read_to_string(path).ok()
    }
}

fn file_name(rel: &str) -> &str {
    rel.rsplit(['/', '\\']).next().unwrap_or(rel)
}

/// The exact spelling of `path`'s name as stored on disk (case preserved).
fn disk_name(path: &std::path::Path) -> Option<String> {
    let want = path.file_name()?.to_string_lossy().to_lowercase();
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.to_lowercase() == want)
}
