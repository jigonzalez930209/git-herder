//! The application: state, command handling and the workbench layout.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crisol::app::{CloseGuard, Keymap, ThemeState, WorkbenchApp, show_workbench};
use crisol::components::Toasts;
use crisol::egui::{self, Key, Modifiers};
use crisol::{Icons, PaletteState, ThemeId, eframe};
use crossbeam_channel::Receiver;
use git_core::{FailureKind, InProgressOp, MergeMode, PullStrategy, ResetMode};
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
    RenameProject(ProjectId),
    Refresh(ProjectId),
    RefreshAll,
    FetchAll,
    PullAllFf,
    CancelBulk,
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
    GlobalSearch(String),
    SelectCommit(ProjectId, String),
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BottomTab {
    #[default]
    Terminal,
    Output,
    Operations,
}

#[derive(Default)]
pub struct SidebarState {
    pub filter: String,
    pub dirty_only: bool,
    pub ahead_only: bool,
    pub behind_only: bool,
    pub group_filter: Option<GroupId>,
    pub dragging: Option<ProjectId>,
    pub color_picker: Option<ProjectId>,
    pub selected: Option<ProjectId>,
}

pub struct Banner {
    pub warn: bool,
    pub text: String,
}

#[derive(Default)]
pub struct BulkState {
    pub label: String,
    pub total: usize,
    pub done: usize,
    pub failed: Vec<String>,
    pub tasks: Vec<u64>,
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
    pub settings_open: bool,
    pub settings_draft: Settings,
    pub shortcuts_open: bool,
    pub about_open: bool,
    pub bottom_tab: BottomTab,
    pub console: ui::console::ConsoleState,
    pub output_filter: ui::console::OutputFilter,
    pub banners: Vec<Banner>,
    pub bulk: Option<BulkState>,
    pub global_search: ui::dashboard::SearchState,
    pub update_available: Option<String>,
    pub config_dir: PathBuf,
    pub high_contrast: bool,
    pub search_focus: bool,
    last_poll: Instant,
    last_auto_fetch: Instant,
    last_save: Instant,
    started: Instant,
    pub frame_times: std::collections::VecDeque<f32>,
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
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
            LoadOutcome::Recovered { corrupt_copy, from_backup } => banners.push(Banner {
                warn: true,
                text: tf("banner.recovered", &[&corrupt_copy.display(), &if *from_backup { t("banner.from_backup") } else { t("banner.defaults") }]),
            }),
            LoadOutcome::Migrated { from } => tracing::info!("workspace migrated from schema {from}"),
            _ => {}
        }
        let crashed = store.data.session.running;
        if crashed {
            banners.push(Banner { warn: true, text: t("banner.crashed").to_owned() });
        }
        store.data.session.running = !opts.ephemeral;
        let _ = store.save();
        crate::i18n::set_language(&store.data.settings.language);
        let journal = if opts.ephemeral { Journal::in_memory() } else { Journal::open(&dir.join("journal.json")).unwrap_or_else(|_| Journal::in_memory()) };
        let cache = if opts.ephemeral { AnalyticsCache::in_memory().ok() } else { AnalyticsCache::open(&dir.join("analytics.sqlite")).ok() };
        let mut engine = Engine::new(journal, cache, store.data.settings.max_in_flight);
        engine.analytics_max_commits = store.data.settings.analytics_max_commits;
        if let Some(e) = &engine.git_error {
            banners.push(Banner { warn: true, text: tf("banner.git_missing", &[e]) });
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
            icons: Icons::new(),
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
            settings_open: false,
            shortcuts_open: false,
            about_open: false,
            bottom_tab: BottomTab::Terminal,
            console: Default::default(),
            output_filter: Default::default(),
            banners,
            bulk: None,
            global_search: Default::default(),
            update_available: None,
            config_dir: dir,
            high_contrast: false,
            search_focus: false,
            last_poll: Instant::now(),
            last_auto_fetch: Instant::now(),
            last_save: Instant::now(),
            started: Instant::now(),
            frame_times: Default::default(),
        };
        app.apply_keybinding_overrides();
        // Inventory scan: active tab first (P1), then the rest one by one (P2).
        let active = app.store.data.session.active_tab;
        let ids: Vec<ProjectId> = app.store.data.sorted_ids();
        for id in ids {
            let prio = if Some(id) == active { Priority::P1 } else { Priority::P2 };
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

    pub fn view(&mut self, id: ProjectId) -> &mut RepoView {
        self.views.entry(id).or_insert_with(RepoView::new)
    }

    pub fn active(&self) -> Option<ProjectId> {
        self.store.data.session.active_tab
    }

    fn path_of(&self, id: ProjectId) -> Option<PathBuf> {
        self.store.project(id).map(|p| p.path.clone())
    }

    /// Queue status (+ refs) refresh for a repo.
    pub fn refresh(&mut self, id: ProjectId, prio: Priority, full: bool) {
        let Some(path) = self.path_of(id) else { return };
        if !path.exists() {
            self.view(id).missing = true;
            return;
        }
        self.view(id).missing = false;
        self.engine.refresh_status(id, &path, prio);
        if full || prio <= Priority::P1 || self.views.get(&id).is_none_or(|v| v.info.is_none()) {
            self.engine.refresh_info(id, &path, prio);
        }
    }

    pub fn reload_graph(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        v.reset_log();
        v.log_loading = true;
        let (q, generation) = (v.log_query(0), v.log_generation);
        self.engine.load_log(id, &path, q, generation, Priority::P1);
    }

    fn load_more(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        if v.log_loading || v.log_done {
            return;
        }
        v.log_loading = true;
        let (q, generation) = (v.log_query(v.commits.len()), v.log_generation);
        self.engine.load_log(id, &path, q, generation, Priority::P1);
    }

    /// Focus or open a project's tab.
    pub fn activate(&mut self, id: ProjectId) {
        let s = &mut self.store.data.session;
        if !s.open_tabs.contains(&id) {
            s.open_tabs.push(id);
        }
        s.active_tab = Some(id);
        self.store.mark_dirty();
        if id == DASHBOARD {
            return;
        }
        let prefs = self.store.data.session.graph_prefs(id);
        let needs_graph = self.view(id).commits.is_empty();
        self.view(id).prefs = prefs;
        self.refresh(id, Priority::P1, true);
        if needs_graph {
            self.reload_graph(id);
        }
        if let Some(p) = self.store.project_mut(id) {
            p.last_opened = Some(now_secs() as u64);
        }
        let analytics = self.store.data.settings.analytics_enabled && !self.store.project(id).is_some_and(|p| p.overrides.analytics_excluded);
        if analytics && self.views.get(&id).is_some_and(|v| v.analytics.is_none() && !v.analytics_loading) {
            self.request_analytics(id, false);
        }
        self.console.on_activate(id);
    }

    fn request_analytics(&mut self, id: ProjectId, force: bool) {
        let Some(path) = self.path_of(id) else { return };
        self.view(id).analytics_loading = true;
        self.engine.analytics(id, &path, force, true, now_secs());
    }

    fn close_tab(&mut self, id: ProjectId) {
        let s = &mut self.store.data.session;
        let Some(pos) = s.open_tabs.iter().position(|t| *t == id) else { return };
        s.open_tabs.remove(pos);
        if s.active_tab == Some(id) {
            s.active_tab = s.open_tabs.get(pos.min(s.open_tabs.len().saturating_sub(1))).copied();
        }
        // Release heavy buffers of closed tabs (diffs, graph pages); keep the sidebar status.
        if let Some(v) = self.views.get_mut(&id) {
            v.diff = None;
            v.details_files.clear();
            v.blame = None;
            v.history = None;
            v.reset_log();
        }
        self.console.close_project(id);
        self.store.mark_dirty();
        if let Some(a) = self.store.data.session.active_tab {
            self.activate(a);
        }
    }

    fn cycle_tab(&mut self, delta: isize) {
        let tabs = self.store.data.session.open_tabs.clone();
        if tabs.is_empty() {
            return;
        }
        let cur = self.active().and_then(|a| tabs.iter().position(|t| *t == a)).unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(tabs.len() as isize) as usize;
        self.activate(tabs[next]);
    }

    pub fn toast_err(&mut self, msg: impl Into<String>) {
        self.toasts.error(msg.into());
    }

    fn apply_keybinding_overrides(&mut self) {
        for (cmd, chord) in self.store.data.settings.keybindings.clone() {
            if let (Some((m, k)), Some(c)) = (ui::dialogs::parse_chord(&chord), command_by_id(&cmd)) {
                self.keymap.insert(m, k, c);
            }
        }
    }

    // ------------------------------------------------------------------ commands

    pub fn handle(&mut self, ctx: &egui::Context, cmd: Cmd) {
        match cmd {
            Cmd::Quit => crisol::apply_window_action(ctx, crisol::WindowAction::Close),
            Cmd::ToggleSidebar => {
                let s = &mut self.store.data.session;
                s.sidebar_visible = !s.sidebar_visible;
                self.store.mark_dirty();
            }
            Cmd::ToggleConsole => {
                let s = &mut self.store.data.session;
                s.bottom_panel_open = !s.bottom_panel_open;
                self.store.mark_dirty();
            }
            Cmd::OpenPalette => {
                self.quick_open = false;
                self.palette.open();
                self.palette.query = ">".into();
            }
            Cmd::QuickOpen => {
                self.quick_open = true;
                self.palette.open();
            }
            Cmd::OpenSettings => {
                self.settings_draft = self.store.data.settings.clone();
                self.settings_open = true;
            }
            Cmd::ShowShortcuts => self.shortcuts_open = true,
            Cmd::About => self.about_open = true,
            Cmd::AddRepository => {
                if let Some(dir) = rfd::FileDialog::new().set_title(t("dialog.pick_repo")).pick_folder() {
                    self.handle(ctx, Cmd::AddPath(dir));
                }
            }
            Cmd::AddPath(p) => self.add_path(&p),
            Cmd::ScanFolder => {
                if let Some(dir) = rfd::FileDialog::new().set_title(t("dialog.pick_root")).pick_folder() {
                    self.engine.scan_root(dir);
                    self.toasts.info(t("toast.scanning"));
                }
            }
            Cmd::CloneDialog => self.clone = Some(CloneDialog { depth: 1, ..Default::default() }),
            Cmd::NewGroup => self.prompt = Some(NamePromptState { kind: PromptKind::NewGroup, value: String::new(), second: String::new(), error: None }),
            Cmd::OpenTab(id) => self.activate(id),
            Cmd::CloseTab(id) => self.close_tab(id),
            Cmd::CloseActiveTab => {
                if let Some(a) = self.active() {
                    self.close_tab(a);
                }
            }
            Cmd::NextTab => self.cycle_tab(1),
            Cmd::PrevTab => self.cycle_tab(-1),
            Cmd::OpenDashboard => self.activate(DASHBOARD),
            Cmd::RemoveProject(id) => {
                self.close_tab(id);
                self.watcher.unwatch(id);
                self.views.remove(&id);
                if let Some(c) = &self.engine.cache {
                    let _ = c.lock().forget_repo(id);
                }
                let _ = self.store.remove_project(id);
                self.engine.sched.cancel_where(|r, _, _| r == Some(id));
            }
            Cmd::LocateProject(id) => {
                if let Some(dir) = rfd::FileDialog::new().set_title(t("dialog.locate")).pick_folder() {
                    match self.store.relocate(id, &dir) {
                        Ok(()) => {
                            self.watcher.unwatch(id);
                            self.watcher.watch(id, &dir);
                            self.view(id).missing = false;
                            self.refresh(id, Priority::P0, true);
                            self.reload_graph(id);
                        }
                        Err(e) => self.toast_err(e.to_string()),
                    }
                }
            }
            Cmd::Reveal(p) => {
                if let Err(e) = open::that_detached(&p) {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::OpenInEditor(p) => {
                let editor = self.store.data.settings.editor.clone().filter(|e| !e.trim().is_empty());
                let r = match editor {
                    Some(ed) => {
                        let mut parts = ed.split_whitespace();
                        let prog = parts.next().unwrap_or_default().to_owned();
                        std::process::Command::new(prog).args(parts).arg(&p).spawn().map(drop)
                    }
                    None => open::that_detached(&p),
                };
                if let Err(e) = r {
                    self.toast_err(e.to_string());
                }
            }
            Cmd::CopyText(s) => {
                ctx.copy_text(s);
                self.toasts.info(t("toast.copied"));
            }
            Cmd::ToggleFavorite(id) => {
                let _ = self.store.toggle_favorite(id);
            }
            Cmd::SetColor(id, c) => {
                let _ = self.store.set_color(id, c);
            }
            Cmd::MoveToGroup(id, g) => {
                let _ = self.store.move_to_group(id, g);
            }
            Cmd::Reorder(id, to) => {
                let _ = self.store.reorder(id, to);
            }
            Cmd::RenameGroup(g) => {
                let name = self.store.data.groups.iter().find(|x| x.id == g).map(|x| x.name.clone()).unwrap_or_default();
                self.prompt = Some(NamePromptState { kind: PromptKind::RenameGroup(g), value: name, second: String::new(), error: None });
            }
            Cmd::DeleteGroup(g) => {
                let _ = self.store.delete_group(g);
            }
            Cmd::ToggleGroup(g) => self.store.toggle_group_collapsed(g),
            Cmd::TrustRepo(id) => {
                if let Some(p) = self.store.project_mut(id) {
                    p.overrides.trusted = true;
                }
            }
            Cmd::RenameProject(id) => {
                let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
                self.prompt = Some(NamePromptState { kind: PromptKind::RenameProject(id), value: name, second: String::new(), error: None });
            }
            Cmd::Refresh(id) => {
                self.refresh(id, Priority::P0, true);
                self.reload_graph(id);
            }
            Cmd::RefreshAll => {
                for id in self.store.data.sorted_ids() {
                    self.refresh(id, Priority::P2, true);
                }
            }
            Cmd::FetchAll => self.bulk(GitOp::Fetch { remote: None, prune: false }, t("bulk.fetch")),
            Cmd::PullAllFf => self.bulk(GitOp::Pull(PullStrategy::FastForwardOnly), t("bulk.pull")),
            Cmd::CancelBulk => {
                if let Some(b) = self.bulk.take() {
                    for id in b.tasks {
                        self.engine.sched.cancel(id);
                    }
                    self.toasts.info(t("toast.bulk_cancelled"));
                }
            }
            Cmd::Git(id, op) => self.request_op(id, op),
            Cmd::GitConfirmed(id, op) => self.run_op(id, op),
            Cmd::UndoLast(id) => {
                let Some(path) = self.path_of(id) else { return };
                let last = self.engine.journal.lock().last_undoable(&path).map(|e| (e.id, e.label.clone()));
                match last {
                    Some((eid, label)) => self.confirm = Some(PendingConfirm {
                        repo: id,
                        op: GitOp::Undo(eid),
                        title: t("confirm.undo_title").to_owned(),
                        message: tf("confirm.undo_message", &[&label]),
                    }),
                    None => {
                        self.toasts.info(t("toast.nothing_to_undo"));
                    }
                }
            }
            Cmd::RunInTerminal(id, command) => {
                self.store.data.session.bottom_panel_open = true;
                self.bottom_tab = BottomTab::Terminal;
                if let Some(path) = self.path_of(id) {
                    let shell = self.store.data.settings.shell.clone();
                    let scroll = self.store.data.settings.scrollback_lines;
                    if let Err(e) = self.console.run_command(id, &path, shell.as_deref(), scroll, &command) {
                        self.toast_err(e);
                    }
                }
            }
            Cmd::NewTerminal(id) | Cmd::SplitTerminal(id) | Cmd::RestartTerminal(id) => {
                let Some(path) = self.path_of(id) else { return };
                let shell = self.store.data.settings.shell.clone();
                let scroll = self.store.data.settings.scrollback_lines;
                let r = match cmd {
                    Cmd::NewTerminal(_) => self.console.new_terminal(id, &path, shell.as_deref(), scroll),
                    Cmd::SplitTerminal(_) => self.console.split(id, &path, shell.as_deref(), scroll),
                    _ => self.console.restart(id, &path, shell.as_deref(), scroll),
                };
                if let Err(e) = r {
                    self.toast_err(e);
                }
            }
            Cmd::ZoomIn | Cmd::ZoomOut | Cmd::ZoomReset => {
                let z = match cmd {
                    Cmd::ZoomIn => (ctx.zoom_factor() + 0.1).min(3.0),
                    Cmd::ZoomOut => (ctx.zoom_factor() - 0.1).max(0.5),
                    _ => 1.0,
                };
                ctx.set_zoom_factor(z);
                self.store.data.settings.ui_scale = z;
                self.store.mark_dirty();
            }
            Cmd::SetTheme(id) => {
                self.theme.set_follow_system(ctx, false);
                self.theme.set_requested(ctx, id);
                self.store.data.settings.theme = id.as_setting().to_owned();
                self.store.data.settings.follow_system_theme = false;
                self.store.mark_dirty();
            }
            Cmd::SetLanguage(l) => {
                crate::i18n::set_language(&l);
                self.store.data.settings.language = l;
                self.store.mark_dirty();
            }
            Cmd::ToggleHighContrast => self.high_contrast = !self.high_contrast,
            Cmd::ExportDiagnostics => {
                if let Some(dest) = rfd::FileDialog::new().set_file_name("git-herder-diagnostics.txt").save_file() {
                    let extra = format!(
                        "git: {}\nrepos: {}\nscheduler: {:?}\n",
                        self.engine.git.as_ref().map(|g| g.binary().version.to_string()).unwrap_or_else(|| "missing".into()),
                        self.store.data.projects.len(),
                        self.engine.sched.snapshot().stats
                    );
                    match crate::diagnostics::export_diagnostics(&self.config_dir, &dest, &extra) {
                        Ok(()) => {
                            self.toasts.success(t("toast.diagnostics_saved"));
                        }
                        Err(e) => self.toast_err(e.to_string()),
                    }
                }
            }
            Cmd::ExportSettings => {
                if let Some(dest) = rfd::FileDialog::new().set_file_name("git-herder-settings.json").save_file() {
                    let r = serde_json::to_vec_pretty(&self.store.data.settings).map_err(|e| e.to_string()).and_then(|b| std::fs::write(dest, b).map_err(|e| e.to_string()));
                    if let Err(e) = r {
                        self.toast_err(e);
                    }
                }
            }
            Cmd::ImportSettings => {
                if let Some(src) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match std::fs::read_to_string(src).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Settings>(&s).map_err(|e| e.to_string())) {
                        Ok(s) => {
                            self.apply_settings(ctx, s);
                            self.toasts.success(t("toast.settings_imported"));
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            }
            Cmd::CheckUpdates => self.engine.check_update(env!("CARGO_PKG_VERSION")),
            Cmd::JumpToHead => {
                if let Some(id) = self.active()
                    && id != DASHBOARD
                {
                    let v = self.view(id);
                    if let Some(row) = v.head_row() {
                        v.scroll_to_row = Some(row);
                        v.selected = v.rows.get(row).map(|r| r.id.clone());
                    }
                }
            }
            Cmd::FocusSearch => self.search_focus = true,
            Cmd::GlobalSearch(q) => {
                let repos: Vec<(ProjectId, PathBuf)> = self.store.data.projects.iter().map(|p| (p.id, p.path.clone())).collect();
                self.global_search.running = true;
                self.engine.global_search(q, repos);
            }
            Cmd::SelectCommit(id, oid) => self.select_commit(id, oid),
            Cmd::Analytics(id, force) => self.request_analytics(id, force),
            Cmd::LoadMore(id) => self.load_more(id),
            Cmd::ReloadGraph(id) => {
                let prefs = self.view(id).prefs.clone();
                self.store.data.session.set_graph_prefs(id, prefs);
                self.store.mark_dirty();
                self.reload_graph(id);
            }
            Cmd::Preview(id, what) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.preview(id, &path, what);
                }
            }
            Cmd::BranchPrompt(id, start) => {
                self.prompt = Some(NamePromptState { kind: PromptKind::NewBranch(id, start), value: String::new(), second: String::new(), error: None })
            }
            Cmd::TagPrompt(id, rev) => {
                self.prompt = Some(NamePromptState { kind: PromptKind::NewTag(id, rev), value: String::new(), second: String::new(), error: None })
            }
            Cmd::RenameBranchPrompt(id, old) => {
                self.prompt = Some(NamePromptState { kind: PromptKind::RenameBranch(id, old.clone()), value: old, second: String::new(), error: None })
            }
            Cmd::RemotePrompt(id) => {
                self.prompt = Some(NamePromptState { kind: PromptKind::AddRemote(id), value: "origin".into(), second: String::new(), error: None })
            }
            Cmd::WorktreePrompt(id, branch) => {
                let base = self.path_of(id).and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
                let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
                let suffix = branch.clone().unwrap_or_else(|| "worktree".into()).replace('/', "-");
                self.prompt = Some(NamePromptState {
                    kind: PromptKind::Worktree(id, branch),
                    value: base.join(format!("{name}-{suffix}")).display().to_string(),
                    second: String::new(),
                    error: None,
                })
            }
            Cmd::OpenWorktree(p) | Cmd::AddPath(p) if false => self.add_path(&p),
            Cmd::OpenWorktree(p) => self.add_path(&p),
            Cmd::OpenSubmodule(id, sub) => {
                if let Some(path) = self.path_of(id) {
                    self.add_path(&path.join(sub));
                }
            }
            Cmd::StartRebasePlan(id, base) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.load_rebase_plan(id, &path, base);
                    self.view(id).tab = InspectorTab::Tools;
                }
            }
            Cmd::LoadConflict(id, file) => {
                if let Some(path) = self.path_of(id) {
                    self.engine.load_conflict(id, &path, file);
                }
            }
            Cmd::LoadDiff(id, key) => self.load_diff(id, key),
            Cmd::LoadBlame(id, f) => {
                if let Some(path) = self.path_of(id) {
                    self.view(id).tab = InspectorTab::File;
                    self.engine.load_blame(id, &path, f);
                }
            }
            Cmd::LoadHistory(id, f) => {
                if let Some(path) = self.path_of(id) {
                    self.view(id).tab = InspectorTab::File;
                    self.engine.load_history(id, &path, f);
                }
            }
            Cmd::DismissBanner(i) => {
                if i < self.banners.len() {
                    self.banners.remove(i);
                }
            }
        }
    }

    fn add_path(&mut self, p: &Path) {
        if let Some(existing) = self.store.find_by_path(p).map(|x| x.id) {
            self.activate(existing);
            return;
        }
        match self.store.add_project(p) {
            Ok(id) => {
                self.watcher.watch(id, p);
                self.activate(id);
                self.toasts.success(tf("toast.added", &[&p.display()]));
            }
            Err(repo_store::StoreError::NotARepository(_)) => {
                // Maybe a subdirectory of a repository: resolve its top level.
                self.engine.discover(0, p.to_path_buf());
            }
            Err(e) => self.toast_err(e.to_string()),
        }
    }

    fn load_diff(&mut self, id: ProjectId, key: DiffKey) {
        let Some(path) = self.path_of(id) else { return };
        let ws = self.view(id).ignore_ws;
        let v = self.view(id);
        v.diff_loading = true;
        v.line_sel.clear();
        self.engine.load_diff(id, &path, key, ws);
    }

    fn select_commit(&mut self, id: ProjectId, oid: String) {
        let Some(path) = self.path_of(id) else { return };
        let v = self.view(id);
        v.selected = Some(oid.clone());
        if oid == WORKTREE_ROW {
            v.tab = InspectorTab::Changes;
            return;
        }
        v.tab = InspectorTab::Commit;
        if let Some(cmp) = v.compare.clone() {
            self.engine.load_diff(id, &path, DiffKey::Compare(cmp, Some(oid.clone())), false);
        } else {
            self.engine.load_details(id, &path, oid.clone());
            self.engine.load_diff(id, &path, DiffKey::Commit(oid), false);
        }
    }

    /// Ask for confirmation for destructive ops and pushes to protected branches.
    fn request_op(&mut self, id: ProjectId, op: GitOp) {
        let protected_push = match &op {
            GitOp::Push { branch, .. } => {
                let b = branch.clone().or_else(|| self.views.get(&id).and_then(|v| v.status.as_ref()).and_then(|s| s.branch.clone()));
                b.is_some_and(|b| self.store.data.settings.is_protected(&b))
            }
            _ => false,
        };
        if op.is_destructive() || protected_push {
            let (title, message) = ui::dialogs::confirm_text(&op, protected_push);
            self.confirm = Some(PendingConfirm { repo: id, op, title, message });
        } else {
            self.run_op(id, op);
        }
    }

    fn run_op(&mut self, id: ProjectId, op: GitOp) {
        let Some(path) = self.path_of(id) else { return };
        if matches!(op, GitOp::Commit { .. }) {
            self.view(id).commit_box.warnings.clear();
        }
        if self.engine.run(id, &path, op).is_some() {
            self.view(id).running_ops += 1;
        }
    }

    fn bulk(&mut self, op: GitOp, label: &str) {
        let ids = self.store.data.sorted_ids();
        let mut b = BulkState { label: label.to_owned(), ..Default::default() };
        for id in ids {
            if let Some(path) = self.path_of(id)
                && path.exists()
                && let Some(task) = self.engine.run_background(id, &path, op.clone())
            {
                b.tasks.push(task);
                b.total += 1;
            }
        }
        if b.total > 0 {
            self.bulk = Some(b);
        }
    }

    pub fn apply_settings(&mut self, ctx: &egui::Context, s: Settings) {
        crate::i18n::set_language(&s.language);
        self.theme.set_follow_system(ctx, s.follow_system_theme);
        self.theme.set_requested(ctx, ThemeId::from_setting(&s.theme));
        self.theme.set_reduced_motion(ctx, s.reduced_motion);
        ctx.set_zoom_factor(s.ui_scale.clamp(0.5, 3.0));
        self.watcher.debounce = Duration::from_millis(s.watcher_debounce_ms);
        self.engine.analytics_max_commits = s.analytics_max_commits;
        self.store.data.settings = s;
        self.keymap = default_keymap();
        self.apply_keybinding_overrides();
        self.store.mark_dirty();
    }

    // ------------------------------------------------------------------ jobs

    fn process_jobs(&mut self) {
        for c in self.engine.poll() {
            if let Some(b) = &mut self.bulk
                && b.tasks.contains(&c.id)
            {
                b.done += 1;
                if c.cancelled {
                    b.failed.push(format!("{}: {}", c.label, t("status.cancelled")));
                }
            }
            let Some(job) = c.output else {
                if c.repo.is_some_and(|r| self.views.get(&r).is_some()) && c.label.starts_with("analytics") {
                    if let Some(v) = c.repo.and_then(|r| self.views.get_mut(&r)) {
                        v.analytics_loading = false;
                    }
                }
                continue;
            };
            self.apply_job(job);
        }
        if self.bulk.as_ref().is_some_and(|b| b.done >= b.total) {
            let b = self.bulk.take().expect("checked");
            if b.failed.is_empty() {
                self.toasts.success(tf("toast.bulk_done", &[&b.label, &b.total]));
            } else {
                self.toasts.error(tf("toast.bulk_failed", &[&b.label, &b.failed.len(), &b.total]));
                self.banners.push(Banner { warn: true, text: format!("{}:\n{}", b.label, b.failed.join("\n")) });
            }
        }
    }

    fn apply_job(&mut self, job: Job) {
        match job {
            Job::Status(id, r) => {
                let v = self.view(id);
                let before_dirty = v.status.as_ref().is_some_and(|s| s.is_dirty());
                let before_head = v.status.as_ref().and_then(|s| s.head_oid.clone());
                match r {
                    Ok(s) => {
                        let head_changed = before_head != s.head_oid;
                        let dirty_changed = before_dirty != s.is_dirty();
                        v.status = Some(s);
                        v.status_error = None;
                        v.failure = None;
                        v.last_refresh = Some(Instant::now());
                        let open = !v.commits.is_empty() || v.log_loading;
                        if open && (head_changed && !v.log_loading) {
                            self.reload_graph(id);
                        } else if open && dirty_changed && !v.log_loading {
                            v.rebuild_layout();
                        }
                        // Keep the commit box warnings in sync with what is staged.
                        if self.active() == Some(id) && self.views.get(&id).is_some_and(|v| v.tab == InspectorTab::Changes) {
                            self.refresh_warnings(id);
                        }
                    }
                    Err(e) => {
                        v.failure = Some(git_core::classify_failure(&e));
                        v.status_error = Some(e);
                    }
                }
            }
            Job::Info(id, r) => {
                let v = self.view(id);
                match r {
                    Ok(i) => {
                        if v.commit_box.message.is_empty()
                            && !v.commit_box.prefilled_template
                            && let Some(tpl) = &i.template
                        {
                            v.commit_box.message = tpl.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n").trim().to_owned();
                            v.commit_box.prefilled_template = true;
                        }
                        v.info = Some(*i);
                        v.info_error = None;
                    }
                    Err(e) => v.info_error = Some(e),
                }
            }
            Job::Log { repo, generation, skip, result } => {
                let v = self.view(repo);
                if generation != v.log_generation {
                    return;
                }
                v.log_loading = false;
                match result {
                    Ok(page) => {
                        if skip != v.commits.len() {
                            return;
                        }
                        v.log_done = page.len() < PAGE;
                        v.commits.extend(page);
                        v.rebuild_layout();
                        v.log_error = None;
                    }
                    Err(e) => v.log_error = Some(e),
                }
            }
            Job::Diff(id, key, _ws, r) => {
                let v = self.view(id);
                v.diff_loading = false;
                match r {
                    Ok(files) => {
                        if matches!(key, DiffKey::Commit(_) | DiffKey::Compare(..)) {
                            v.details_files = files.clone();
                        }
                        v.diff = Some((key, files));
                    }
                    Err(e) => self.toast_err(e),
                }
            }
            Job::Details(id, oid, r) => match r {
                Ok(d) => {
                    let v = self.view(id);
                    if v.selected.as_deref() == Some(&oid) {
                        v.details = Some(*d);
                    }
                }
                Err(e) => self.toast_err(e),
            },
            Job::Blame(id, f, r) => match r {
                Ok(b) => self.view(id).blame = Some((f, b)),
                Err(e) => self.toast_err(e),
            },
            Job::History(id, f, r) => match r {
                Ok(h) => self.view(id).history = Some((f, h)),
                Err(e) => self.toast_err(e),
            },
            Job::Analytics(id, head, r) => {
                let v = self.view(id);
                v.analytics_loading = false;
                match r {
                    Ok(a) => {
                        v.analytics = Some(*a);
                        v.analytics_head = Some(head);
                        v.analytics_error = None;
                    }
                    Err(e) => v.analytics_error = Some(e),
                }
            }
            Job::Op(id, outcome) => self.op_done(id, *outcome),
            Job::Clone(r) => {
                if let Some(d) = &mut self.clone {
                    d.running = false;
                }
                match r {
                    Ok(path) => {
                        let group = self.clone.as_ref().and_then(|d| d.group);
                        self.clone = None;
                        self.add_path(&path);
                        if let Some(id) = self.store.find_by_path(&path).map(|p| p.id) {
                            let _ = self.store.move_to_group(id, group);
                        }
                    }
                    Err(e) => {
                        if let Some(d) = &mut self.clone {
                            d.error = Some(e);
                        } else {
                            self.toast_err(e);
                        }
                    }
                }
            }
            Job::Scan(paths) => {
                let mut added = 0;
                for p in paths {
                    if self.store.find_by_path(&p).is_none()
                        && let Ok(id) = self.store.add_project(&p)
                    {
                        self.watcher.watch(id, &p);
                        self.refresh(id, Priority::P2, false);
                        added += 1;
                    }
                }
                self.toasts.success(tf("toast.scan_done", &[&added]));
            }
            Job::Conflict(id, f, r) => match r {
                Ok(v3) => {
                    let n = v3[1].as_deref().map(|s| crate::ui::conflict::hunks(v3[0].as_deref().unwrap_or(""), s, v3[2].as_deref().unwrap_or("")).len()).unwrap_or(0);
                    let v = self.view(id);
                    v.conflict = Some((f, v3));
                    v.conflict_choice = vec![0; n];
                }
                Err(e) => self.toast_err(e),
            },
            Job::RebasePlan(id, base, r) => match r {
                Ok(p) if p.is_empty() => {
                    self.toasts.info(t("toast.rebase_empty"));
                }
                Ok(p) => self.view(id).rebase_plan = Some((base, p)),
                Err(e) => self.toast_err(e),
            },
            Job::Search(q, results) => {
                self.global_search.running = false;
                self.global_search.results = results;
                self.global_search.last_query = q;
            }
            Job::Preview(id, what, r) => match r {
                Ok(text) => self.view(id).preview = Some((what, text)),
                Err(e) => self.toast_err(e),
            },
            Job::UpdateCheck(r) => match r {
                Ok(Some(v)) => {
                    self.update_available = Some(v.clone());
                    self.toasts.info(tf("toast.update", &[&v]));
                }
                Ok(None) => {}
                Err(e) => tracing::info!("update check failed: {e}"),
            },
            Job::Discover(_, r) => match r {
                Ok(root) => {
                    if self.store.find_by_path(&root).is_some() {
                        let id = self.store.find_by_path(&root).map(|p| p.id).expect("checked");
                        self.activate(id);
                    } else {
                        match self.store.add_project(&root) {
                            Ok(id) => {
                                self.watcher.watch(id, &root);
                                self.activate(id);
                            }
                            Err(e) => self.toast_err(e.to_string()),
                        }
                    }
                }
                Err(e) => self.toast_err(e),
            },
        }
    }

    fn op_done(&mut self, id: ProjectId, o: crate::ops::OpOutcome) {
        let v = self.view(id);
        v.running_ops = v.running_ops.saturating_sub(1);
        if o.ok {
            v.last_failure = None;
            if o.label.starts_with("Commit") || o.label.starts_with("Amend") {
                v.commit_box = Default::default();
            }
            if o.label.starts_with("Interactive rebase") {
                v.rebase_plan = None;
            }
            if o.label.starts_with("Resolve") || o.label.starts_with("Accept") {
                v.conflict = None;
            }
            let msg = if o.message.trim().is_empty() { o.label.clone() } else { format!("{}: {}", o.label, o.message.lines().next().unwrap_or("")) };
            if self.bulk.is_none() {
                self.toasts.success(msg);
            }
        } else {
            v.last_failure = Some(o.clone());
            let text = match o.kind {
                Some(FailureKind::AuthRequired) => tf("error.auth", &[&o.label]),
                Some(FailureKind::IndexLocked) => tf("error.locked", &[&o.label]),
                Some(FailureKind::DubiousOwnership) => tf("error.dubious", &[&o.label]),
                Some(FailureKind::NonFastForward) => tf("error.nonff", &[&o.label]),
                Some(FailureKind::StaleLease) => tf("error.lease", &[&o.label]),
                Some(FailureKind::Conflict) => tf("error.conflict", &[&o.label]),
                Some(FailureKind::HookFailed) => tf("error.hook", &[&o.label]),
                _ => format!("{}: {}", o.label, o.message.lines().next().unwrap_or("")),
            };
            if let Some(b) = &mut self.bulk {
                let name = self.store.project(id).map(|p| p.name.clone()).unwrap_or_default();
                b.failed.push(format!("{name}: {}", o.message.lines().next().unwrap_or("")));
            } else {
                self.toasts.error(text);
            }
        }
        // Mutations change status, refs and history.
        self.refresh(id, Priority::P1, true);
        if self.views.get(&id).is_some_and(|v| !v.commits.is_empty()) {
            self.reload_graph(id);
        }
        if let Some(DiffKey::Unstaged(_) | DiffKey::Staged(_) | DiffKey::Untracked(_)) = self.views.get(&id).and_then(|v| v.diff.as_ref()).map(|d| d.0.clone()) {
            if let Some((key, _)) = self.views.get(&id).and_then(|v| v.selected_file.clone()) {
                self.load_diff(id, key);
            }
        }
    }

    fn refresh_warnings(&mut self, id: ProjectId) {
        let Some(path) = self.path_of(id) else { return };
        let gen = self.views.get(&id).and_then(|v| v.last_refresh).map(|t| t.elapsed().as_millis() as u64);
        let _ = gen;
        let large = self.store.data.settings.large_file_warning_mb;
        // Staged diff is computed synchronously only for small index sizes; the scheduler
        // stays sequential because this runs through `git diff --cached` on P0.
        if let Some(repo) = self.engine.repo(&path)
            && self.views.get(&id).and_then(|v| v.status.as_ref()).is_some_and(|s| s.staged() > 0 && s.staged() <= 200)
        {
            let tx_id = id;
            let engine_log = ();
            let _ = engine_log;
            let staged = repo.diff_staged(None, false, &git_core::CancelToken::new()).unwrap_or_default();
            let w = crate::ops::commit_warnings(&staged, &path, large);
            self.view(tx_id).commit_box.warnings = w;
        } else {
            self.view(id).commit_box.warnings.clear();
        }
    }

    fn handle_prompt_submit(&mut self, ctx: &egui::Context) {
        let Some(p) = self.prompt.take() else { return };
        let value = p.value.trim().to_owned();
        let invalid = |e: String| NamePromptState { error: Some(e), ..p.clone_state() };
        match &p.kind {
            PromptKind::NewBranch(id, start) => match git_core::validate_branch_name(&value) {
                Ok(()) => self.handle(ctx, Cmd::Git(*id, GitOp::CreateBranch { name: value, start: start.clone(), checkout: true })),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::RenameBranch(id, old) => match git_core::validate_branch_name(&value) {
                Ok(()) => self.handle(ctx, Cmd::Git(*id, GitOp::RenameBranch { old: old.clone(), new: value })),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::NewTag(id, rev) => match git_core::validate_ref_name(&value) {
                Ok(()) => {
                    let msg = (!p.second.trim().is_empty()).then(|| p.second.trim().to_owned());
                    self.handle(ctx, Cmd::Git(*id, GitOp::CreateTag { name: value, rev: rev.clone(), message: msg }))
                }
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::NewGroup => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("error.empty_name").to_owned()));
                } else {
                    self.store.create_group(&value);
                }
            }
            PromptKind::RenameGroup(g) => {
                let _ = self.store.rename_group(*g, &value);
            }
            PromptKind::RenameProject(id) => {
                if !value.is_empty()
                    && let Some(pr) = self.store.project_mut(*id)
                {
                    pr.name = value;
                }
            }
            PromptKind::AddRemote(id) => match git_core::validate_ref_name(&value) {
                Ok(()) if !p.second.trim().is_empty() => self.handle(ctx, Cmd::Git(*id, GitOp::RemoteAdd { name: value, url: p.second.trim().to_owned() })),
                Ok(()) => self.prompt = Some(invalid(t("error.url_required").to_owned())),
                Err(e) => self.prompt = Some(invalid(e)),
            },
            PromptKind::Worktree(id, branch) => {
                if value.is_empty() {
                    self.prompt = Some(invalid(t("error.empty_name").to_owned()));
                } else {
                    let new_branch = (!p.second.trim().is_empty()).then(|| p.second.trim().to_owned());
                    if let Some(nb) = &new_branch
                        && let Err(e) = git_core::validate_branch_name(nb)
                    {
                        self.prompt = Some(invalid(e));
                        return;
                    }
                    self.handle(ctx, Cmd::Git(*id, GitOp::WorktreeAdd { path: PathBuf::from(value), branch: branch.clone(), new_branch }));
                }
            }
        }
    }

    // ------------------------------------------------------------------ per-frame logic

    pub fn tick(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt);
        self.frame_times.push_back(dt);
        if self.frame_times.len() > 120 {
            self.frame_times.pop_front();
        }
        self.process_jobs();
        // Remote instance requests.
        let remote: Vec<Remote> = self.remote_rx.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for r in remote {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if let Remote::Open(Some(p)) = r {
                self.handle(ctx, Cmd::AddPath(p));
            }
        }
        // File watcher → coalesced refreshes.
        for (id, change) in self.watcher.poll() {
            let active = self.active() == Some(id);
            let prio = if active { Priority::P1 } else { Priority::P2 };
            self.refresh(id, prio, change == Change::Git);
            if change == Change::Git && active {
                // External git activity (e.g. a commit from the console): reload the graph.
                if let Some(v) = self.views.get(&id)
                    && !v.commits.is_empty()
                {
                    self.reload_graph(id);
                }
            }
        }
        // Polling fallback + periodic refresh of the active repo.
        let poll_every = Duration::from_secs(self.store.data.settings.poll_interval_secs.max(5));
        if self.last_poll.elapsed() > poll_every {
            self.last_poll = Instant::now();
            for id in self.watcher.polling().to_vec() {
                self.refresh(id, Priority::P2, false);
            }
            for (id, v) in &mut self.views {
                if v.missing {
                    continue;
                }
                let _ = id;
            }
            let missing = self.store.missing();
            for id in self.store.data.sorted_ids() {
                let m = missing.contains(&id);
                self.view(id).missing = m;
            }
        }
        // Opt-in auto-fetch, strictly sequential at P2.
        let s = &self.store.data.settings;
        if s.auto_fetch && self.last_auto_fetch.elapsed() > Duration::from_secs(s.auto_fetch_minutes.max(5) * 60) {
            self.last_auto_fetch = Instant::now();
            let ids: Vec<(ProjectId, PathBuf, bool)> = self.store.data.projects.iter().map(|p| (p.id, p.path.clone(), p.overrides.auto_fetch.unwrap_or(true))).collect();
            for (id, path, enabled) in ids {
                if enabled && path.exists() {
                    self.engine.run_background(id, &path, GitOp::Fetch { remote: None, prune: false });
                }
            }
        }
        if self.last_save.elapsed() > Duration::from_secs(2) {
            self.last_save = Instant::now();
            if let Err(e) = self.store.save_if_dirty() {
                tracing::warn!("saving workspace: {e}");
            }
        }
        // Keep repainting while work is in flight so results appear promptly.
        if !self.engine.sched.is_idle() || self.watcher.has_pending() || self.console.is_active() {
            ctx.request_repaint_after(Duration::from_millis(50));
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    pub fn has_running_work(&self) -> bool {
        self.engine.sched.has_interactive_work() || self.console.has_running_processes()
    }

    pub fn shutdown(&mut self) {
        self.store.data.session.running = false;
        self.store.mark_dirty();
        let _ = self.store.save();
        let _ = self.engine.journal.lock().save();
        self.console.shutdown();
    }

    pub fn pull_strategy(&self, id: ProjectId) -> PullStrategy {
        let pref = self.store.project(id).and_then(|p| p.overrides.pull).unwrap_or(self.store.data.settings.default_pull);
        match pref {
            PullPreference::Configured => PullStrategy::Configured,
            PullPreference::FastForwardOnly => PullStrategy::FastForwardOnly,
            PullPreference::Merge => PullStrategy::Merge,
            PullPreference::Rebase => PullStrategy::Rebase,
        }
    }

    pub fn uptime(&self) -> Duration {
        self.started.elapsed()
    }
}

impl NamePromptState {
    fn clone_state(&self) -> Self {
        Self { kind: self.kind.clone(), value: self.value.clone(), second: self.second.clone(), error: None }
    }
}

/// Command ids for keybinding overrides and the palette.
pub fn command_by_id(id: &str) -> Option<Cmd> {
    Some(match id {
        "palette" => Cmd::OpenPalette,
        "quick-open" => Cmd::QuickOpen,
        "sidebar" => Cmd::ToggleSidebar,
        "console" => Cmd::ToggleConsole,
        "settings" => Cmd::OpenSettings,
        "shortcuts" => Cmd::ShowShortcuts,
        "add-repo" => Cmd::AddRepository,
        "clone" => Cmd::CloneDialog,
        "next-tab" => Cmd::NextTab,
        "prev-tab" => Cmd::PrevTab,
        "close-tab" => Cmd::CloseActiveTab,
        "dashboard" => Cmd::OpenDashboard,
        "fetch-all" => Cmd::FetchAll,
        "pull-all" => Cmd::PullAllFf,
        "refresh-all" => Cmd::RefreshAll,
        "zoom-in" => Cmd::ZoomIn,
        "zoom-out" => Cmd::ZoomOut,
        "zoom-reset" => Cmd::ZoomReset,
        "jump-head" => Cmd::JumpToHead,
        "search" => Cmd::FocusSearch,
        "high-contrast" => Cmd::ToggleHighContrast,
        "quit" => Cmd::Quit,
        _ => return None,
    })
}

/// Default shortcuts (id, chord) - also listed in the shortcuts reference.
pub const DEFAULT_SHORTCUTS: &[(&str, &str)] = &[
    ("palette", "Ctrl+Shift+P"),
    ("quick-open", "Ctrl+P"),
    ("sidebar", "Ctrl+B"),
    ("console", "Ctrl+J"),
    ("settings", "Ctrl+,"),
    ("shortcuts", "Ctrl+K"),
    ("add-repo", "Ctrl+O"),
    ("clone", "Ctrl+Shift+O"),
    ("next-tab", "Ctrl+Tab"),
    ("prev-tab", "Ctrl+Shift+Tab"),
    ("close-tab", "Ctrl+W"),
    ("dashboard", "Ctrl+Shift+D"),
    ("fetch-all", "Ctrl+Shift+F"),
    ("refresh-all", "F5"),
    ("zoom-in", "Ctrl+="),
    ("zoom-out", "Ctrl+-"),
    ("zoom-reset", "Ctrl+0"),
    ("jump-head", "Ctrl+Shift+H"),
    ("search", "Ctrl+F"),
    ("high-contrast", "Ctrl+Shift+C"),
    ("quit", "Ctrl+Q"),
];

pub fn default_keymap() -> Keymap<Cmd> {
    let mut k = Keymap::new();
    for (id, chord) in DEFAULT_SHORTCUTS {
        if let (Some((m, key)), Some(c)) = (ui::dialogs::parse_chord(chord), command_by_id(id)) {
            k.insert(m, key, c);
        }
    }
    // Alternative zoom key (Ctrl+Plus on keypads).
    k.insert(Modifiers::COMMAND, Key::Plus, Cmd::ZoomIn);
    k
}

impl WorkbenchApp for App {
    type Command = Cmd;

    fn sidebar_visible(&self) -> bool {
        self.store.data.session.sidebar_visible
    }
    fn sidebar_width(&self) -> f32 {
        self.store.data.session.sidebar_width
    }
    fn tab_strip_visible(&self) -> bool {
        true
    }
    fn status_bar_visible(&self) -> bool {
        true
    }
    fn bottom_panel_visible(&self) -> bool {
        self.store.data.session.bottom_panel_open
    }
    fn bottom_panel_height(&self) -> f32 {
        self.store.data.session.bottom_panel_height
    }
    fn title_bar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::title_bar(self, ui)
    }
    fn sidebar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        let w = ui.available_width();
        if (w - self.store.data.session.sidebar_width).abs() > 1.0 {
            self.store.data.session.sidebar_width = w;
        }
        ui::sidebar::show(self, ui)
    }
    fn tab_strip(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::tab_strip(self, ui)
    }
    fn central(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::central(self, ui)
    }
    fn status_bar(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::chrome::status_bar(self, ui)
    }
    fn bottom_panel(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        let h = ui.available_height() + 16.0;
        if (h - self.store.data.session.bottom_panel_height).abs() > 2.0 {
            self.store.data.session.bottom_panel_height = h;
        }
        ui::console::show(self, ui)
    }
    fn overlays(&mut self, ui: &mut egui::Ui) -> Vec<Cmd> {
        ui::dialogs::overlays(self, ui)
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.theme.sync_system(ctx) {
            self.store.mark_dirty();
        }
        if self.high_contrast {
            ui::apply_high_contrast(ctx);
        }
        // Shortcuts are ignored while a text field or the terminal has focus.
        let typing = ctx.memory(|m| m.focused().is_some()) && ctx.wants_keyboard_input();
        if !typing || ctx.input(|i| i.modifiers.command) {
            if let Some(cmd) = self.keymap.command_cloned(ctx) {
                self.handle(ctx, cmd);
            }
        }
        // Close guard: running P0 Git commands or terminal processes.
        let busy = self.has_running_work();
        if self.close_guard.should_prompt(ctx, busy) {
            self.close_prompt = true;
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.close_guard.is_allowed() {
            self.shutdown();
        }
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        for cmd in show_workbench(ui, self) {
            self.handle(&ctx, cmd);
        }
        if let Some(()) = ui::dialogs::prompt_submitted(self, &ctx) {
            self.handle_prompt_submit(&ctx);
        }
        let _ = (InProgressOp::Merge, MergeMode::Default, ResetMode::Soft);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme.clear_color()
    }

    fn on_exit(&mut self) {
        self.shutdown();
    }
}
