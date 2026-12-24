//! Small state types of the app: name prompts, the clone dialog, the sidebar filter and
//! banners.
use repo_store::{GroupId, ProjectId};

use super::BulkScope;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PromptKind {
    NewBranch(ProjectId, Option<String>),
    RenameBranch(ProjectId, String),
    NewTag(ProjectId, String),
    NewGroup,
    RenameGroup(GroupId),
    RenameProject(ProjectId),
    AddRemote(ProjectId),
    Worktree(ProjectId, Option<String>),
    /// Rename a tracked file: the current repository-relative path.
    RenameFile(ProjectId, String),
    BulkCheckout(BulkScope),
    SaveView,
    /// Title of a new pull request from this branch.
    CreatePr(ProjectId, String),
    LfsLock(ProjectId),
    Snapshot,
}

pub struct NamePromptState {
    pub kind: PromptKind,
    pub value: String,
    pub second: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct CloneDialog {
    pub url: String,
    pub dest: String,
    pub shallow: bool,
    pub depth: u32,
    pub blobless: bool,
    pub group: Option<GroupId>,
    pub error: Option<String>,
    pub running: bool,
    /// The running clone, stopped when the dialog is closed.
    pub task: Option<git_scheduler::TaskId>,
}

#[derive(Default)]
pub struct SidebarState {
    pub filter: String,
    pub dirty_only: bool,
    pub ahead_only: bool,
    pub behind_only: bool,
    pub group_filter: Option<GroupId>,
    pub active_view: Option<String>,
    pub dragging: Option<ProjectId>,
    pub color_picker: Option<ProjectId>,
    pub selected: Option<ProjectId>,
}

pub struct Banner {
    pub warn: bool,
    pub text: String,
}

impl NamePromptState {
    pub(super) fn clone_state(&self) -> Self {
        Self {
            kind: self.kind.clone(),
            value: self.value.clone(),
            second: self.second.clone(),
            error: None,
        }
    }
}
