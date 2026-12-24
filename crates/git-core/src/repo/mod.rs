//! High-level, validated operations on one repository.
mod branches;
mod history;
mod hooks;
pub use hooks::*;
mod lfs;
mod notes;
pub use notes::*;
mod radar;
pub use history::*;
pub use lfs::*;
pub use radar::*;
mod inspect;
mod maintenance;
mod remotes;
pub mod trust;
mod types;
mod worktree_ops;

use std::path::{Path, PathBuf};
use std::time::Duration;
pub use types::*;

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
    /// Set until the user trusts the repository: config that runs programs is neutralised
    /// on every command ([`trust`]).
    pub untrusted: Option<trust::UntrustedPolicy>,
}

fn inv(e: String) -> GitError {
    GitError::InvalidArgument(e)
}

impl Repo {
    pub fn new(git: Git, root: impl Into<PathBuf>) -> Self {
        Self {
            git,
            root: root.into(),
            background: true,
            untrusted: None,
        }
    }

    /// Treat the repository as untrusted ([`trust`]).
    pub fn untrusted(mut self, policy: trust::UntrustedPolicy) -> Self {
        self.untrusted = Some(policy);
        self
    }

    fn prepare(&self, mut c: GitCommand) -> GitCommand {
        c.background = self.background;
        c.timeout = self.git.time_limit(&c);
        if let Some(policy) = &self.untrusted {
            // Fail closed: without the config listing, still no hooks and no fsmonitor.
            c.config = trust::untrusted_overrides(&self.git, &self.root, policy, &CancelToken::new())
                .unwrap_or_else(|_| trust::overrides_for(&[], &policy.hooks_dir));
        }
        c
    }
    fn read(&self) -> GitCommand {
        self.prepare(GitCommand::read(&self.root))
    }
    fn mutating(&self) -> GitCommand {
        self.prepare(GitCommand::mutating(&self.root))
    }
    fn network(&self) -> GitCommand {
        self.prepare(GitCommand::network(&self.root))
    }
    fn run(&self, cmd: GitCommand, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.git.run(&cmd, cancel)
    }
    /// Runs a command the app itself builds (never user input) in this repository and
    /// returns its output, or its error text. Used by the operation sandbox.
    pub fn raw(&self, args: &[&str], cancel: &CancelToken) -> Result<String, String> {
        self.out(self.mutating().args(args.iter().copied()), cancel)
            .map_err(|e| e.to_string())
    }

    fn out(&self, cmd: GitCommand, cancel: &CancelToken) -> Result<String, GitError> {
        Ok(self.run(cmd, cancel)?.stdout_str())
    }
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
        return Some(if git_dir.join("rebase-apply/applying").exists() {
            InProgressOp::Am
        } else {
            InProgressOp::Rebase
        });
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
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}
