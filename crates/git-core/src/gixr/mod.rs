//! The built-in reader (read-only mode without system Git): [`RepoRead`] on top of
//! gitoxide. It answers exactly like [`crate::Repo`] (checked by
//! `tests/read_equivalence.rs`) or refuses with [`GitError::NeedsGit`].
//!
//! It never runs a program: no hooks, no filter drivers, no `textconv`, no credential
//! helpers — only files of the repository are read.
mod diffs;
mod history;
mod indent;
mod patch;
#[cfg(test)]
mod patch_tests;
mod refs;
mod rename;
mod status;
mod worktree;

use std::path::{Path, PathBuf};

use parking_lot::Mutex;

use crate::diff::FileDiff;
use crate::log::LogQuery;
use crate::model::{Branch, Commit, Remote, RepoStatus, Stash, Tag};
use crate::refname::validate_revision;
use crate::repo::CommitDetails;
use crate::{CancelToken, GitError, RepoRead};

/// A repository read through gitoxide.
pub struct GixRepo {
    /// The open repository and the state of the config files it read: gix keeps the
    /// configuration of when it was opened, so it is reopened when one of them changes.
    repo: Mutex<(gix::ThreadSafeRepository, Vec<Stamp>)>,
    root: PathBuf,
    /// The commit graph of the last log, reused while the refs do not change.
    graph: Mutex<Option<history::Graph>>,
}

fn fail(e: impl std::fmt::Display) -> GitError {
    GitError::Failed {
        code: 128,
        stderr: e.to_string(),
        kind: crate::FailureKind::Other,
    }
}

fn needs(what: &str) -> GitError {
    GitError::NeedsGit(what.to_owned())
}

fn check(cancel: &CancelToken) -> Result<(), GitError> {
    if cancel.is_cancelled() {
        Err(GitError::Cancelled)
    } else {
        Ok(())
    }
}

impl GixRepo {
    /// Opens the repository whose work tree (or bare directory) is `root`.
    pub fn open(root: &Path) -> Result<Self, GitError> {
        let repo = gix::open(root).map_err(fail)?;
        let stamps = stamps(&repo);
        Ok(Self {
            repo: Mutex::new((repo.into_sync(), stamps)),
            root: root.to_owned(),
            graph: Mutex::new(None),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn local(&self) -> gix::Repository {
        let mut slot = self.repo.lock();
        if slot.1.iter().any(Stamp::changed)
            && let Ok(fresh) = gix::open(&self.root)
        {
            *slot = (fresh.clone().into_sync(), stamps(&fresh));
        }
        slot.0.to_thread_local()
    }
}

impl RepoRead for GixRepo {
    fn log(&self, query: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        check(cancel)?;
        self.log_impl(query, cancel)
    }
    fn commit_details(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError> {
        validate_revision(oid).map_err(GitError::InvalidArgument)?;
        check(cancel)?;
        self.details_impl(oid, cancel)
    }
    fn head_oid(&self, _: &CancelToken) -> Result<Option<String>, GitError> {
        let r = self.local();
        Ok(r.head_id().ok().map(|id| id.to_string()))
    }
    fn rev_parse(&self, rev: &str, _: &CancelToken) -> Result<String, GitError> {
        validate_revision(rev).map_err(GitError::InvalidArgument)?;
        let r = self.local();
        let id = r
            .rev_parse_single(format!("{rev}^{{commit}}").as_str())
            .map_err(fail)?;
        Ok(id.to_string())
    }
    fn branches(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError> {
        check(cancel)?;
        self.branches_impl(cancel)
    }
    fn tags(&self, cancel: &CancelToken) -> Result<Vec<Tag>, GitError> {
        check(cancel)?;
        self.tags_impl()
    }
    fn remotes(&self, _: &CancelToken) -> Result<Vec<Remote>, GitError> {
        self.remotes_impl()
    }
    fn stashes(&self, _: &CancelToken) -> Result<Vec<Stash>, GitError> {
        self.stashes_impl()
    }
    fn show_file(&self, rev: &str, path: &str, _: &CancelToken) -> Result<Vec<u8>, GitError> {
        validate_revision(rev).map_err(GitError::InvalidArgument)?;
        let r = self.local();
        let id = r
            .rev_parse_single(format!("{rev}:{path}").as_str())
            .map_err(fail)?;
        let obj = id.object().map_err(fail)?;
        match obj.kind {
            gix::object::Kind::Blob => Ok(obj.detach().data),
            // `git show` lists a tree; nothing in the app asks for one.
            _ => Err(needs("showing a tree")),
        }
    }
    fn diff_commit(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        validate_revision(oid).map_err(GitError::InvalidArgument)?;
        check(cancel)?;
        self.diff_commit_impl(oid)
    }
    fn diff_staged(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        check(cancel)?;
        self.diff_staged_impl(path, ignore_ws)
    }
    fn diff_worktree(
        &self,
        path: Option<&str>,
        ignore_ws: bool,
        cancel: &CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        check(cancel)?;
        self.diff_worktree_impl(path, ignore_ws, cancel)
    }
    fn diff_untracked(&self, path: &str, cancel: &CancelToken) -> Result<Vec<FileDiff>, GitError> {
        check(cancel)?;
        self.diff_untracked_impl(path)
    }
    fn status(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        check(cancel)?;
        self.status_impl(cancel)
    }
    fn backend(&self) -> &'static str {
        "gix"
    }
}

/// A config file and its size and modification time when the repository was opened
/// (`None`: it did not exist).
struct Stamp(PathBuf, Option<(std::time::SystemTime, u64)>);

impl Stamp {
    fn of(path: PathBuf) -> Self {
        let m = std::fs::metadata(&path)
            .ok()
            .and_then(|m| Some((m.modified().ok()?, m.len())));
        Stamp(path, m)
    }
    fn changed(&self) -> bool {
        Stamp::of(self.0.clone()).1 != self.1
    }
}

/// Every config file the repository read, plus the repository's own ones even when
/// they do not exist yet.
fn stamps(r: &gix::Repository) -> Vec<Stamp> {
    let mut paths: Vec<PathBuf> = vec![r.common_dir().join("config"), r.git_dir().join("config.worktree")];
    for s in r.config_snapshot().plumbing().sections() {
        if let Some(p) = s.meta().path.as_ref()
            && !paths.contains(p)
        {
            paths.push(p.clone());
        }
    }
    paths.into_iter().map(Stamp::of).collect()
}

/// `%s`: the first paragraph, each line without trailing white space, joined by spaces
/// (leading blank lines skipped).
pub(crate) fn subject(message: &str) -> String {
    message
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .take_while(|l| !l.trim().is_empty())
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn subject_is_the_first_paragraph() {
        assert_eq!(
            super::subject("\n\nline one  \nline two\n\nbody\n"),
            "line one line two"
        );
        assert_eq!(super::subject("only"), "only");
        assert_eq!(super::subject(""), "");
    }
}
