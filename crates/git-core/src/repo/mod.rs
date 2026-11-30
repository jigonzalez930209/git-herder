//! High-level, validated operations on one repository.
mod branches;
mod inspect;
mod maintenance;
mod remotes;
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
        }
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
