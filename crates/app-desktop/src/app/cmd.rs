//! The command enum: every action of the app.
use super::*;

/// Every action, from menus, palette, shortcuts, buttons and context menus.
#[derive(Clone, Debug)]
pub enum Cmd {
    Quit,
    ToggleSidebar,
    ToggleConsole,
    OpenPalette,
    QuickOpen,
    OpenSettings,
    OpenSettingsTab(usize),
    OpenBottomTab(crate::app::BottomTab),
    ShowShortcuts,
    About,
    AddRepository,
    AddPath(PathBuf),
    ScanFolder,
    CloneDialog,
    NewGroup,
    OpenTab(ProjectId),
    CloseTab(ProjectId),
    /// Move a repository tab into its own window / back into the main window.
    DetachTab(ProjectId),
    AttachTab(ProjectId),
    CloseActiveTab,
    NextTab,
    PrevTab,
    OpenDashboard,
    RemoveProject(ProjectId),
    LocateProject(ProjectId),
    Reveal(PathBuf),
    OpenInEditor(PathBuf),
    CopyText(String),
    ToggleFavorite(ProjectId),
    SetColor(ProjectId, [u8; 3]),
    MoveToGroup(ProjectId, Option<GroupId>),
    /// Move the first repository right before the second in the sidebar.
    Reorder(ProjectId, ProjectId),
    RenameGroup(GroupId),
    DeleteGroup(GroupId),
    ToggleGroup(GroupId),
    TrustRepo(ProjectId),
    RenameFilePrompt(ProjectId, String),
    RenameProject(ProjectId),
    Refresh(ProjectId),
    RefreshAll,
    FetchAll,
    PullAllFf,
    CancelBulk,
    /// A bulk action on all repositories or one group.
    Bulk(BulkOp, BulkScope),
    /// Ask for a branch name, then check it out in every repository of the scope.
    BulkCheckoutPrompt(BulkScope),
    BulkRetry,
    /// Bring the last commit's message into the commit box (amend).
    LoadLastMessage(ProjectId),
    LoadReflog(ProjectId),
    /// `git range-diff` of one (`a...b`) or two ranges.
    LoadRangeDiff(ProjectId, Vec<String>),
    /// Run a commit / push the secret scan stopped (the user chose to continue).
    GitSkipScan(ProjectId, GitOp),
    /// Close the secret scan findings without running the operation.
    DismissFindings,
    LoadLfs(ProjectId),
    /// Run the Conflict Radar for a repository.
    LoadRadar(ProjectId),
    /// Workspace: dependency map, snapshots, the workspace at N days ago, release train,
    /// change sets and undoing the last multi-repository action.
    WsDeps,
    WsSnapshot(String),
    WsSnapshotPrompt,
    WsDeleteSnapshot(usize),
    WsRestore(usize),
    /// Compare snapshot `a` with snapshot `b` (`None` = now).
    WsDiff(usize, Option<usize>),
    WsAt(i64),
    WsReleasePlan,
    WsRelease,
    WsSaveChangeSet,
    WsDeleteChangeSet(usize),
    WsChangeSet(usize, CsStep),
    WsUndoLast,
    /// Run the previewed operation / close the preview.
    RunPreviewed,
    DismissPreview,
    /// Simulate an operation explicitly (e.g. an interactive-rebase plan).
    Simulate(ProjectId, GitOp),
    /// Symbols of a file with their history (File view).
    LoadSymbols(ProjectId, String),
    /// Rehearse rebasing the current branch onto a target.
    Rehearse(ProjectId, String),
    /// Ask the AI assistant (checks: enabled, trusted, consented).
    Ai(ProjectId, crate::ai::AiTask),
    /// Answer to the AI consent question for the pending request.
    AiConsent(bool),
    CloseExplanation,
    /// Open / close the per-repository settings window.
    RepoSettings(Option<ProjectId>),
    LoadHooks(ProjectId),
    /// Enable (`true`) or disable a hook.
    ToggleHook(ProjectId, git_core::repo::Hook, bool),
    /// Ask a path, then lock it in LFS.
    LfsLockPrompt(ProjectId),
    /// Browse the tree of a commit: (rev, directory; "" = root).
    BrowseTree(ProjectId, String, String),
    CloseTree(ProjectId),
    /// Open / save a file as it was at a commit: (rev, path).
    OpenFileAt(ProjectId, String, String),
    SaveFileAt(ProjectId, String, String),
    /// Read pull requests and CI status from the forge CLI (gh / glab / tea).
    LoadForge(ProjectId),
    /// Ask a title, then open a pull request from the branch.
    CreatePrPrompt(ProjectId, String),
    CheckoutPr(ProjectId, u64),
    OpenUrl(String),
    /// An informational toast.
    Toast(String),
    /// Highlight one branch's history in the graph (`None` ends the focus).
    FocusBranch(ProjectId, Option<String>),
    /// Saved sidebar views: ask a name for the current filter / apply / delete / clear.
    SaveViewPrompt,
    ApplyView(usize),
    DeleteView(usize),
    ClearSidebarFilter,
    /// Run the bulk push waiting for confirmation (protected branches); `false` drops it.
    BulkConfirm(bool),
    /// Show one view of a repository's activity bar (Changes, Branches, Stashes…).
    ShowView(ProjectId, InspectorTab),
    /// Switch the active repository tab's inspector view (used by `Ctrl+1..7`).
    ActiveView(InspectorTab),
    ShowBulkReport(bool),
    /// Cancel one scheduled or running Git task (kills the process).
    CancelTask(u64),
    Git(ProjectId, GitOp),
    GitConfirmed(ProjectId, GitOp),
    UndoLast(ProjectId),
    RunInTerminal(ProjectId, String),
    NewTerminal(ProjectId),
    RestartTerminal(ProjectId),
    SplitTerminal(ProjectId),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    SetTheme(ThemeId),
    SetLanguage(String),
    ToggleHighContrast,
    ExportDiagnostics,
    ExportSettings,
    ImportSettings,
    CheckUpdates,
    JumpToHead,
    FocusSearch,
    GlobalSearch(crate::engine::SearchSpec),
    /// Load the user's own commits of the last N days (activity timeline).
    LoadActivity(i64),
    SelectCommit(ProjectId, String),
    /// Select a commit and scroll the graph to it (palette, search results).
    GoToCommit(ProjectId, String),
    /// Open a changed file in the Changes tab with its diff.
    ShowFile(ProjectId, DiffKey, String),
    /// Set (or clear) the base commit for commit ↔ commit compare.
    SetCompare(ProjectId, Option<String>),
    Analytics(ProjectId, bool),
    LoadMore(ProjectId),
    ReloadGraph(ProjectId),
    Preview(ProjectId, &'static str),
    BranchPrompt(ProjectId, Option<String>),
    TagPrompt(ProjectId, String),
    RenameBranchPrompt(ProjectId, String),
    RemotePrompt(ProjectId),
    WorktreePrompt(ProjectId, Option<String>),
    OpenWorktree(PathBuf),
    OpenSubmodule(ProjectId, String),
    StartRebasePlan(ProjectId, String),
    LoadConflict(ProjectId, String),
    LoadDiff(ProjectId, DiffKey),
    /// Load both sides of an image file for the visual diff.
    LoadImages(ProjectId, DiffKey, String),
    LoadBlame(ProjectId, String),
    LoadHistory(ProjectId, String),
    DismissBanner(usize),
    /// Run a plugin command: (repository, plugin id, command id, context).
    PluginRun(ProjectId, String, String, plugin_host::Context),
    OpenPlugins,
    /// Turn a plugin on (after the user saw its command and permissions) or off.
    PluginToggle(String, bool),
    PluginsReload,
    OpenPluginsFolder,
    /// The user's answer to an operation a plugin proposed.
    PluginOp(bool),
    ClosePluginMessage,
    /// Ask plugins to decorate commits: (repository, oids, commit lines instead of badges).
    PluginDecorate(ProjectId, Vec<String>, bool),
}

impl Cmd {
    /// Changes a repository (or runs Git porcelain with no built-in equivalent): refused
    /// in read-only mode, shown disabled in the palette.
    pub fn needs_git(&self) -> bool {
        matches!(
            self,
            Cmd::CloneDialog
                | Cmd::FetchAll
                | Cmd::PullAllFf
                | Cmd::Bulk(..)
                | Cmd::BulkCheckoutPrompt(_)
                | Cmd::BulkRetry
                | Cmd::BulkConfirm(true)
                | Cmd::GitSkipScan(..)
                | Cmd::WsSnapshot(_)
                | Cmd::WsSnapshotPrompt
                | Cmd::WsRestore(_)
                | Cmd::WsRelease
                | Cmd::WsChangeSet(..)
                | Cmd::WsUndoLast
                | Cmd::RunPreviewed
                | Cmd::Simulate(..)
                | Cmd::Rehearse(..)
                | Cmd::ToggleHook(..)
                | Cmd::LfsLockPrompt(_)
                | Cmd::CreatePrPrompt(..)
                | Cmd::CheckoutPr(..)
                | Cmd::Git(..)
                | Cmd::GitConfirmed(..)
                | Cmd::UndoLast(_)
                | Cmd::RenameFilePrompt(..)
                | Cmd::BranchPrompt(..)
                | Cmd::TagPrompt(..)
                | Cmd::RenameBranchPrompt(..)
                | Cmd::RemotePrompt(_)
                | Cmd::WorktreePrompt(..)
                | Cmd::StartRebasePlan(..)
                | Cmd::PluginRun(..)
                | Cmd::PluginOp(true)
        )
    }
}
