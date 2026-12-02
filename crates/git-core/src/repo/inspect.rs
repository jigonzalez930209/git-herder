//! Read-only queries: discovery, status, history and diffs.
use super::*;

impl Repo {
    // ----------------------------------------------------------------- discovery

    /// Initialise a new repository (used by tests and "New repository").
    pub fn init(git: Git, path: &Path, cancel: &CancelToken) -> Result<Repo, GitError> {
        std::fs::create_dir_all(path)?;
        git.run(&GitCommand::mutating(path).args(["init", "-q"]), cancel)?;
        Ok(Repo::new(git, path))
    }

    /// Resolve the top-level of the repository containing `path`.
    pub fn discover(git: Git, path: &Path, cancel: &CancelToken) -> Result<Repo, GitError> {
        let out = git.run(
            &GitCommand::read(path).args(["rev-parse", "--show-toplevel"]),
            cancel,
        );
        match out {
            Ok(o) => Ok(Repo::new(git, o.stdout_str().trim())),
            Err(e) => {
                // A bare repository has no top level.
                let bare = git.run(
                    &GitCommand::read(path).args(["rev-parse", "--is-bare-repository"]),
                    cancel,
                );
                match bare {
                    Ok(o) if o.stdout_str().trim() == "true" => Ok(Repo::new(git, path)),
                    _ => Err(e),
                }
            }
        }
    }

    pub fn git_dir(&self, cancel: &CancelToken) -> Result<PathBuf, GitError> {
        Ok(PathBuf::from(
            self.out(self.read().args(["rev-parse", "--absolute-git-dir"]), cancel)?
                .trim(),
        ))
    }

    /// The directory shared by all worktrees (`--git-common-dir`).
    pub fn common_dir(&self, cancel: &CancelToken) -> Result<PathBuf, GitError> {
        let out = self.out(
            self.read()
                .args(["rev-parse", "--path-format=absolute", "--git-common-dir"]),
            cancel,
        )?;
        Ok(PathBuf::from(out.trim()))
    }

    pub fn is_shallow(&self, cancel: &CancelToken) -> Result<bool, GitError> {
        Ok(self
            .out(self.read().args(["rev-parse", "--is-shallow-repository"]), cancel)?
            .trim()
            == "true")
    }

    // ----------------------------------------------------------------- status

    pub fn status(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        let out = self.run(
            self.read().args([
                "status",
                "--porcelain=v2",
                "--branch",
                "--show-stash",
                "-z",
                "--untracked-files=all",
            ]),
            cancel,
        )?;
        let mut s = parse_porcelain_v2(&out.stdout).map_err(GitError::Parse)?;
        if let Ok(dir) = self.git_dir(cancel) {
            s.operation = detect_operation(&dir);
        }
        Ok(s)
    }

    pub fn head_oid(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["rev-parse", "--verify", "-q", "HEAD"]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn rev_parse(&self, rev: &str, cancel: &CancelToken) -> Result<String, GitError> {
        validate_revision(rev).map_err(inv)?;
        Ok(self
            .out(
                self.read()
                    .args(["rev-parse", "--verify", "-q"])
                    .arg(format!("{rev}^{{commit}}")),
                cancel,
            )?
            .trim()
            .to_owned())
    }

    /// Read a ref's target without peeling (`None` if missing).
    pub fn read_ref(&self, name: &str, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["rev-parse", "--verify", "-q", name]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn config_get(&self, key: &str, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["config", "--get", key]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn signing_info(&self, cancel: &CancelToken) -> Result<SigningInfo, GitError> {
        let enabled = self
            .config_get("commit.gpgsign", cancel)?
            .is_some_and(|v| v == "true");
        let format = self
            .config_get("gpg.format", cancel)?
            .unwrap_or_else(|| "openpgp".into());
        let key = self.config_get("user.signingkey", cancel)?;
        Ok(SigningInfo { enabled, format, key })
    }

    // ----------------------------------------------------------------- history

    pub fn log(&self, query: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        for r in &query.revisions {
            validate_revision(r).map_err(inv)?;
        }
        let mut q = query.clone();
        if q.collapse_merged && q.revisions.is_empty() && !q.current_branch_only {
            // HEAD plus every branch not merged into it; merged ones fold into their merge.
            let refs = if q.hide_remotes {
                "refs/heads"
            } else {
                "refs/heads refs/remotes"
            };
            let mut args = vec!["for-each-ref", "--no-merged=HEAD", "--format=%(refname)"];
            args.extend(refs.split(' '));
            let o = self.git.run_unchecked(&self.read().args(args), cancel)?;
            q.revisions = std::iter::once("HEAD".to_owned())
                .chain(
                    o.stdout_str()
                        .lines()
                        .map(str::trim)
                        .filter(|r| !r.is_empty() && !r.ends_with("/HEAD"))
                        .map(str::to_owned),
                )
                .collect();
            q.first_parent = true;
        }
        let o = self.git.run_unchecked(&self.read().args(q.args()), cancel)?;
        if o.code != 0 {
            // Empty repository: no commits is not an error.
            if o.stderr.contains("does not have any commits") || o.stderr.contains("bad default revision") {
                return Ok(Vec::new());
            }
            return Err(GitError::Failed {
                code: o.code,
                kind: crate::classify_failure(&o.stderr),
                stderr: o.stderr,
            });
        }
        parse_log(&o.stdout).map_err(GitError::Parse)
    }

    /// Full commit message, committer, signature status and parents.
    pub fn commit_details(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError> {
        validate_revision(oid).map_err(inv)?;
        let fmt = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%G?%x1f%GS%x1f%N%x1f%B";
        let o = self.out(
            self.read()
                .args(["-c", "log.showSignature=false", "show", "-s", fmt, oid]),
            cancel,
        )?;
        let f: Vec<&str> = o.splitn(12, '\x1f').collect();
        if f.len() != 12 {
            return Err(GitError::Parse(o));
        }
        let contains = self
            .out(
                self.read().args([
                    "for-each-ref",
                    "--format=%(refname:short)",
                    "--contains",
                    oid,
                    "refs/heads",
                    "refs/remotes",
                    "refs/tags",
                ]),
                cancel,
            )
            .unwrap_or_default();
        Ok(CommitDetails {
            oid: f[0].into(),
            parents: f[1].split_whitespace().map(str::to_owned).collect(),
            author_name: f[2].into(),
            author_email: f[3].into(),
            author_time: f[4].parse().unwrap_or(0),
            committer_name: f[5].into(),
            committer_email: f[6].into(),
            committer_time: f[7].parse().unwrap_or(0),
            signature: SignatureStatus::from_code(f[8]),
            signer: (!f[9].is_empty()).then(|| f[9].to_owned()),
            note: Some(f[10].trim_end().to_owned()).filter(|n| !n.is_empty()),
            message: f[11].trim_end().to_owned(),
            contained_in: contains.lines().map(str::to_owned).collect(),
        })
    }

    pub fn commit_count(&self, cancel: &CancelToken) -> Result<u64, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["rev-list", "--count", "--all"]), cancel)?;
        Ok(o.stdout_str().trim().parse().unwrap_or(0))
    }

    /// `git log --follow` for one file.
    pub fn file_history(
        &self,
        path: &str,
        limit: usize,
        cancel: &CancelToken,
    ) -> Result<Vec<Commit>, GitError> {
        let mut q = LogQuery::page(0, limit);
        q.current_branch_only = true;
        let mut args = q.args();
        args.pop();
        args.insert(3, "--follow".into());
        let o = self.run(self.read().args(args).paths([path]), cancel)?;
        parse_log(&o.stdout).map_err(GitError::Parse)
    }

    pub fn blame(
        &self,
        path: &str,
        rev: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<Vec<BlameLine>, GitError> {
        let mut c = self.read().args(["blame", "--porcelain"]);
        if let Some(r) = rev {
            validate_revision(r).map_err(inv)?;
            c = c.arg(r);
        }
        Ok(parse_blame_porcelain(&self.out(c.paths([path]), cancel)?))
    }

    // ----------------------------------------------------------------- diffs

    pub(crate) fn diff_base(&self) -> GitCommand {
        self.read()
            .args(["diff", "--no-color", "--no-ext-diff", "--find-renames", "--patch"])
    }

    /// Unstaged changes (working tree vs index).
    pub fn diff_worktree(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        let mut c = self.diff_base();
        if ignore_ws {
            c = c.arg("-w");
        }
        let c = match path {
            Some(p) => c.paths([p]),
            None => c,
        };
        Ok(parse_diff(&self.out(c, cancel)?))
    }

    /// Staged changes (index vs HEAD).
    pub fn diff_staged(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        let mut c = self.diff_base().arg("--cached");
        if ignore_ws {
            c = c.arg("-w");
        }
        let c = match path {
            Some(p) => c.paths([p]),
            None => c,
        };
        Ok(parse_diff(&self.out(c, cancel)?))
    }

    /// Diff of an untracked file against /dev/null.
    pub fn diff_untracked(&self, path: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let o = self.git.run_unchecked(
            &self.read().args([
                "diff",
                "--no-color",
                "--no-ext-diff",
                "--no-index",
                "--",
                null,
                path,
            ]),
            cancel,
        )?;
        Ok(parse_diff(&o.stdout_str()))
    }

    /// Changes introduced by a commit (against its first parent).
    pub fn diff_commit(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        validate_revision(oid).map_err(inv)?;
        let o = self.out(
            self.read().args([
                "-c",
                "log.showSignature=false",
                "show",
                "--no-color",
                "--no-ext-diff",
                "--find-renames",
                "--format=",
                "--first-parent",
                "--patch",
                oid,
            ]),
            cancel,
        )?;
        Ok(parse_diff(&o))
    }

    /// Compare two revisions, or a revision against the working tree (`b == None`).
    pub fn diff_range(
        &self,
        a: &str,
        b: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        validate_revision(a).map_err(inv)?;
        let mut c = self.diff_base().arg(a);
        if let Some(b) = b {
            validate_revision(b).map_err(inv)?;
            c = c.arg(b);
        }
        Ok(parse_diff(&self.out(c.arg("--"), cancel)?))
    }

    pub fn show_file(&self, rev: &str, path: &str, cancel: &CancelToken) -> Result<Vec<u8>, GitError> {
        validate_revision(rev).map_err(inv)?;
        Ok(self
            .run(self.read().args(["show", &format!("{rev}:{path}")]), cancel)?
            .stdout)
    }

    /// Contents of `path` as staged in the index (`git show :path`).
    pub fn show_index_file(&self, path: &str, cancel: &CancelToken) -> Result<Vec<u8>, GitError> {
        if path.is_empty() || path.starts_with('-') {
            return Err(inv(format!("invalid path: {path:?}")));
        }
        Ok(self
            .run(self.read().args(["show", &format!(":{path}")]), cancel)?
            .stdout)
    }
}
