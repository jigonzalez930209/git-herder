//! Branches, history rewriting (merge, rebase, cherry-pick, reset) and conflicts.
use super::*;

impl Repo {
    // ----------------------------------------------------------------- branches

    pub fn checkout(&self, target: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(target).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["switch", "--no-guess", "--quiet"])
                .arg(target),
            cancel,
        )
        .or_else(|_| {
            self.run(
                self.mutating()
                    .args(["checkout", "--quiet"])
                    .arg(target)
                    .arg("--"),
                cancel,
            )
        })
        .map(drop)
    }

    /// Check out a remote branch as a new tracking local branch.
    pub fn checkout_tracking(
        &self,
        remote_branch: &str,
        local: &str,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        validate_branch_name(local).map_err(inv)?;
        validate_revision(remote_branch).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["switch", "--quiet", "--track", "-c", local, remote_branch]),
            cancel,
        )
        .map(drop)
    }

    pub fn checkout_detached(&self, rev: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        self.run(
            self.mutating().args(["switch", "--quiet", "--detach", rev]),
            cancel,
        )
        .map(drop)
    }

    pub fn create_branch(
        &self,
        name: &str,
        start: Option<&str>,
        checkout: bool,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        validate_branch_name(name).map_err(inv)?;
        let mut c = if checkout {
            self.mutating().args(["switch", "--quiet", "-c", name])
        } else {
            self.mutating().args(["branch", name])
        };
        if let Some(s) = start {
            validate_revision(s).map_err(inv)?;
            c = c.arg(s);
        }
        self.run(c, cancel).map(drop)
    }

    pub fn rename_branch(&self, old: &str, new: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(old).map_err(inv)?;
        validate_branch_name(new).map_err(inv)?;
        self.run(self.mutating().args(["branch", "-m", old, new]), cancel)
            .map(drop)
    }

    pub fn delete_branch(&self, name: &str, force: bool, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(name).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["branch", if force { "-D" } else { "-d" }, name]),
            cancel,
        )
        .map(drop)
    }

    pub fn delete_remote_branch(
        &self,
        remote: &str,
        branch: &str,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        validate_ref_name(remote).map_err(inv)?;
        validate_branch_name(branch).map_err(inv)?;
        self.run(self.network().args(["push", remote, "--delete", branch]), cancel)
            .map(drop)
    }

    pub fn set_upstream(&self, branch: &str, upstream: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(branch).map_err(inv)?;
        validate_revision(upstream).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["branch", &format!("--set-upstream-to={upstream}"), branch]),
            cancel,
        )
        .map(drop)
    }

    pub fn update_ref(&self, name: &str, oid: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        validate_revision(oid).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["update-ref", "-m", "git-herder", name, oid]),
            cancel,
        )
        .map(drop)
    }

    pub fn delete_ref(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["update-ref", "-d", name]), cancel)
            .map(drop)
    }

    pub fn reset_keep(&self, rev: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        self.run(self.mutating().args(["reset", "-q", "--keep", rev]), cancel)
            .map(drop)
    }

    pub fn stash_apply_ref(&self, ref_or_oid: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(ref_or_oid).map_err(inv)?;
        self.run(
            self.mutating()
                .args(["stash", "apply", "--index", "-q", ref_or_oid]),
            cancel,
        )
        .map(drop)
    }

    pub fn cat_file_blob(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<u8>, GitError> {
        validate_revision(oid).map_err(inv)?;
        Ok(self
            .run(self.read().args(["cat-file", "blob", oid]), cancel)?
            .stdout)
    }

    pub fn hash_object_write_no_filters(&self, path: &str, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self
            .out(
                self.mutating()
                    .args(["hash-object", "-w", "--no-filters"])
                    .paths([path]),
                cancel,
            )?
            .trim()
            .to_owned())
    }

    /// Blob ids of several files, as stored on disk, in one process (`write` also saves them).
    pub fn hash_files(
        &self,
        paths: &[&str],
        write: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, GitError> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        // `--stdin-paths` reads one path per line; quotes at the start would be unquoted.
        if paths.iter().any(|p| p.contains('\n') || p.starts_with('"')) {
            return paths
                .iter()
                .map(|p| self.hash_object_write_no_filters(p, cancel))
                .collect();
        }
        let mut c = self
            .mutating()
            .args(["hash-object", "--no-filters", "--stdin-paths"]);
        if write {
            c = c.arg("-w");
        }
        let out = self.out(c.stdin((paths.join("\n") + "\n").into_bytes()), cancel)?;
        let ids: Vec<String> = out.lines().map(str::to_owned).collect();
        if ids.len() != paths.len() {
            return Err(inv("git hash-object returned an unexpected number of ids".into()));
        }
        Ok(ids)
    }

    pub fn mktree(&self, input: Vec<u8>, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self
            .out(self.mutating().arg("mktree").stdin(input), cancel)?
            .trim()
            .to_owned())
    }

    /// The index as a tree object.
    pub fn write_tree(&self, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self
            .out(self.mutating().arg("write-tree"), cancel)?
            .trim()
            .to_owned())
    }

    /// Drop what is staged, keeping (or refusing to touch) edits that are not.
    pub fn reset_merge(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["reset", "-q", "--merge"]), cancel)
            .map(drop)
    }

    /// Back to "no commits yet" on the current branch; the files stay staged.
    pub fn unborn_head(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["update-ref", "-d", "HEAD"]), cancel)
            .map(drop)
    }

    pub fn commit_tree(&self, tree: &str, message: &str, cancel: &CancelToken) -> Result<String, GitError> {
        validate_revision(tree).map_err(inv)?;
        Ok(self
            .out(self.mutating().args(["commit-tree", tree, "-m", message]), cancel)?
            .trim()
            .to_owned())
    }

    pub fn list_refs(&self, prefix: &str, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.out(
            self.read()
                .args(["for-each-ref", "--format=%(refname)%1f%(objectname)", prefix]),
            cancel,
        )?;
        Ok(o.lines()
            .filter_map(|l| l.split_once('\x1f'))
            .map(|(a, b)| (a.to_owned(), b.to_owned()))
            .collect())
    }

    // ----------------------------------------------------------------- history rewriting

    pub fn merge(&self, rev: &str, mode: MergeMode, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(rev).map_err(inv)?;
        let flag = match mode {
            MergeMode::FastForwardOnly => "--ff-only",
            MergeMode::Default => "--no-edit",
            MergeMode::NoFastForward => "--no-ff",
            MergeMode::Squash => "--squash",
        };
        let mut c = self.mutating().args(["merge", flag]);
        if mode == MergeMode::NoFastForward {
            c = c.arg("--no-edit");
        }
        self.run(c.arg(rev), cancel)
    }

    pub fn rebase_onto(&self, upstream: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(upstream).map_err(inv)?;
        self.run(self.mutating().args(["rebase", "--autostash", upstream]), cancel)
    }

    /// Run `git rebase -i <base>` with a pre-computed todo list (no editor involved).
    pub fn rebase_interactive(
        &self,
        base: &str,
        todo: &[RebaseTodoItem],
        cancel: &CancelToken,
    ) -> Result<GitOutput, GitError> {
        validate_revision(base).map_err(inv)?;
        let mut text = String::new();
        // New messages live in the git dir: a rebase stopped by a conflict needs them later.
        let reword_dir = self.git_dir(cancel)?.join("git-herder-reword");
        for item in todo {
            validate_revision(&item.oid).map_err(inv)?;
            if item.action == RebaseAction::Reword
                && let Some(m) = &item.message
            {
                if m.trim().is_empty() {
                    return Err(inv(format!("the new message of {} is empty", item.summary)));
                }
                std::fs::create_dir_all(&reword_dir)?;
                std::fs::write(reword_dir.join(&item.oid), m)?;
                text.push_str(&format!(
                    "pick {0}\nexec git commit --amend -q --allow-empty --cleanup=whitespace \
                     -F \"$(git rev-parse --absolute-git-dir)/git-herder-reword/{0}\"\n",
                    item.oid
                ));
                continue;
            }
            text.push_str(&format!(
                "{} {} {}\n",
                item.action.keyword(),
                item.oid,
                item.summary.replace('\n', " ")
            ));
        }
        let tmp = tempfile::Builder::new().prefix("git-herder-todo-").tempdir()?;
        let todo_file = tmp.path().join("todo");
        std::fs::write(&todo_file, text)?;
        // GIT_SEQUENCE_EDITOR receives the todo path as argument: copy ours over it.
        // Pass the path through an env var so TMPDIR characters cannot break shell quoting.
        let todo_val = if cfg!(windows) {
            todo_file.display().to_string().replace('\\', "/")
        } else {
            todo_file.display().to_string()
        };
        let c = self
            .mutating()
            .args(["rebase", "-i", "--autostash", base])
            .env("GIT_HERDER_TODO", todo_val)
            .env("GIT_SEQUENCE_EDITOR", "cp -- \"$GIT_HERDER_TODO\"");
        self.run(c, cancel)
    }

    /// Commits from `base` (exclusive) to HEAD, oldest first, ready for an interactive rebase.
    pub fn rebase_plan(&self, base: &str, cancel: &CancelToken) -> Result<Vec<RebaseTodoItem>, GitError> {
        validate_revision(base).map_err(inv)?;
        let o = self.out(
            self.read()
                // Merges are left out, as `git rebase -i` does: they cannot be picked.
                .args(["log", "--reverse", "--topo-order", "--no-merges", "-z"])
                .args(["--format=%H%x1f%B", &format!("{base}..HEAD")]),
            cancel,
        )?;
        Ok(o.split('\0')
            .filter_map(|l| l.split_once('\x1f'))
            .map(|(oid, m)| RebaseTodoItem {
                action: RebaseAction::Pick,
                oid: oid.trim().into(),
                summary: m.lines().next().unwrap_or("").into(),
                message: Some(m.trim_end().into()),
            })
            .collect())
    }

    /// A merge needs to know which side is the main line: the branch it was merged into.
    pub fn mainline(&self, oid: &str, cancel: &CancelToken) -> Result<&'static [&'static str], GitError> {
        let o = self.out(
            self.read().args(["rev-list", "--parents", "-n1", oid, "--"]),
            cancel,
        )?;
        let merge = o.split_whitespace().count() > 2;
        Ok(if merge { &["-m", "1"] } else { &[] })
    }

    pub fn cherry_pick(&self, oid: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(oid).map_err(inv)?;
        let c = self
            .mutating()
            .arg("cherry-pick")
            .args(self.mainline(oid, cancel)?);
        self.run(c.arg(oid), cancel)
    }

    pub fn revert(&self, oid: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(oid).map_err(inv)?;
        let c = self
            .mutating()
            .args(["revert", "--no-edit"])
            .args(self.mainline(oid, cancel)?);
        self.run(c.arg(oid), cancel)
    }

    pub fn reset(&self, rev: &str, mode: ResetMode, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        let m = match mode {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        };
        self.run(self.mutating().args(["reset", "-q", m, rev, "--"]), cancel)
            .map(drop)
    }

    /// Continue / skip / abort the operation in progress.
    pub fn sequencer(
        &self,
        op: InProgressOp,
        action: SequencerAction,
        cancel: &CancelToken,
    ) -> Result<GitOutput, GitError> {
        let cmd = match op {
            InProgressOp::Merge => "merge",
            InProgressOp::Rebase | InProgressOp::RebaseInteractive => "rebase",
            InProgressOp::Am => "am",
            InProgressOp::CherryPick => "cherry-pick",
            InProgressOp::Revert => "revert",
            InProgressOp::Bisect => return Err(inv("use bisect_reset for bisect".into())),
        };
        let flag = match action {
            SequencerAction::Continue => "--continue",
            SequencerAction::Skip => "--skip",
            SequencerAction::Abort => "--abort",
        };
        if op == InProgressOp::Merge && action == SequencerAction::Skip {
            return Err(inv("a merge cannot be skipped".into()));
        }
        self.run(
            self.mutating().args([cmd, flag]).env("GIT_EDITOR", "true"),
            cancel,
        )
    }

    // ----------------------------------------------------------------- conflicts

    pub fn checkout_side(
        &self,
        path: &str,
        side: ConflictSide,
        cancel: &CancelToken,
    ) -> Result<(), GitError> {
        let flag = match side {
            ConflictSide::Ours => "--ours",
            ConflictSide::Theirs => "--theirs",
        };
        // A side that deleted the file has no version of it: taking it means deleting.
        let stage = match side {
            ConflictSide::Ours => "2",
            ConflictSide::Theirs => "3",
        };
        let stages = self.out(
            self.read().args(["ls-files", "--unmerged", "-z"]).paths([path]),
            cancel,
        )?;
        let has_side = stages
            .split('\0')
            .filter_map(|r| r.split_once('\t'))
            .any(|(meta, _)| meta.ends_with(stage));
        if !has_side && !stages.is_empty() {
            return self
                .run(self.mutating().args(["rm", "-f", "-q"]).paths([path]), cancel)
                .map(drop);
        }
        self.run(self.mutating().args(["checkout", flag]).paths([path]), cancel)?;
        self.mark_resolved(path, cancel)
    }

    pub fn mark_resolved(&self, path: &str, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().arg("add").paths([path]), cancel)
            .map(drop)
    }

    /// Base / ours / theirs blobs of a conflicted file (stages 1, 2, 3).
    pub fn conflict_versions(
        &self,
        path: &str,
        cancel: &CancelToken,
    ) -> Result<[Option<String>; 3], GitError> {
        let mut v: [Option<String>; 3] = [None, None, None];
        for (i, stage) in [1, 2, 3].into_iter().enumerate() {
            let o = self
                .git
                .run_unchecked(&self.read().args(["show", &format!(":{stage}:{path}")]), cancel)?;
            if o.code == 0 {
                v[i] = Some(o.stdout_str());
            }
        }
        Ok(v)
    }
}
