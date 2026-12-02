//! The application: state, command handling and the workbench layout.
mod actions;
pub mod attention;
mod bulk;
pub use bulk::{BulkOp, BulkRow, BulkScope, BulkState, BulkStatus, PendingBulk};
mod commands;
mod commands_repo;
mod history;
mod jobs;
pub mod keys;
mod notify;
pub mod open;
mod picker;
mod policy;
pub use picker::PickFor;
mod prompts;
mod types;
pub use types::*;
mod shell;
mod tabs;
mod tick;

pub use keys::{DEFAULT_SHORTCUTS, command_by_id, default_keymap};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crisol::app::{CloseGuard, Keymap, ThemeState, WorkbenchApp, show_workbench};
use crisol::components::Toasts;
use crisol::egui::{self, Key, Modifiers};
use crisol::{Icons, PaletteState, ThemeId, eframe};
use crossbeam_channel::Receiver;
use git_core::{FailureKind, PullStrategy};
use git_ops_journal::Journal;
use git_scheduler::Priority;
use repo_store::{AnalyticsCache, GroupId, LoadOutcome, ProjectId, PullPreference, Settings, Store};

use crate::engine::{DiffKey, Engine, Job};
use crate::i18n::{t, tf};
use crate::instance::Remote;
use crate::ops::GitOp;
use crate::state::{InspectorTab, PAGE, RepoView, WORKTREE_ROW};
use crate::ui;
use crate::watcher::{Change, RepoWatcher};

/// Pseudo project id of the cross-repository dashboard tab.
pub const DASHBOARD: ProjectId = u64::MAX;

/// Every action, from menus, palette, shortcuts, buttons and context menus.
#[derive(Clone, Debug)]
pub enum Cmd {
    Quit,
    ToggleSidebar,
    ToggleConsole,
    OpenPalette,
    QuickOpen,
    OpenSettings,
    ShowShortcuts,
    About,
    AddRepository,
    AddPath(PathBuf),
    ScanFolder,
    CloneDialog,
    NewGroup,
    OpenTab(ProjectId),
    CloseTab(ProjectId),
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
    Reorder(ProjectId, usize),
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
    LoadReflog(ProjectId),
    /// Run a commit / push the secret scan stopped (the user chose to continue).
    GitSkipScan(ProjectId, GitOp),
    /// Close the secret scan findings without running the operation.
    DismissFindings,
    LoadLfs(ProjectId),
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
}

/// A destructive operation waiting for confirmation.
pub struct PendingConfirm {
    pub repo: ProjectId,
    pub op: GitOp,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BottomTab {
    #[default]
    Terminal,
    Output,
    Operations,
}

pub struct App {
    pub store: Store,
    pub engine: Engine,
    pub watcher: RepoWatcher,
    pub remote_rx: Option<Receiver<Remote>>,
    pub theme: ThemeState,
    pub icons: Icons,
    pub toasts: Toasts,
    pub keymap: Keymap<Cmd>,
    pub close_guard: CloseGuard,
    pub close_prompt: bool,
    pub views: HashMap<ProjectId, RepoView>,
    pub palette: PaletteState,
    pub quick_open: bool,
    pub sidebar: SidebarState,
    pub confirm: Option<PendingConfirm>,
    pub prompt: Option<NamePromptState>,
    pub clone: Option<CloneDialog>,
    pub picker: picker::Picker,
    pub settings_open: bool,
    pub settings_draft: Settings,
    pub shortcuts_open: bool,
    pub about_open: bool,
    pub bottom_tab: BottomTab,
    pub console: ui::console::ConsoleState,
    pub output_filter: ui::console::OutputFilter,
    pub banners: Vec<Banner>,
    pub bulk: Option<BulkState>,
    /// The last finished bulk action, and whether its report window is open.
    pub bulk_report: Option<BulkState>,
    pub bulk_report_open: bool,
    pub bulk_confirm: Option<PendingBulk>,
    /// File waiting for the save dialog: (repository, rev, path).
    pub pending_save: Option<(ProjectId, String, String)>,
    /// Secret scan findings stopping an operation: (repository, operation, findings).
    pub findings: Option<(ProjectId, GitOp, Vec<crate::ops::secrets::Finding>)>,
    /// The next commit / push of this repository skips the scan (user continued).
    pub scan_bypass: Option<ProjectId>,
    /// Repository whose settings window is open.
    pub repo_settings: Option<ProjectId>,
    pub global_search: ui::dashboard::SearchState,
    pub timeline: ui::timeline::TimelineState,
    pub update_available: Option<String>,
    pub config_dir: PathBuf,
    pub high_contrast: bool,
    /// Whether the window has keyboard focus (OS notifications only when it does not).
    pub window_focused: bool,
    pub search_focus: bool,
    last_poll: Instant,
    last_auto_fetch: Instant,
    startup_fetch_done: bool,
    /// Repositories with an automatic fetch in flight: its result is not announced.
    pub(crate) quiet_fetch: std::collections::HashSet<ProjectId>,
    last_save: Instant,
    started: Instant,
    pub frame_times: std::collections::VecDeque<f32>,
}

/// Tests: a fixed "now" (seconds since the epoch) so relative dates render the same on
/// every run. 0 = the real clock.
static FROZEN_NOW: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Tests: pin [`now_secs`] to `secs` (0 restores the real clock).
pub fn freeze_clock(secs: i64) {
    FROZEN_NOW.store(secs, std::sync::atomic::Ordering::Relaxed);
}

/// Tests: (Git Herder, Git) versions shown in the UI instead of the real ones, so
/// screenshots depend neither on the release nor on the machine's Git.
static SHOWN_VERSIONS: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();

/// Tests: show `app` / `git` wherever the UI names the Git Herder / Git version, and a
/// fixed command duration.
pub fn freeze_versions(app: &str, git: &str) {
    let _ = SHOWN_VERSIONS.set((app.to_owned(), git.to_owned()));
}

/// The Git Herder version as the UI shows it.
pub fn app_version_label() -> String {
    SHOWN_VERSIONS
        .get()
        .map_or_else(|| env!("CARGO_PKG_VERSION").to_owned(), |v| v.0.clone())
}

/// A command duration as the UI shows it (a fixed value while versions are frozen:
/// timings differ on every run).
pub fn duration_label(d: std::time::Duration) -> String {
    if SHOWN_VERSIONS.get().is_some() {
        return "1 ms".to_owned();
    }
    format!("{} ms", d.as_millis())
}

/// The Git version as the UI shows it.
pub fn git_version_label(git: &git_core::Git) -> String {
    SHOWN_VERSIONS
        .get()
        .map_or_else(|| git.binary().version.to_string(), |v| v.1.clone())
}

pub fn now_secs() -> i64 {
    let frozen = FROZEN_NOW.load(std::sync::atomic::Ordering::Relaxed);
    if frozen != 0 {
        return frozen;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Startup options (CLI / tests).
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub config_dir: PathBuf,
    pub open: Option<PathBuf>,
    pub remote_rx: Option<Receiver<Remote>>,
    /// Tests: in-memory store, no watcher side effects.
    pub ephemeral: bool,
}

impl App {
    pub fn new(ctx: &egui::Context, opts: Options) -> Self {
        let dir = opts.config_dir.clone();
        let (mut store, outcome) = if opts.ephemeral {
            (Store::in_memory(), LoadOutcome::Fresh)
        } else {
            match Store::open(&dir.join("workspace.json")) {
                Ok(x) => x,
                Err(e) => {
                    tracing::error!("store: {e}");
                    (Store::in_memory(), LoadOutcome::Fresh)
                }
            }
        };
        let mut banners = Vec::new();
        match &outcome {
            LoadOutcome::Recovered {
                corrupt_copy,
                from_backup,
            } => banners.push(Banner {
                warn: true,
                text: tf(
                    "banner.recovered",
                    &[
                        &corrupt_copy.display(),
                        &if *from_backup {
                            t("banner.from_backup")
                        } else {
                            t("banner.defaults")
                        },
                    ],
                ),
            }),
            LoadOutcome::Migrated { from } => tracing::info!("workspace migrated from schema {from}"),
            _ => {}
        }
        let crashed = store.data.session.running;
        if crashed {
            banners.push(Banner {
                warn: true,
                text: t("banner.crashed").to_owned(),
            });
        }
        store.data.session.running = !opts.ephemeral;
        if opts.ephemeral {
            // Tests and the smoke test never touch the network on their own.
            store.data.settings.fetch_on_start = false;
        }
        let _ = store.save();
        crate::i18n::set_language(&store.data.settings.language);
        let journal = if opts.ephemeral {
            Journal::in_memory()
        } else {
            Journal::open(&dir.join("journal.json")).unwrap_or_else(|_| Journal::in_memory())
        };
        let cache = if opts.ephemeral {
            AnalyticsCache::in_memory().ok()
        } else {
            AnalyticsCache::open(&dir.join("analytics.sqlite")).ok()
        };
        let mut engine = Engine::new(journal, cache, store.data.settings.max_in_flight);
        engine.analytics_max_commits = store.data.settings.analytics_max_commits;
        // Empty hooks folder for untrusted repositories, owned by this user.
        engine.no_hooks_dir = dir.join("no-hooks");
        let _ = std::fs::create_dir_all(&engine.no_hooks_dir);
        engine.trusted = store
            .data
            .projects
            .iter()
            .filter(|p| p.overrides.trusted)
            .map(|p| p.path.clone())
            .collect();
        if let Some(e) = &engine.git_error {
            banners.push(Banner {
                warn: true,
                text: tf("banner.git_missing", &[e]),
            });
        }
        let s = &store.data.settings;
        let theme = ThemeState::from_settings(ctx, &s.theme, s.follow_system_theme, s.reduced_motion);
        ctx.set_zoom_factor(s.ui_scale.clamp(0.5, 3.0));
        let mut app = Self {
            watcher: RepoWatcher::new(Duration::from_millis(store.data.settings.watcher_debounce_ms)),
            settings_draft: store.data.settings.clone(),
            store,
            engine,
            remote_rx: opts.remote_rx,
            theme,
            icons: {
                let mut icons = Icons::new();
                icons.register("logo", crate::LOGO_SVG);
                icons
            },
            toasts: Toasts::default(),
            keymap: default_keymap(),
            close_guard: CloseGuard::new(),
            close_prompt: false,
            views: HashMap::new(),
            palette: PaletteState::default(),
            quick_open: false,
            sidebar: SidebarState::default(),
            confirm: None,
            prompt: None,
            clone: None,
            picker: Default::default(),
            settings_open: false,
            shortcuts_open: false,
            about_open: false,
            bottom_tab: BottomTab::Terminal,
            console: Default::default(),
            output_filter: Default::default(),
            banners,
            bulk: None,
            bulk_report: None,
            bulk_report_open: false,
            bulk_confirm: None,
            pending_save: None,
            findings: None,
            scan_bypass: None,
            repo_settings: None,
            global_search: Default::default(),
            timeline: Default::default(),
            update_available: None,
            config_dir: dir,
            high_contrast: false,
            window_focused: true,
            search_focus: false,
            last_poll: Instant::now(),
            last_auto_fetch: Instant::now(),
            startup_fetch_done: false,
            quiet_fetch: Default::default(),
            last_save: Instant::now(),
            started: Instant::now(),
            frame_times: Default::default(),
        };
        app.apply_keybinding_overrides();
        // Inventory scan: active tab first (P1), then the rest one by one (P2).
        let active = app.store.data.session.active_tab;
        let ids: Vec<ProjectId> = app.store.data.sorted_ids();
        for id in ids {
            let prio = if Some(id) == active {
                Priority::P1
            } else {
                Priority::P2
            };
            app.refresh(id, prio, false);
            if !opts.ephemeral
                && let Some(p) = app.store.project(id)
            {
                let path = p.path.clone();
                app.watcher.watch(id, &path);
            }
        }
        if let Some(id) = active {
            app.activate(id);
        }
        if let Some(p) = opts.open {
            app.handle(ctx, Cmd::AddPath(p));
        }
        if app.store.data.settings.update_check {
            app.engine.check_update(env!("CARGO_PKG_VERSION"));
        }
        for id in app.store.missing() {
            app.view(id).missing = true;
        }
        app
    }
}
