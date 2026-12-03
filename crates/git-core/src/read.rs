//! The reads Git Herder needs to show a repository, behind one trait so they can come
//! from system Git ([`Repo`], the reference) or, in read-only mode, from the built-in
//! reader (design: `docs/design/gix-readonly.md`).
//!
//! Every implementation must return **the same data** as [`Repo`] for the same
//! repository; `tests/read_equivalence.rs` checks it on a corpus of repositories. What a
//! reader cannot reproduce exactly it refuses with [`GitError::NeedsGit`] instead of
//! returning something close.
use crate::diff::FileDiff;
use crate::log::LogQuery;
use crate::model::{Branch, Commit, Remote, RepoStatus, Stash, Tag};
use crate::repo::CommitDetails;
use crate::{CancelToken, GitError, Repo};

pub trait RepoRead: Send + Sync {
    /// Commits in `git log --date-order` order with their decorations.
    fn log(&self, query: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError>;
    fn commit_details(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError>;
    fn head_oid(&self, cancel: &CancelToken) -> Result<Option<String>, GitError>;
    fn rev_parse(&self, rev: &str, cancel: &CancelToken) -> Result<String, GitError>;
    fn branches(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError>;
    fn tags(&self, cancel: &CancelToken) -> Result<Vec<Tag>, GitError>;
    fn remotes(&self, cancel: &CancelToken) -> Result<Vec<Remote>, GitError>;
    fn stashes(&self, cancel: &CancelToken) -> Result<Vec<Stash>, GitError>;
    /// A file's content at a revision.
    fn show_file(&self, rev: &str, path: &str, cancel: &CancelToken) -> Result<Vec<u8>, GitError>;
    fn diff_commit(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError>;
    fn diff_staged(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError>;
    fn diff_worktree(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError>;
    fn diff_untracked(&self, path: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError>;
    fn status(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError>;
    /// Which reader this is (shown in diagnostics).
    fn backend(&self) -> &'static str;
}

impl RepoRead for Repo {
    fn log(&self, query: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        Repo::log(self, query, cancel)
    }
    fn commit_details(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError> {
        Repo::commit_details(self, oid, cancel)
    }
    fn head_oid(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        Repo::head_oid(self, cancel)
    }
    fn rev_parse(&self, rev: &str, cancel: &CancelToken) -> Result<String, GitError> {
        Repo::rev_parse(self, rev, cancel)
    }
    fn branches(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError> {
        Repo::branches(self, cancel)
    }
    fn tags(&self, cancel: &CancelToken) -> Result<Vec<Tag>, GitError> {
        Repo::tags(self, cancel)
    }
    fn remotes(&self, cancel: &CancelToken) -> Result<Vec<Remote>, GitError> {
        Repo::remotes(self, cancel)
    }
    fn stashes(&self, cancel: &CancelToken) -> Result<Vec<Stash>, GitError> {
        Repo::stashes(self, cancel)
    }
    fn show_file(&self, rev: &str, path: &str, cancel: &CancelToken) -> Result<Vec<u8>, GitError> {
        Repo::show_file(self, rev, path, cancel)
    }
    fn diff_commit(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        Repo::diff_commit(self, oid, cancel)
    }
    fn diff_staged(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        Repo::diff_staged(self, path, ignore_ws, cancel)
    }
    fn diff_worktree(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        Repo::diff_worktree(self, path, ignore_ws, cancel)
    }
    fn diff_untracked(&self, path: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        Repo::diff_untracked(self, path, cancel)
    }
    fn status(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        Repo::status(self, cancel)
    }
    fn backend(&self) -> &'static str {
        "git"
    }
}
