//! The application: state, command handling and the workbench layout.
mod actions;
mod ai;
mod workspace;
pub use ai::AiState;
pub use workspace::{CsStep, WorkspaceState};
pub mod attention;
mod bulk;
pub use bulk::{BulkOp, BulkRow, BulkScope, BulkState, BulkStatus, PendingBulk};
mod cmd;
mod commands;
mod commands_repo;
pub use cmd::Cmd;
mod history;
mod jobs;
pub mod keys;
mod notify;
mod op_done;
pub mod open;
mod picker;
mod plugins;
mod policy;
pub use picker::PickFor;
mod prompts;
mod types;
pub use types::*;
mod shell;
pub use shell::NativeApp;
mod tabs;
mod tick;

pub use keys::{DEFAULT_SHORTCUTS, command_by_id, default_keymap, keymap_for};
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

/// A destructive operation waiting for confirmation.
pub struct PendingConfirm {
    pub repo: ProjectId,
    pub op: GitOp,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DashboardTab {
    #[default]
    Overview,
    SearchActivity,
    Workspace,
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
    /// Repositories shown in their own window, in the order they were detached.
    pub detached: Vec<ProjectId>,
    /// A detached window to bring forward on the next frame.
    pub focus_detached: Option<ProjectId>,
    pub palette: PaletteState,
    pub quick_open: bool,
    pub sidebar: SidebarState,
    pub confirm: Option<PendingConfirm>,
    pub prompt: Option<NamePromptState>,
    pub clone: Option<CloneDialog>,
    pub picker: picker::Picker,
    pub settings_open: bool,
    pub settings_tab: Option<usize>,
    pub settings_draft: Settings,
    pub about_open: bool,
    pub dashboard_tab: DashboardTab,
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
    pub ai: AiState,
    pub plugins: crate::plugins::PluginsState,
    pub ws: WorkspaceState,
    /// A simulated risky operation waiting for the user: (repository, operation, result).
    pub simulation: Option<(ProjectId, GitOp, crate::ops::sandbox::SimReport)>,
    /// The next risky operation of this repository runs without a preview (just shown).
    pub preview_bypass: Option<ProjectId>,
    /// Why the last preview could not be made.
    pub sim_error: Option<String>,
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
    /// Automatic fetches in flight (by scheduler task id): results are not announced.
    pub(crate) quiet_fetch: std::collections::HashSet<git_scheduler::TaskId>,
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
        let mut banners = Vec::new();
        let (mut store, outcome) = if opts.ephemeral {
            (Store::in_memory(), LoadOutcome::Fresh)
        } else {
            match Store::open(&dir.join("workspace.json")) {
                Ok(x) => x,
                Err(e) => {
                    tracing::error!("store: {e}");
                    banners.push(Banner {
                        warn: true,
                        text: tf("banner.store_failed", &[&e]),
                    });
                    (Store::in_memory(), LoadOutcome::Fresh)
                }
            }
        };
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
        // Sandboxes a crash left behind (simulated operations) are removed.
        crate::ops::sandbox::cleanup_stale(Duration::from_secs(3600));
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
        engine.set_time_limit(store.data.settings.command_timeout_secs);
        engine.builtin_reader = store.data.settings.builtin_reader;
        crate::ui::read_only::set(engine.git.is_none());
        if engine.read_only() {
            if let Some(e) = &engine.git_error {
                tracing::warn!("{}", tf("banner.git_missing", &[e]));
            }
            banners.push(Banner {
                warn: true,
                text: t("banner.read_only").to_owned(),
            });
        } else if let Some(e) = &engine.git_error {
            banners.push(Banner {
                warn: true,
                text: tf("banner.git_missing", &[e]),
            });
        } else if engine.git.is_none() {
            // Forced with GIT_HERDER_READ_ONLY=1 while the built-in reader is off.
            banners.push(Banner {
                warn: true,
                text: tf(
                    "banner.git_missing",
                    &[&format!("{}=1", crate::engine::FORCE_ENV)],
                ),
            });
        }
        let plugins = crate::plugins::PluginsState::new(
            &dir,
            engine.git.clone(),
            engine.trusted.iter().cloned().collect(),
            &store.data.settings.plugin_consents,
        );
        let s = &store.data.settings;
        let theme = ThemeState::from_settings(ctx, &s.theme, s.follow_system_theme, s.reduced_motion);
        ctx.set_zoom_factor(s.ui_scale.clamp(0.5, 3.0));
        let high_contrast = s.high_contrast;
        let keymap = keymap_for(&s.keybindings);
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
            keymap,
            close_guard: CloseGuard::new(),
            close_prompt: false,
            views: HashMap::new(),
            detached: Vec::new(),
            focus_detached: None,
            palette: PaletteState::default(),
            quick_open: false,
            sidebar: SidebarState::default(),
            confirm: None,
            prompt: None,
            clone: None,
            picker: Default::default(),
            settings_open: false,
            settings_tab: None,
            about_open: false,
            dashboard_tab: DashboardTab::Overview,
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
            ai: AiState::default(),
            plugins,
            ws: WorkspaceState::default(),
            simulation: None,
            preview_bypass: None,
            sim_error: None,
            global_search: Default::default(),
            timeline: Default::default(),
            update_available: None,
            config_dir: dir,
            high_contrast,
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
