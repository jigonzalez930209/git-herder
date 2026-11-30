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
        let sym = repo.git.run_unchecked(&GitCommand::read(&repo.root).args(["symbolic-ref", "-q", "--short", "HEAD"]), cancel)?;
        let head_branch = (sym.code == 0).then(|| sym.stdout_str().trim().to_owned());
        let head_oid = repo.head_oid(cancel)?;
        let mut v = Vec::new();
        for r in refs {
            v.push((r.clone(), repo.read_ref(r, cancel)?));
        }
        Ok(Self { head_branch, head_oid, refs: v })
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
}

impl Entry {
    pub fn undoable(&self) -> bool {
        !self.undone
            && self.succeeded
            && matches!(
                self.kind,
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
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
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
        Self { next_id: 1, ..Default::default() }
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
        j.next_id = j.next_id.max(j.entries.iter().map(|e| e.id + 1).max().unwrap_or(1));
        Ok(j)
    }

    pub fn save(&self) -> Result<(), JournalError> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(|e| JournalError::Corrupted(e.to_string()))?)?;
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
    pub fn begin(&mut self, repo: &Repo, kind: OpKind, label: impl Into<String>, refs: &[String], cancel: &CancelToken) -> Result<u64, JournalError> {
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
        };
        if kind == OpKind::Reset || kind == OpKind::Merge || kind == OpKind::Rebase {
            if let Some(oid) = repo.snapshot_worktree(cancel)? {
                let name = format!("{BACKUP_PREFIX}{}-{id}", entry.time);
                repo.update_ref(&name, &oid, cancel)?;
                entry.backup_ref = Some(name);
            }
        }
        self.entries.push(entry);
        if self.entries.len() > MAX_ENTRIES {
            let n = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..n);
        }
        Ok(id)
    }

    /// Save the content of `paths` before discarding them.
    pub fn backup_files(&mut self, id: u64, repo: &Repo, paths: &[&str], cancel: &CancelToken) -> Result<(), JournalError> {
        let mut files = Vec::new();
        for p in paths {
            let full = repo.root.join(p);
            let meta = std::fs::symlink_metadata(&full);
            let blob = if meta.as_ref().is_ok_and(|m| m.is_file()) {
                let o = repo.git.run(&GitCommand::mutating(&repo.root).args(["hash-object", "-w", "--no-filters"]).paths([p]), cancel)?;
                Some(o.stdout_str().trim().to_owned())
            } else {
                None
            };
            files.push(FileBackup { path: (*p).to_owned(), blob, executable: is_executable(meta.ok()) });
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

    /// Record the result of the operation.
    pub fn finish(&mut self, id: u64, repo: &Repo, ok: bool, message: Option<String>, cancel: &CancelToken) -> Result<(), JournalError> {
        let refs: Vec<String> = self.entry(id).map(|e| e.before.refs.iter().map(|r| r.0.clone()).collect()).unwrap_or_default();
        let after = Snapshot::capture(repo, &refs, cancel)?;
        if let Some(e) = self.entry_mut(id) {
            e.after = Some(after);
            e.succeeded = ok;
            e.message = message;
        }
        self.save()
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn entry_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    /// Undo an entry. Refuses when HEAD moved since the operation (newer work exists).
    pub fn undo(&mut self, id: u64, repo: &Repo, cancel: &CancelToken) -> Result<String, JournalError> {
        let e = self.entry(id).cloned().ok_or_else(|| JournalError::NotUndoable("unknown entry".into()))?;
        if !e.undoable() {
            return Err(JournalError::NotUndoable(format!("{} cannot be undone", e.kind.label())));
        }
        let current = Snapshot::capture(repo, &[], cancel)?;
        let after = e.after.clone().unwrap_or_default();
        let ref_moving = !matches!(e.kind, OpKind::Discard | OpKind::StashDrop | OpKind::BranchDelete | OpKind::BranchCreate);
        if ref_moving && (current.head_oid != after.head_oid || current.head_branch != after.head_branch) {
            return Err(JournalError::NotUndoable("the repository changed after this operation; use the reflog to recover".into()));
        }
        let msg = match e.kind {
            OpKind::Commit | OpKind::Amend => {
                let target = e.before.head_oid.clone().ok_or_else(|| JournalError::NotUndoable("no previous commit (first commit)".into()))?;
                repo.reset(&target, ResetMode::Soft, cancel)?;
                format!("HEAD moved back to {}; the changes are staged", short(&target))
            }
            OpKind::Merge | OpKind::Rebase | OpKind::CherryPick | OpKind::Revert => {
                let target = e.before.head_oid.clone().ok_or_else(|| JournalError::NotUndoable("no previous HEAD".into()))?;
                repo.git.run(&GitCommand::mutating(&repo.root).args(["reset", "-q", "--keep", &target]), cancel)?;
                format!("HEAD restored to {}", short(&target))
            }
            OpKind::Reset => {
                let target = e.before.head_oid.clone().ok_or_else(|| JournalError::NotUndoable("no previous HEAD".into()))?;
                if let Some(backup) = &e.backup_ref {
                    repo.reset(&target, ResetMode::Hard, cancel)?;
                    repo.git.run(&GitCommand::mutating(&repo.root).args(["stash", "apply", "--index", "-q", backup]), cancel)?;
                } else {
                    repo.reset(&target, ResetMode::Soft, cancel)?;
                }
                format!("HEAD restored to {}", short(&target))
            }
            OpKind::Checkout => {
                match (&e.before.head_branch, &e.before.head_oid) {
                    (Some(b), _) => repo.checkout(b, cancel)?,
                    (None, Some(oid)) => repo.checkout_detached(oid, cancel)?,
                    _ => return Err(JournalError::NotUndoable("unknown previous HEAD".into())),
                }
                "previous checkout restored".into()
            }
            OpKind::BranchDelete => {
                let mut restored = Vec::new();
                for (name, oid) in &e.before.refs {
                    if let Some(oid) = oid {
                        repo.update_ref(name, oid, cancel)?;
                        restored.push(name.trim_start_matches("refs/heads/").to_owned());
                    }
                }
                format!("restored branch {}", restored.join(", "))
            }
            OpKind::BranchCreate => {
                for (name, _) in e.after.iter().flat_map(|a| &a.refs) {
                    repo.delete_ref(name, cancel)?;
                }
                "branch removed".into()
            }
            OpKind::Discard => {
                for f in &e.files {
                    let full = repo.root.join(&f.path);
                    match &f.blob {
                        Some(blob) => {
                            let o = repo.git.run(&GitCommand::read(&repo.root).args(["cat-file", "blob", blob]), cancel)?;
                            if let Some(dir) = full.parent() {
                                std::fs::create_dir_all(dir)?;
                            }
                            std::fs::write(&full, o.stdout)?;
                            set_executable(&full, f.executable);
                        }
                        None => {
                            let _ = std::fs::remove_file(&full);
                        }
                    }
                }
                format!("restored {} file(s)", e.files.len())
            }
            OpKind::StashDrop => {
                let (oid, message) = e.stash.clone().ok_or_else(|| JournalError::NotUndoable("stash id not recorded".into()))?;
                repo.stash_store(&oid, &message, cancel)?;
                "stash restored".into()
            }
            _ => unreachable!("checked by undoable()"),
        };
        if let Some(entry) = self.entry_mut(id) {
            entry.undone = true;
        }
        self.save()?;
        Ok(msg)
    }

    /// Delete backup refs older than `max_age_secs`.
    pub fn expire_backups(repo: &Repo, max_age_secs: u64, cancel: &CancelToken) -> Result<usize, JournalError> {
        let mut n = 0;
        let limit = now().saturating_sub(max_age_secs);
        for (name, _) in repo.list_refs(BACKUP_PREFIX.trim_end_matches('/'), cancel)? {
            let ts: u64 = name.trim_start_matches(BACKUP_PREFIX).split('-').next().and_then(|t| t.parse().ok()).unwrap_or(0);
            if ts < limit {
                repo.delete_ref(&name, cancel)?;
                n += 1;
            }
        }
        Ok(n)
    }
}

fn short(oid: &str) -> &str {
    &oid[..oid.len().min(7)]
}

fn keep_blobs_tree(repo: &Repo, files: &[FileBackup], cancel: &CancelToken) -> Result<String, GitError> {
    let mut input = String::new();
    for (i, f) in files.iter().enumerate() {
        if let Some(b) = &f.blob {
            input.push_str(&format!("100644 blob {b}\tf{i}\n"));
        }
    }
    let o = repo.git.run(&GitCommand::mutating(&repo.root).arg("mktree").stdin(input.into_bytes()), cancel)?;
    let tree = o.stdout_str().trim().to_owned();
    let c = repo.git.run(
        &GitCommand::mutating(&repo.root).args(["commit-tree", &tree, "-m", "git-herder discard backup"]),
        cancel,
    )?;
    Ok(c.stdout_str().trim().to_owned())
}

#[cfg(unix)]
fn is_executable(m: Option<std::fs::Metadata>) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.is_some_and(|m| m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn is_executable(_: Option<std::fs::Metadata>) -> bool {
    false
}
#[cfg(unix)]
fn set_executable(p: &Path, exec: bool) {
    use std::os::unix::fs::PermissionsExt;
    if exec {
        let _ = std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755));
    }
}
#[cfg(not(unix))]
fn set_executable(_: &Path, _: bool) {}
