//! `git-ops-journal`: never lose user work.
//!
//! Before a mutating operation the caller records a [`Snapshot`] of the affected refs
//! (HEAD, branch tips) and, for destructive working-tree operations, a backup:
//!
//! * discarded paths are written as blobs into the object database (`hash-object -w`),
//!   so tracked **and** untracked content can be restored byte for byte;
//! * `reset --hard` keeps a `stash create` commit under `refs/git-herder/backup/*`;
//! * dropped stashes keep their commit id and message.
//!
//! [`Journal::undo`] reverts an entry only if the repository is still in the state the
//! operation left it in, so undo never silently throws away newer work.
mod fsutil;
mod undo;
#[allow(unused_imports)]
pub use fsutil::*;

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use git_core::{CancelToken, GitCommand, GitError, Repo, ResetMode};
use serde::{Deserialize, Serialize};

pub const BACKUP_PREFIX: &str = "refs/git-herder/backup/";

#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error(transparent)]
    Git(#[from] GitError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("cannot undo: {0}")]
    NotUndoable(String),
    #[error("journal file is corrupted: {0}")]
    Corrupted(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpKind {
    Commit,
    Amend,
    Reset,
    Checkout,
    BranchCreate,
    BranchDelete,
    BranchRename,
    Discard,
    StashPush,
    StashPop,
    StashDrop,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Pull,
    Push,
    Fetch,
    Tag,
    Other,
}

impl OpKind {
    /// [`Journal::undo`] knows how to revert this kind of operation.
    pub fn undoable(self) -> bool {
        matches!(
            self,
            OpKind::Commit
                | OpKind::Amend
                | OpKind::Reset
                | OpKind::Checkout
                | OpKind::BranchCreate
                | OpKind::BranchDelete
                | OpKind::Discard
                | OpKind::StashDrop
                | OpKind::Merge
                | OpKind::Rebase
                | OpKind::CherryPick
                | OpKind::Revert
        )
    }

    pub fn label(self) -> &'static str {
        match self {
            OpKind::Commit => "Commit",
            OpKind::Amend => "Amend",
            OpKind::Reset => "Reset",
            OpKind::Checkout => "Checkout",
            OpKind::BranchCreate => "Create branch",
            OpKind::BranchDelete => "Delete branch",
            OpKind::BranchRename => "Rename branch",
            OpKind::Discard => "Discard changes",
            OpKind::StashPush => "Stash",
            OpKind::StashPop => "Stash pop",
            OpKind::StashDrop => "Drop stash",
            OpKind::Merge => "Merge",
            OpKind::Rebase => "Rebase",
            OpKind::CherryPick => "Cherry-pick",
            OpKind::Revert => "Revert",
            OpKind::Pull => "Pull",
            OpKind::Push => "Push",
            OpKind::Fetch => "Fetch",
            OpKind::Tag => "Tag",
            OpKind::Other => "Operation",
        }
    }
}

/// State of HEAD and selected refs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Checked-out branch (`None` = detached or unborn).
    pub head_branch: Option<String>,
    pub head_oid: Option<String>,
    /// `(full ref name, oid or None if missing)`.
    pub refs: Vec<(String, Option<String>)>,
}

impl Snapshot {
    pub fn capture(repo: &Repo, refs: &[String], cancel: &CancelToken) -> Result<Self, GitError> {
        let sym = repo.git.run_unchecked(
            &GitCommand::read(&repo.root).args(["symbolic-ref", "-q", "--short", "HEAD"]),
            cancel,
        )?;
        let head_branch = (sym.code == 0).then(|| sym.stdout_str().trim().to_owned());
        let head_oid = repo.head_oid(cancel)?;
        let mut v = Vec::new();
        for r in refs {
            v.push((r.clone(), repo.read_ref(r, cancel)?));
        }
        Ok(Self {
            head_branch,
            head_oid,
            refs: v,
        })
    }
}

/// A file's content saved before a discard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileBackup {
    pub path: String,
    /// Blob id, `None` when the file did not exist.
    pub blob: Option<String>,
    #[serde(default)]
    pub executable: bool,
    /// What the discard left on disk: `after_known` tells "no file" from "not recorded"
    /// (entries of older versions).
    #[serde(default)]
    pub after_known: bool,
    #[serde(default)]
    pub after_blob: Option<String>,
    /// Target of a symbolic link (links have no blob).
    #[serde(default)]
    pub link: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub repo: PathBuf,
    pub kind: OpKind,
    pub label: String,
    pub time: u64,
    pub before: Snapshot,
    pub after: Option<Snapshot>,
    pub backup_ref: Option<String>,
    pub files: Vec<FileBackup>,
    /// Stash commit + message for `StashDrop`.
    pub stash: Option<(String, String)>,
    pub undone: bool,
    pub succeeded: bool,
    pub message: Option<String>,
    #[serde(default)]
    pub reset_mode: Option<String>,
    /// Index tree a squash merge left: undoing it must not touch anything newer.
    #[serde(default)]
    pub after_tree: Option<String>,
}

impl Entry {
    pub fn undoable(&self) -> bool {
        !self.undone && self.succeeded && self.kind.undoable()
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The persistent journal (JSON file, capped).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Journal {
    pub entries: Vec<Entry>,
    next_id: u64,
    #[serde(skip)]
    path: Option<PathBuf>,
}

pub const MAX_ENTRIES: usize = 1_000;

impl Journal {
    pub fn in_memory() -> Self {
        Self {
            next_id: 1,
            ..Default::default()
        }
    }

    /// Load from `path`; a corrupted file is moved aside to `*.corrupt` and a new journal starts.
    pub fn open(path: &Path) -> Result<Self, JournalError> {
        let mut j = match std::fs::read_to_string(path) {
            Ok(s) => match serde_json::from_str::<Journal>(&s) {
                Ok(j) => j,
                Err(e) => {
                    let _ = std::fs::rename(path, path.with_extension("corrupt"));
                    let mut j = Journal::in_memory();
                    j.path = Some(path.to_path_buf());
                    j.save()?;
                    return Err(JournalError::Corrupted(e.to_string())).or(Ok(j));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Journal::in_memory(),
            Err(e) => return Err(e.into()),
        };
        j.path = Some(path.to_path_buf());
        j.next_id = j
            .next_id
            .max(j.entries.iter().map(|e| e.id + 1).max().unwrap_or(1));
        Ok(j)
    }

    pub fn save(&self) -> Result<(), JournalError> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
            }
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(
            &tmp,
            serde_json::to_vec_pretty(self).map_err(|e| JournalError::Corrupted(e.to_string()))?,
        )?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn for_repo<'a>(&'a self, repo: &'a Path) -> impl Iterator<Item = &'a Entry> + 'a {
        self.entries.iter().rev().filter(move |e| e.repo == repo)
    }

    pub fn last_undoable<'a>(&'a self, repo: &'a Path) -> Option<&'a Entry> {
        self.for_repo(repo).find(|e| e.undoable())
    }

    /// Record the state before an operation. `refs` are full ref names to snapshot.
    pub fn begin(
        &mut self,
        repo: &Repo,
        kind: OpKind,
        label: impl Into<String>,
        refs: &[String],
        cancel: &CancelToken,
    ) -> Result<u64, JournalError> {
        let before = Snapshot::capture(repo, refs, cancel)?;
        let id = self.next_id.max(1);
        self.next_id = id + 1;
        let mut entry = Entry {
            id,
            repo: repo.root.clone(),
            kind,
            label: label.into(),
            time: now(),
            before,
            after: None,
            backup_ref: None,
            files: Vec::new(),
            stash: None,
            undone: false,
            succeeded: false,
            message: None,
            reset_mode: None,
            after_tree: None,
        };
        if (kind == OpKind::Reset || kind == OpKind::Merge || kind == OpKind::Rebase)
            && let Some(oid) = repo.snapshot_worktree(cancel)?
        {
            let name = format!("{BACKUP_PREFIX}{}-{id}", entry.time);
            repo.update_ref(&name, &oid, cancel)?;
            entry.backup_ref = Some(name);
        }
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            let n = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..n);
        }
        Ok(id)
    }

    /// Save the content of `paths` before discarding them.
    pub fn backup_files(
        &mut self,
        id: u64,
        repo: &Repo,
        paths: &[&str],
        cancel: &CancelToken,
    ) -> Result<(), JournalError> {
        let mut files = Vec::new();
        let mut present = Vec::new();
        for p in paths {
            let full = repo.root.join(p);
            let meta = std::fs::symlink_metadata(&full);
            if let Ok(m) = &meta
                && m.is_dir()
            {
                return Err(JournalError::NotUndoable(
                    "cannot safely back up a directory".into(),
                ));
            }
            if meta.as_ref().is_ok_and(|m| m.is_file()) {
                present.push((files.len(), *p));
            }
            files.push(FileBackup {
                path: (*p).to_owned(),
                blob: None,
                executable: is_executable(meta.ok()),
                after_known: false,
                after_blob: None,
                link: std::fs::read_link(&full).ok(),
            });
        }
        let names: Vec<&str> = present.iter().map(|(_, p)| *p).collect();
        for ((i, _), blob) in present.iter().zip(repo.hash_files(&names, true, cancel)?) {
            files[*i].blob = Some(blob);
        }
        if let Some(e) = self.entry_mut(id) {
            e.files.extend(files);
            if e.backup_ref.is_none() && e.files.iter().any(|f| f.blob.is_some()) {
                // Keep blobs reachable so `gc` cannot collect them before expiry.
                let tree = keep_blobs_tree(repo, &e.files, cancel)?;
                let name = format!("{BACKUP_PREFIX}{}-{id}", e.time);
                repo.update_ref(&name, &tree, cancel)?;
                e.backup_ref = Some(name);
            }
        }
        Ok(())
    }

    pub fn record_stash(&mut self, id: u64, oid: String, message: String) {
        if let Some(e) = self.entry_mut(id) {
            e.stash = Some((oid, message));
        }
    }

    pub fn record_reset_mode(&mut self, id: u64, mode: ResetMode) {
        if let Some(e) = self.entry_mut(id) {
            e.reset_mode = Some(
                match mode {
                    ResetMode::Soft => "soft",
                    ResetMode::Mixed => "mixed",
                    ResetMode::Hard => "hard",
                }
                .to_owned(),
            );
        }
    }

    /// Record the result of the operation.
    pub fn finish(
        &mut self,
        id: u64,
        repo: &Repo,
        ok: bool,
        message: Option<String>,
        cancel: &CancelToken,
    ) -> Result<(), JournalError> {
        let refs: Vec<String> = self
            .entry(id)
            .map(|e| e.before.refs.iter().map(|r| r.0.clone()).collect())
            .unwrap_or_default();
        let after = Snapshot::capture(repo, &refs, cancel)?;
        let left = match self.entry(id) {
            Some(e) if ok && !e.files.is_empty() => file_states(repo, &e.files, cancel).ok(),
            _ => None,
        };
        let squashed = self
            .entry(id)
            .is_some_and(|e| ok && e.kind == OpKind::Merge && e.before.head_oid == after.head_oid);
        let after_tree = squashed.then(|| repo.write_tree(cancel).ok()).flatten();
        if let Some(e) = self.entry_mut(id) {
            e.after_tree = after_tree;
            for (f, state) in e.files.iter_mut().zip(left.into_iter().flatten()) {
                (f.after_known, f.after_blob) = (true, state);
            }
            e.after = Some(after);
            e.succeeded = ok;
            e.message = message.map(|m| git_core::scrub_url_creds(&m).into_owned());
        }
        self.save()
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn entry_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }
}
