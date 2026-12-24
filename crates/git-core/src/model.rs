//! Domain models shared by every crate.
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A Git operation that is paused waiting for the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum InProgressOp {
    Merge,
    Rebase,
    RebaseInteractive,
    Am,
    CherryPick,
    Revert,
    Bisect,
}

impl InProgressOp {
    pub fn label(self) -> &'static str {
        match self {
            InProgressOp::Merge => "MERGING",
            InProgressOp::Rebase | InProgressOp::RebaseInteractive => "REBASING",
            InProgressOp::Am => "AM",
            InProgressOp::CherryPick => "CHERRY-PICKING",
            InProgressOp::Revert => "REVERTING",
            InProgressOp::Bisect => "BISECTING",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntryKind {
    Ordinary,
    Renamed,
    Copied,
    Unmerged,
    Untracked,
    Ignored,
}

/// One path in `git status`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub orig_path: Option<String>,
    /// Index (staged) status letter, `.` when unchanged.
    pub index: char,
    /// Working-tree (unstaged) status letter, `.` when unchanged.
    pub worktree: char,
    pub kind: EntryKind,
    pub is_submodule: bool,
}

impl FileEntry {
    pub fn is_staged(&self) -> bool {
        matches!(
            self.kind,
            EntryKind::Ordinary | EntryKind::Renamed | EntryKind::Copied
        ) && self.index != '.'
    }
    pub fn is_unstaged(&self) -> bool {
        matches!(
            self.kind,
            EntryKind::Ordinary | EntryKind::Renamed | EntryKind::Copied
        ) && self.worktree != '.'
    }
    pub fn is_untracked(&self) -> bool {
        self.kind == EntryKind::Untracked
    }
    pub fn is_conflicted(&self) -> bool {
        self.kind == EntryKind::Unmerged
    }
}

/// Snapshot of a repository's working state (from porcelain v2).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoStatus {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    pub head_oid: Option<String>,
    pub detached: bool,
    /// No commits yet.
    pub unborn: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub stash_count: u32,
    pub entries: Vec<FileEntry>,
    pub operation: Option<InProgressOp>,
}

impl RepoStatus {
    pub fn staged(&self) -> usize {
        self.entries.iter().filter(|e| e.is_staged()).count()
    }
    pub fn unstaged(&self) -> usize {
        self.entries.iter().filter(|e| e.is_unstaged()).count()
    }
    pub fn untracked(&self) -> usize {
        self.entries.iter().filter(|e| e.is_untracked()).count()
    }
    pub fn conflicted(&self) -> usize {
        self.entries.iter().filter(|e| e.is_conflicted()).count()
    }
    pub fn is_dirty(&self) -> bool {
        self.entries.iter().any(|e| e.kind != EntryKind::Ignored)
    }
}

/// A commit as read by the graph/log loader.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub oid: String,
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer_name: String,
    pub committer_time: i64,
    pub summary: String,
    pub refs: Vec<RefLabel>,
}

impl Commit {
    pub fn short(&self) -> &str {
        &self.oid[..self.oid.len().min(7)]
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RefLabel {
    Head,
    /// `HEAD -> branch`: the checked-out branch.
    HeadBranch(String),
    Local(String),
    Remote(String),
    Tag(String),
    Stash,
    Other(String),
}

impl RefLabel {
    pub fn name(&self) -> &str {
        match self {
            RefLabel::Head => "HEAD",
            RefLabel::Stash => "stash",
            RefLabel::HeadBranch(n)
            | RefLabel::Local(n)
            | RefLabel::Remote(n)
            | RefLabel::Tag(n)
            | RefLabel::Other(n) => n,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub name: String,
    pub full_ref: String,
    pub oid: String,
    pub is_remote: bool,
    pub is_head: bool,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub upstream_gone: bool,
    pub committer_time: i64,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tag {
    pub name: String,
    pub oid: String,
    pub annotated: bool,
    pub subject: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stash {
    pub index: usize,
    pub refname: String,
    pub oid: String,
    pub time: i64,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    pub name: String,
    pub fetch_url: String,
    pub push_url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worktree {
    pub path: PathBuf,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub bare: bool,
    pub detached: bool,
    pub locked: bool,
    pub prunable: bool,
    pub is_main: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubmoduleState {
    UpToDate,
    NotInitialized,
    OutOfSync,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Submodule {
    pub path: String,
    pub oid: String,
    pub state: SubmoduleState,
    pub describe: Option<String>,
}

/// Signing configuration read from the user's Git config.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SigningInfo {
    pub enabled: bool,
    /// `openpgp`, `ssh` or `x509`.
    pub format: String,
    pub key: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResetMode {
    Soft,
    Mixed,
    Hard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MergeMode {
    FastForwardOnly,
    Default,
    NoFastForward,
    Squash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PullStrategy {
    /// Whatever `pull.rebase` / `pull.ff` say.
    Configured,
    FastForwardOnly,
    Merge,
    Rebase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RebaseAction {
    Pick,
    Reword,
    Edit,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    pub fn keyword(self) -> &'static str {
        match self {
            RebaseAction::Pick => "pick",
            RebaseAction::Reword => "reword",
            RebaseAction::Edit => "edit",
            RebaseAction::Squash => "squash",
            RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RebaseTodoItem {
    pub action: RebaseAction,
    pub oid: String,
    pub summary: String,
    /// New commit message (used by [`RebaseAction::Reword`]).
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BisectMark {
    Good,
    Bad,
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConflictSide {
    Ours,
    Theirs,
}
