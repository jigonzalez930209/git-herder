//! High-level, validated operations on one repository.
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::blame::{BlameLine, parse_blame_porcelain};
use crate::diff::{FileDiff, parse_diff};
use crate::log::{LogQuery, parse_log};
use crate::model::*;
use crate::refname::{validate_branch_name, validate_ref_name, validate_revision};
use crate::status::parse_porcelain_v2;
use crate::worktree::*;
use crate::{CancelToken, Git, GitCommand, GitError, GitOutput};

/// A repository handle: the Git runner plus the working-tree root.
#[derive(Clone, Debug)]
pub struct Repo {
    pub git: Git,
    pub root: PathBuf,
    /// When false, commands run interactively (prompts allowed) - used by "run in terminal".
    pub background: bool,
}

fn inv(e: String) -> GitError {
    GitError::InvalidArgument(e)
}

impl Repo {
    pub fn new(git: Git, root: impl Into<PathBuf>) -> Self {
        Self { git, root: root.into(), background: true }
    }

    fn read(&self) -> GitCommand {
        let mut c = GitCommand::read(&self.root);
        c.background = self.background;
        c
    }
    fn mutating(&self) -> GitCommand {
        let mut c = GitCommand::mutating(&self.root);
        c.background = self.background;
        c
    }
    fn network(&self) -> GitCommand {
        let mut c = GitCommand::network(&self.root);
        c.background = self.background;
        c
    }
    fn run(&self, cmd: GitCommand, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.git.run(&cmd, cancel)
    }
    fn out(&self, cmd: GitCommand, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self.run(cmd, cancel)?.stdout_str())
    }

    // ----------------------------------------------------------------- discovery

    /// Initialise a new repository (used by tests and "New repository").
    pub fn init(git: Git, path: &Path, cancel: &CancelToken) -> Result<Repo, GitError> {
        std::fs::create_dir_all(path)?;
        git.run(&GitCommand::mutating(path).args(["init", "-q"]), cancel)?;
        Ok(Repo::new(git, path))
    }

    /// Resolve the top-level of the repository containing `path`.
    pub fn discover(git: Git, path: &Path, cancel: &CancelToken) -> Result<Repo, GitError> {
        let out = git.run(&GitCommand::read(path).args(["rev-parse", "--show-toplevel"]), cancel);
        match out {
            Ok(o) => Ok(Repo::new(git, o.stdout_str().trim())),
            Err(e) => {
                // A bare repository has no top level.
                let bare = git.run(&GitCommand::read(path).args(["rev-parse", "--is-bare-repository"]), cancel);
                match bare {
                    Ok(o) if o.stdout_str().trim() == "true" => Ok(Repo::new(git, path)),
                    _ => Err(e),
                }
            }
        }
    }

    pub fn git_dir(&self, cancel: &CancelToken) -> Result<PathBuf, GitError> {
        Ok(PathBuf::from(self.out(self.read().args(["rev-parse", "--absolute-git-dir"]), cancel)?.trim()))
    }

    /// The directory shared by all worktrees (`--git-common-dir`).
    pub fn common_dir(&self, cancel: &CancelToken) -> Result<PathBuf, GitError> {
        let out = self.out(self.read().args(["rev-parse", "--path-format=absolute", "--git-common-dir"]), cancel)?;
        Ok(PathBuf::from(out.trim()))
    }

    pub fn is_shallow(&self, cancel: &CancelToken) -> Result<bool, GitError> {
        Ok(self.out(self.read().args(["rev-parse", "--is-shallow-repository"]), cancel)?.trim() == "true")
    }

    // ----------------------------------------------------------------- status

    pub fn status(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        let out = self.run(
            self.read().args(["status", "--porcelain=v2", "--branch", "--show-stash", "-z", "--untracked-files=all"]),
            cancel,
        )?;
        let mut s = parse_porcelain_v2(&out.stdout).map_err(GitError::Parse)?;
        if let Ok(dir) = self.git_dir(cancel) {
            s.operation = detect_operation(&dir);
        }
        Ok(s)
    }

    pub fn head_oid(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["rev-parse", "--verify", "-q", "HEAD"]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn rev_parse(&self, rev: &str, cancel: &CancelToken) -> Result<String, GitError> {
        validate_revision(rev).map_err(inv)?;
        Ok(self.out(self.read().args(["rev-parse", "--verify", "-q"]).arg(format!("{rev}^{{commit}}")), cancel)?.trim().to_owned())
    }

    /// Read a ref's target without peeling (`None` if missing).
    pub fn read_ref(&self, name: &str, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["rev-parse", "--verify", "-q", name]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn config_get(&self, key: &str, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["config", "--get", key]), cancel)?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    pub fn signing_info(&self, cancel: &CancelToken) -> Result<SigningInfo, GitError> {
        let enabled = self.config_get("commit.gpgsign", cancel)?.is_some_and(|v| v == "true");
        let format = self.config_get("gpg.format", cancel)?.unwrap_or_else(|| "openpgp".into());
        let key = self.config_get("user.signingkey", cancel)?;
        Ok(SigningInfo { enabled, format, key })
    }

    // ----------------------------------------------------------------- history

    pub fn log(&self, query: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        for r in &query.revisions {
            validate_revision(r).map_err(inv)?;
        }
        let o = self.git.run_unchecked(&self.read().args(query.args()), cancel)?;
        if o.code != 0 {
            // Empty repository: no commits is not an error.
            if o.stderr.contains("does not have any commits") || o.stderr.contains("bad default revision") {
                return Ok(Vec::new());
            }
            return Err(GitError::Failed { code: o.code, kind: crate::classify_failure(&o.stderr), stderr: o.stderr });
        }
        parse_log(&o.stdout).map_err(GitError::Parse)
    }

    /// Full commit message, committer, signature status and parents.
    pub fn commit_details(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError> {
        validate_revision(oid).map_err(inv)?;
        let fmt = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%G?%x1f%GS%x1f%B";
        let o = self.out(self.read().args(["-c", "log.showSignature=false", "show", "-s", fmt, oid]), cancel)?;
        let f: Vec<&str> = o.splitn(11, '\x1f').collect();
        if f.len() != 11 {
            return Err(GitError::Parse(o));
        }
        let contains = self
            .out(self.read().args(["for-each-ref", "--format=%(refname:short)", "--contains", oid, "refs/heads", "refs/remotes", "refs/tags"]), cancel)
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
            message: f[10].trim_end().to_owned(),
            contained_in: contains.lines().map(str::to_owned).collect(),
        })
    }

    pub fn commit_count(&self, cancel: &CancelToken) -> Result<u64, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["rev-list", "--count", "--all"]), cancel)?;
        Ok(o.stdout_str().trim().parse().unwrap_or(0))
    }

    /// `git log --follow` for one file.
    pub fn file_history(&self, path: &str, limit: usize, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        let mut q = LogQuery::page(0, limit);
        q.current_branch_only = true;
        let mut args = q.args();
        args.pop();
        args.insert(3, "--follow".into());
        let o = self.run(self.read().args(args).paths([path]), cancel)?;
        parse_log(&o.stdout).map_err(GitError::Parse)
    }

    pub fn blame(&self, path: &str, rev: Option<&str>, cancel: &CancelToken) -> Result<Vec<BlameLine>, GitError> {
        let mut c = self.read().args(["blame", "--porcelain"]);
        if let Some(r) = rev {
            validate_revision(r).map_err(inv)?;
            c = c.arg(r);
        }
        Ok(parse_blame_porcelain(&self.out(c.paths([path]), cancel)?))
    }

    // ----------------------------------------------------------------- diffs

    fn diff_base(&self) -> GitCommand {
        self.read().args(["diff", "--no-color", "--no-ext-diff", "--find-renames", "--patch"])
    }

    /// Unstaged changes (working tree vs index).
    pub fn diff_worktree(&self, path: Option<&str>, ignore_ws: bool, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        let mut c = self.diff_base();
        if ignore_ws {
            c = c.arg("-w");
        }
        let c = match path { Some(p) => c.paths([p]), None => c };
        Ok(parse_diff(&self.out(c, cancel)?))
    }

    /// Staged changes (index vs HEAD).
    pub fn diff_staged(&self, path: Option<&str>, ignore_ws: bool, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        let mut c = self.diff_base().arg("--cached");
        if ignore_ws {
            c = c.arg("-w");
        }
        let c = match path { Some(p) => c.paths([p]), None => c };
        Ok(parse_diff(&self.out(c, cancel)?))
    }

    /// Diff of an untracked file against /dev/null.
    pub fn diff_untracked(&self, path: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let o = self.git.run_unchecked(
            &self.read().args(["diff", "--no-color", "--no-ext-diff", "--no-index", "--", null, path]),
            cancel,
        )?;
        Ok(parse_diff(&o.stdout_str()))
    }

    /// Changes introduced by a commit (against its first parent).
    pub fn diff_commit(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        validate_revision(oid).map_err(inv)?;
        let o = self.out(
            self.read().args(["-c", "log.showSignature=false", "show", "--no-color", "--no-ext-diff", "--find-renames", "--format=", "--first-parent", "--patch", oid]),
            cancel,
        )?;
        Ok(parse_diff(&o))
    }

    /// Compare two revisions, or a revision against the working tree (`b == None`).
    pub fn diff_range(&self, a: &str, b: Option<&str>, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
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
        Ok(self.run(self.read().args(["show", &format!("{rev}:{path}")]), cancel)?.stdout)
    }

    // ----------------------------------------------------------------- refs

    pub fn branches(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError> {
        let o = self.out(self.read().args(["for-each-ref", BRANCH_FORMAT, "refs/heads", "refs/remotes"]), cancel)?;
        Ok(parse_branches(&o))
    }

    pub fn tags(&self, cancel: &CancelToken) -> Result<Vec<Tag>, GitError> {
        Ok(parse_tags(&self.out(self.read().args(["for-each-ref", TAG_FORMAT, "refs/tags"]), cancel)?))
    }

    pub fn stashes(&self, cancel: &CancelToken) -> Result<Vec<Stash>, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["stash", "list", STASH_FORMAT]), cancel)?;
        Ok(parse_stashes(&o.stdout_str()))
    }

    pub fn remotes(&self, cancel: &CancelToken) -> Result<Vec<Remote>, GitError> {
        Ok(parse_remotes(&self.out(self.read().args(["remote", "-v"]), cancel)?))
    }

    pub fn worktrees(&self, cancel: &CancelToken) -> Result<Vec<Worktree>, GitError> {
        let o = self.run(self.read().args(["worktree", "list", "--porcelain", "-z"]), cancel)?;
        Ok(parse_worktrees(&o.stdout))
    }

    pub fn submodules(&self, cancel: &CancelToken) -> Result<Vec<Submodule>, GitError> {
        if !self.root.join(".gitmodules").exists() {
            return Ok(Vec::new());
        }
        Ok(parse_submodules(&self.out(self.read().args(["submodule", "status"]), cancel)?))
    }

    /// Local branches fully merged into `target`.
    pub fn merged_branches(&self, target: &str, cancel: &CancelToken) -> Result<Vec<String>, GitError> {
        validate_revision(target).map_err(inv)?;
        let o = self.out(self.read().args(["for-each-ref", "--format=%(refname:short)", "--merged", target, "refs/heads"]), cancel)?;
        Ok(o.lines().filter(|b| *b != target).map(str::to_owned).collect())
    }

    pub fn reflog(&self, refname: &str, limit: usize, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.git.run_unchecked(
            &self.read().args(["reflog", "show", "--format=%H%x1f%gs", &format!("-n{limit}"), refname, "--"]),
            cancel,
        )?;
        Ok(o.stdout_str().lines().filter_map(|l| l.split_once('\x1f')).map(|(a, b)| (a.to_owned(), b.to_owned())).collect())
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
        self.run(self.mutating().args(["add", "-A"]).paths(paths), cancel).map(drop)
    }

    pub fn stage_all(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["add", "-A"]), cancel).map(drop)
    }

    pub fn unstage(&self, paths: &[&str], cancel: &CancelToken) -> Result<(), GitError> {
        if self.head_oid(cancel)?.is_none() {
            return self.run(self.mutating().args(["rm", "--cached", "-r", "-q"]).paths(paths), cancel).map(drop);
        }
        self.run(self.mutating().args(["restore", "--staged"]).paths(paths), cancel).map(drop)
    }

    pub fn unstage_all(&self, cancel: &CancelToken) -> Result<(), GitError> {
        if self.head_oid(cancel)?.is_none() {
            return self.run(self.mutating().args(["rm", "--cached", "-r", "-q", "."]), cancel).map(drop);
        }
        self.run(self.mutating().args(["reset", "-q"]), cancel).map(drop)
    }

    /// Apply a patch to the index (`reverse` to unstage).
    pub fn apply_cached(&self, patch: &str, reverse: bool, cancel: &CancelToken) -> Result<(), GitError> {
        let mut c = self.mutating().args(["apply", "--cached", "--whitespace=nowarn", "--unidiff-zero"]);
        if reverse {
            c = c.arg("-R");
        }
        self.run(c.arg("-").stdin(patch.as_bytes().to_vec()), cancel).map(drop)
    }

    /// Reverse-apply a patch to the working tree (discard hunk/lines).
    pub fn apply_worktree_reverse(&self, patch: &str, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["apply", "-R", "--whitespace=nowarn", "--unidiff-zero", "-"]).stdin(patch.as_bytes().to_vec()), cancel)
            .map(drop)
    }

    /// Restore tracked paths from the index and delete untracked ones. Callers must
    /// create a safety snapshot first (see `git-ops-journal`).
    pub fn discard(&self, tracked: &[&str], untracked: &[&str], cancel: &CancelToken) -> Result<(), GitError> {
        if !tracked.is_empty() {
            self.run(self.mutating().args(["restore", "--worktree"]).paths(tracked), cancel)?;
        }
        if !untracked.is_empty() {
            self.run(self.mutating().args(["clean", "-f", "-q"]).paths(untracked), cancel)?;
        }
        Ok(())
    }

    /// Create a commit object for the current working tree state *without* touching
    /// the index, refs or files (`git stash create` + untracked). Returns `None` when clean.
    pub fn snapshot_worktree(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self.out(self.mutating().args(["stash", "create", "git-herder safety snapshot"]), cancel)?;
        let oid = o.trim();
        Ok((!oid.is_empty()).then(|| oid.to_owned()))
    }

    pub fn add_to_ignore(&self, pattern: &str, local_exclude: bool, cancel: &CancelToken) -> Result<(), GitError> {
        if pattern.contains('\n') {
            return Err(inv("pattern contains a newline".into()));
        }
        let file = if local_exclude {
            let p = self.git_dir(cancel)?.join("info").join("exclude");
            std::fs::create_dir_all(p.parent().expect("has parent"))?;
            p
        } else {
            self.root.join(".gitignore")
        };
        let mut content = std::fs::read_to_string(&file).unwrap_or_default();
        if !content.is_empty() && !content.ends_with('\n') {
            content.push('\n');
        }
        content.push_str(pattern);
        content.push('\n');
        std::fs::write(file, content)?;
        Ok(())
    }

    // ----------------------------------------------------------------- commit

    pub fn commit(&self, message: &str, opts: &CommitOptions, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        if message.trim().is_empty() && !opts.amend {
            return Err(inv("commit message is empty".into()));
        }
        let mut c = self.mutating().args(["commit", "--cleanup=strip"]);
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
        Ok(self.out(self.read().args(["log", "-1", "--format=%B"]), cancel)?.trim_end().to_owned())
    }

    pub fn commit_template(&self, cancel: &CancelToken) -> Option<String> {
        let path = self.config_get("commit.template", cancel).ok()??;
        let path = if let Some(rest) = path.strip_prefix("~/") {
            dirs_home()?.join(rest)
        } else {
            self.root.join(path)
        };
        std::fs::read_to_string(path).ok()
    }

    // ----------------------------------------------------------------- branches

    pub fn checkout(&self, target: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(target).map_err(inv)?;
        self.run(self.mutating().args(["switch", "--no-guess", "--quiet"]).arg(target), cancel)
            .or_else(|_| self.run(self.mutating().args(["checkout", "--quiet"]).arg(target).arg("--"), cancel))
            .map(drop)
    }

    /// Check out a remote branch as a new tracking local branch.
    pub fn checkout_tracking(&self, remote_branch: &str, local: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(local).map_err(inv)?;
        validate_revision(remote_branch).map_err(inv)?;
        self.run(self.mutating().args(["switch", "--quiet", "--track", "-c", local, remote_branch]), cancel).map(drop)
    }

    pub fn checkout_detached(&self, rev: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        self.run(self.mutating().args(["switch", "--quiet", "--detach", rev]), cancel).map(drop)
    }

    pub fn create_branch(&self, name: &str, start: Option<&str>, checkout: bool, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(name).map_err(inv)?;
        let mut c = if checkout { self.mutating().args(["switch", "--quiet", "-c", name]) } else { self.mutating().args(["branch", name]) };
        if let Some(s) = start {
            validate_revision(s).map_err(inv)?;
            c = c.arg(s);
        }
        self.run(c, cancel).map(drop)
    }

    pub fn rename_branch(&self, old: &str, new: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(old).map_err(inv)?;
        validate_branch_name(new).map_err(inv)?;
        self.run(self.mutating().args(["branch", "-m", old, new]), cancel).map(drop)
    }

    pub fn delete_branch(&self, name: &str, force: bool, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(name).map_err(inv)?;
        self.run(self.mutating().args(["branch", if force { "-D" } else { "-d" }, name]), cancel).map(drop)
    }

    pub fn delete_remote_branch(&self, remote: &str, branch: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(remote).map_err(inv)?;
        validate_branch_name(branch).map_err(inv)?;
        self.run(self.network().args(["push", remote, "--delete", branch]), cancel).map(drop)
    }

    pub fn set_upstream(&self, branch: &str, upstream: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_branch_name(branch).map_err(inv)?;
        validate_revision(upstream).map_err(inv)?;
        self.run(self.mutating().args(["branch", &format!("--set-upstream-to={upstream}"), branch]), cancel).map(drop)
    }

    pub fn update_ref(&self, name: &str, oid: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        validate_revision(oid).map_err(inv)?;
        self.run(self.mutating().args(["update-ref", "-m", "git-herder", name, oid]), cancel).map(drop)
    }

    pub fn delete_ref(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["update-ref", "-d", name]), cancel).map(drop)
    }

    pub fn list_refs(&self, prefix: &str, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.out(self.read().args(["for-each-ref", "--format=%(refname)%1f%(objectname)", prefix]), cancel)?;
        Ok(o.lines().filter_map(|l| l.split_once('\x1f')).map(|(a, b)| (a.to_owned(), b.to_owned())).collect())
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
        self.run(self.mutating().args(["rebase", upstream]), cancel)
    }

    /// Run `git rebase -i <base>` with a pre-computed todo list (no editor involved).
    pub fn rebase_interactive(&self, base: &str, todo: &[RebaseTodoItem], cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(base).map_err(inv)?;
        let mut text = String::new();
        for item in todo {
            validate_revision(&item.oid).map_err(inv)?;
            text.push_str(&format!("{} {} {}\n", item.action.keyword(), item.oid, item.summary.replace('\n', " ")));
        }
        let dir = std::env::temp_dir().join(format!("git-herder-todo-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let todo_file = dir.join("todo");
        std::fs::write(&todo_file, text)?;
        // GIT_SEQUENCE_EDITOR receives the todo path as argument: copy ours over it.
        let editor = if cfg!(windows) {
            format!("cp '{}'", todo_file.display().to_string().replace('\\', "/"))
        } else {
            format!("cp '{}'", todo_file.display())
        };
        let c = self.mutating().args(["rebase", "-i", "--autostash", base]).env("GIT_SEQUENCE_EDITOR", editor);
        let r = self.run(c, cancel);
        let _ = std::fs::remove_dir_all(dir);
        r
    }

    /// Commits from `base` (exclusive) to HEAD, oldest first, ready for an interactive rebase.
    pub fn rebase_plan(&self, base: &str, cancel: &CancelToken) -> Result<Vec<RebaseTodoItem>, GitError> {
        validate_revision(base).map_err(inv)?;
        let o = self.out(self.read().args(["log", "--reverse", "--format=%H%x1f%s", &format!("{base}..HEAD")]), cancel)?;
        Ok(o.lines()
            .filter_map(|l| l.split_once('\x1f'))
            .map(|(oid, s)| RebaseTodoItem { action: RebaseAction::Pick, oid: oid.into(), summary: s.into() })
            .collect())
    }

    pub fn cherry_pick(&self, oid: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(oid).map_err(inv)?;
        self.run(self.mutating().args(["cherry-pick", oid]), cancel)
    }

    pub fn revert(&self, oid: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_revision(oid).map_err(inv)?;
        self.run(self.mutating().args(["revert", "--no-edit", oid]), cancel)
    }

    pub fn reset(&self, rev: &str, mode: ResetMode, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        let m = match mode {
            ResetMode::Soft => "--soft",
            ResetMode::Mixed => "--mixed",
            ResetMode::Hard => "--hard",
        };
        self.run(self.mutating().args(["reset", "-q", m, rev, "--"]), cancel).map(drop)
    }

    /// Continue / skip / abort the operation in progress.
    pub fn sequencer(&self, op: InProgressOp, action: SequencerAction, cancel: &CancelToken) -> Result<GitOutput, GitError> {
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
        self.run(self.mutating().args([cmd, flag]).env("GIT_EDITOR", "true"), cancel)
    }

    // ----------------------------------------------------------------- conflicts

    pub fn checkout_side(&self, path: &str, side: ConflictSide, cancel: &CancelToken) -> Result<(), GitError> {
        let flag = match side {
            ConflictSide::Ours => "--ours",
            ConflictSide::Theirs => "--theirs",
        };
        self.run(self.mutating().args(["checkout", flag]).paths([path]), cancel)?;
        self.mark_resolved(path, cancel)
    }

    pub fn mark_resolved(&self, path: &str, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().arg("add").paths([path]), cancel).map(drop)
    }

    /// Base / ours / theirs blobs of a conflicted file (stages 1, 2, 3).
    pub fn conflict_versions(&self, path: &str, cancel: &CancelToken) -> Result<[Option<String>; 3], GitError> {
        let mut v: [Option<String>; 3] = [None, None, None];
        for (i, stage) in [1, 2, 3].into_iter().enumerate() {
            let o = self.git.run_unchecked(&self.read().args(["show", &format!(":{stage}:{path}")]), cancel)?;
            if o.code == 0 {
                v[i] = Some(o.stdout_str());
            }
        }
        Ok(v)
    }

    // ----------------------------------------------------------------- tags & stashes

    pub fn create_tag(&self, name: &str, rev: &str, message: Option<&str>, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        validate_revision(rev).map_err(inv)?;
        let c = match message {
            Some(m) => self.mutating().args(["tag", "-a", name, rev, "-F", "-"]).stdin(m.as_bytes().to_vec()),
            None => self.mutating().args(["tag", name, rev]),
        };
        self.run(c, cancel).map(drop)
    }

    pub fn delete_tag(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["tag", "-d", name]), cancel).map(drop)
    }

    pub fn stash_push(&self, message: Option<&str>, include_untracked: bool, paths: &[&str], cancel: &CancelToken) -> Result<(), GitError> {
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
        self.run(self.mutating().args(["stash", if pop { "pop" } else { "apply" }, "--index", &format!("stash@{{{index}}}")]), cancel)
    }

    pub fn stash_drop(&self, index: usize, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["stash", "drop", "--quiet", &format!("stash@{{{index}}}")]), cancel).map(drop)
    }

    /// Re-insert a stash commit (undo of drop).
    pub fn stash_store(&self, oid: &str, message: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(oid).map_err(inv)?;
        self.run(self.mutating().args(["stash", "store", "-m", message, oid]), cancel).map(drop)
    }

    pub fn format_patch(&self, oid: &str, cancel: &CancelToken) -> Result<String, GitError> {
        validate_revision(oid).map_err(inv)?;
        self.out(self.read().args(["format-patch", "-1", "--stdout", oid]), cancel)
    }

    // ----------------------------------------------------------------- remotes

    pub fn fetch(&self, remote: Option<&str>, prune: bool, cancel: &CancelToken) -> Result<GitOutput, GitError> {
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

    /// Push. Forcing always uses `--force-with-lease` (never bare `--force`).
    pub fn push(&self, opts: &PushOptions, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["push", "--progress"]);
        if opts.force_with_lease {
            match &opts.expected_remote_oid {
                Some(oid) => {
                    validate_revision(oid).map_err(inv)?;
                    c = c.arg(format!("--force-with-lease={}:{}", opts.branch.as_deref().unwrap_or("HEAD"), oid));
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

    pub fn clone_repo(git: &Git, url: &str, dest: &Path, opts: &CloneOptions, cancel: &CancelToken) -> Result<Repo, GitError> {
        if url.starts_with('-') || url.trim().is_empty() {
            return Err(inv(format!("invalid url: {url}")));
        }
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
        git.run(&c.arg("--").arg(url).arg(dest), cancel)?;
        Ok(Repo::new(git.clone(), dest))
    }

    pub fn remote_add(&self, name: &str, url: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        if url.starts_with('-') {
            return Err(inv("invalid url".into()));
        }
        self.run(self.mutating().args(["remote", "add", name, url]), cancel).map(drop)
    }

    pub fn remote_rename(&self, old: &str, new: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(old).map_err(inv)?;
        validate_ref_name(new).map_err(inv)?;
        self.run(self.mutating().args(["remote", "rename", old, new]), cancel).map(drop)
    }

    pub fn remote_remove(&self, name: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.mutating().args(["remote", "remove", name]), cancel).map(drop)
    }

    pub fn remote_set_url(&self, name: &str, url: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_ref_name(name).map_err(inv)?;
        if url.starts_with('-') {
            return Err(inv("invalid url".into()));
        }
        self.run(self.mutating().args(["remote", "set-url", name, url]), cancel).map(drop)
    }

    pub fn remote_prune(&self, name: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        validate_ref_name(name).map_err(inv)?;
        self.run(self.network().args(["remote", "prune", name]), cancel)
    }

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
        self.run(self.mutating().args(["bisect", "reset"]), cancel).map(drop)
    }

    /// `refs/bisect/bad` and `refs/bisect/good-*` for highlighting.
    pub fn bisect_refs(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        self.list_refs("refs/bisect", cancel)
    }

    // ----------------------------------------------------------------- worktrees & submodules

    pub fn worktree_add(&self, path: &Path, branch: Option<&str>, new_branch: Option<&str>, cancel: &CancelToken) -> Result<(), GitError> {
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
        self.run(self.mutating().args(["worktree", "prune"]), cancel).map(drop)
    }

    pub fn submodule_update(&self, init: bool, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        let mut c = self.network().args(["submodule", "update", "--recursive"]);
        if init {
            c = c.arg("--init");
        }
        self.run(c, cancel)
    }

    pub fn submodule_sync(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["submodule", "sync", "--recursive"]), cancel).map(drop)
    }

    // ----------------------------------------------------------------- maintenance

    pub fn gc_auto(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(self.mutating().args(["gc", "--auto", "--quiet"]).timeout(Duration::from_secs(3600)), cancel)
    }

    pub fn maintenance_run(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(self.mutating().args(["maintenance", "run"]).timeout(Duration::from_secs(3600)), cancel)
    }

    pub fn prune_preview(&self, cancel: &CancelToken) -> Result<String, GitError> {
        self.out(self.read().args(["prune", "--dry-run", "--verbose"]), cancel)
    }

    pub fn prune(&self, cancel: &CancelToken) -> Result<(), GitError> {
        self.run(self.mutating().args(["prune"]), cancel).map(drop)
    }

    /// `git clean -n` preview (never deletes).
    pub fn clean_preview(&self, include_ignored: bool, cancel: &CancelToken) -> Result<Vec<String>, GitError> {
        let mut c = self.read().args(["clean", "-n", "-d"]);
        if include_ignored {
            c = c.arg("-x");
        }
        Ok(self.out(c, cancel)?.lines().filter_map(|l| l.strip_prefix("Would remove ")).map(str::to_owned).collect())
    }

    pub fn fsck(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(self.read().args(["fsck", "--no-progress", "--no-dangling"]), cancel)
    }

    pub fn count_objects(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.out(self.read().args(["count-objects", "-v"]), cancel)?;
        Ok(o.lines().filter_map(|l| l.split_once(": ")).map(|(a, b)| (a.to_owned(), b.to_owned())).collect())
    }

    /// Repository-local config keys that execute programs (security review surface).
    pub fn risky_local_config(&self, cancel: &CancelToken) -> Result<Vec<(String, String)>, GitError> {
        let o = self.git.run_unchecked(&self.read().args(["config", "--local", "--list", "-z"]), cancel)?;
        let risky = ["core.fsmonitor", "core.sshcommand", "core.hookspath", "core.pager", "core.editor", "credential.helper", "diff.external", "gpg.program"];
        Ok(o.stdout
            .split(|b| *b == 0)
            .filter_map(|e| {
                let s = String::from_utf8_lossy(e);
                let (k, v) = s.split_once('\n')?;
                let k = k.to_ascii_lowercase();
                (risky.contains(&k.as_str()) || k.ends_with(".textconv") || k.starts_with("filter.") && (k.ends_with(".clean") || k.ends_with(".smudge") || k.ends_with(".process")))
                    .then(|| (k, v.to_owned()))
            })
            .filter(|(k, v)| !(k == "core.fsmonitor" && v == "false"))
            .collect())
    }
}

/// Options for [`Repo::commit`].
#[derive(Clone, Debug, Default)]
pub struct CommitOptions {
    pub amend: bool,
    pub allow_empty: bool,
    pub no_verify: bool,
    pub signoff: bool,
}

#[derive(Clone, Debug, Default)]
pub struct PushOptions {
    pub remote: Option<String>,
    pub branch: Option<String>,
    pub set_upstream: bool,
    pub force_with_lease: bool,
    pub expected_remote_oid: Option<String>,
    pub tags: bool,
}

#[derive(Clone, Debug)]
pub struct CloneOptions {
    pub depth: Option<u32>,
    pub blobless: bool,
    pub recurse_submodules: bool,
    pub background: bool,
}

impl Default for CloneOptions {
    fn default() -> Self {
        Self { depth: None, blobless: false, recurse_submodules: false, background: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SequencerAction {
    Continue,
    Skip,
    Abort,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SignatureStatus {
    None,
    Good,
    Bad,
    UnknownValidity,
    Expired,
    ExpiredKey,
    Revoked,
    CannotCheck,
}

impl SignatureStatus {
    fn from_code(c: &str) -> Self {
        match c {
            "G" => Self::Good,
            "B" => Self::Bad,
            "U" => Self::UnknownValidity,
            "X" => Self::Expired,
            "Y" => Self::ExpiredKey,
            "R" => Self::Revoked,
            "E" => Self::CannotCheck,
            _ => Self::None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "Not signed",
            Self::Good => "Good signature",
            Self::Bad => "BAD signature",
            Self::UnknownValidity => "Signed (unknown validity)",
            Self::Expired => "Signature expired",
            Self::ExpiredKey => "Signed by expired key",
            Self::Revoked => "Signed by revoked key",
            Self::CannotCheck => "Signature cannot be checked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CommitDetails {
    pub oid: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_email: String,
    pub committer_time: i64,
    pub signature: SignatureStatus,
    pub signer: Option<String>,
    pub message: String,
    pub contained_in: Vec<String>,
}

/// Extract the culprit oid from `git bisect good/bad` output, if bisect finished.
/// Handles both `is the first bad commit` (old) and `is the first 'bad' commit` (2.4x+).
pub fn parse_bisect_result(stdout: &str) -> Option<String> {
    stdout.lines().find_map(|l| {
        let (oid, rest) = l.split_once(' ')?;
        (rest.starts_with("is the first bad commit") || rest.starts_with("is the first 'bad' commit"))
            .then(|| oid.to_owned())
    })
}

/// Detect a paused operation from the git directory's marker files.
pub fn detect_operation(git_dir: &Path) -> Option<InProgressOp> {
    if git_dir.join("rebase-merge").is_dir() {
        return Some(if git_dir.join("rebase-merge/interactive").exists() {
            InProgressOp::RebaseInteractive
        } else {
            InProgressOp::Rebase
        });
    }
    if git_dir.join("rebase-apply").is_dir() {
        return Some(if git_dir.join("rebase-apply/applying").exists() { InProgressOp::Am } else { InProgressOp::Rebase });
    }
    if git_dir.join("MERGE_HEAD").exists() {
        return Some(InProgressOp::Merge);
    }
    if git_dir.join("CHERRY_PICK_HEAD").exists() {
        return Some(InProgressOp::CherryPick);
    }
    if git_dir.join("REVERT_HEAD").exists() {
        return Some(InProgressOp::Revert);
    }
    if git_dir.join("BISECT_LOG").exists() {
        return Some(InProgressOp::Bisect);
    }
    None
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}
