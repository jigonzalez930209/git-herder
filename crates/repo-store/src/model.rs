use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub type ProjectId = u64;
pub type GroupId = u64;

/// Distinguishable project colors (Okabe-Ito-inspired + extras), readable in both themes.
pub const PROJECT_PALETTE: [[u8; 3]; 12] = [
    [0x3b, 0x82, 0xf6],
    [0x22, 0xc5, 0x5e],
    [0xf9, 0x73, 0x16],
    [0xa8, 0x55, 0xf7],
    [0xec, 0x48, 0x99],
    [0x14, 0xb8, 0xa6],
    [0xea, 0xb3, 0x08],
    [0xef, 0x44, 0x44],
    [0x63, 0x66, 0xf1],
    [0x84, 0xcc, 0x16],
    [0x06, 0xb6, 0xd4],
    [0xd9, 0x46, 0xef],
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectKind {
    #[default]
    Normal,
    Bare,
    Worktree,
    Submodule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PullPreference {
    #[default]
    Configured,
    FastForwardOnly,
    Merge,
    Rebase,
}

/// Per-repository overrides of global settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoOverrides {
    pub auto_fetch: Option<bool>,
    pub analytics_excluded: bool,
    pub pull: Option<PullPreference>,
    /// The user explicitly trusts this repository's local config/hooks.
    pub trusted: bool,
    /// Rules enforced on the protected branches of this repository.
    pub policy: BranchPolicy,
    /// The user allowed sending this repository's diffs and history to the AI provider.
    pub ai_consent: bool,
}

/// Which model answers the AI assistant.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiProvider {
    /// A local Ollama server (`http://localhost:11434`).
    #[default]
    Ollama,
    /// Any server with an OpenAI-compatible chat API (llama.cpp, LM Studio, vLLM…).
    OpenAiCompatible,
    /// Anthropic's Claude API.
    Claude,
    /// Deterministic answers, no network (tests).
    Fake,
}

/// The opt-in AI assistant. Nothing is sent while `enabled` is false, and only for
/// repositories that consented ([`RepoOverrides::ai_consent`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiSettings {
    pub enabled: bool,
    pub provider: AiProvider,
    /// Server URL; empty = the provider's default.
    pub base_url: String,
    /// Model name; empty = the provider's default.
    pub model: String,
    /// Name of the environment variable holding the API key (never the key itself).
    pub api_key_env: String,
}

impl Default for AiSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: AiProvider::Ollama,
            base_url: String::new(),
            model: String::new(),
            api_key_env: "ANTHROPIC_API_KEY".into(),
        }
    }
}

/// Per-repository rules for protected branches (Settings → Git → Protected branches).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BranchPolicy {
    /// Refuse force pushes (even with lease).
    pub no_force_push: bool,
    /// Refuse commits when commit signing is not enabled.
    pub require_signed: bool,
    /// Refuse commit messages that are not Conventional Commits.
    pub require_conventional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: ProjectId,
    pub path: PathBuf,
    pub name: String,
    pub color: [u8; 3],
    pub group: Option<GroupId>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub order: u32,
    #[serde(default)]
    pub kind: ProjectKind,
    #[serde(default)]
    pub overrides: RepoOverrides,
    #[serde(default)]
    pub last_opened: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
    #[serde(default)]
    pub order: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: String,
    pub follow_system_theme: bool,
    pub language: String,
    pub ui_scale: f32,
    pub reduced_motion: bool,
    /// Black / white visuals with strong borders, over any theme.
    pub high_contrast: bool,
    /// Scan commits and pushes for secrets (private keys, tokens, .env files) and stop.
    pub secret_scan: bool,
    /// Show the exact result of merges, rebases, cherry-picks, reverts and resets before
    /// running them (simulated in a throw-away copy).
    pub preview_risky: bool,
    /// Opt-in AI assistant (off by default).
    pub ai: AiSettings,
    /// Graph text starts right after each row's own lanes (off: one aligned column after
    /// the widest lane, as before 1.0.0-rc.6).
    pub graph_follow_lanes: bool,
    // Git engine
    /// Without system Git, read repositories with the built-in reader (read-only mode).
    /// Off: the views stay empty until Git is installed. Read at startup.
    pub builtin_reader: bool,
    pub max_in_flight: usize,
    pub command_timeout_secs: u64,
    pub watcher_debounce_ms: u64,
    pub poll_interval_secs: u64,
    // Remotes
    pub auto_fetch: bool,
    pub auto_fetch_minutes: u64,
    /// Fetch every repository once when the app starts (ahead/behind counts stay current).
    pub fetch_on_start: bool,
    pub protected_branches: Vec<String>,
    pub default_pull: PullPreference,
    // Commit
    pub conventional_commits: bool,
    pub large_file_warning_mb: u64,
    pub signoff: bool,
    // Metrics
    pub analytics_enabled: bool,
    pub analytics_max_commits: usize,
    // Console
    pub shell: Option<String>,
    pub scrollback_lines: usize,
    // External tools
    pub editor: Option<String>,
    pub diff_tool: Option<String>,
    pub merge_tool: Option<String>,
    // Keyboard: command id -> chord text (e.g. "Ctrl+Shift+P")
    pub keybindings: Vec<(String, String)>,
    // Privacy & diagnostics
    pub updates: UpdateSettings,
    pub os_notifications: bool,
    pub diff_cache_mb: usize,
    pub backup_retention_days: u64,
    /// Plugins the user turned on: (plugin id, what was consented to — command line and
    /// permissions). A plugin whose manifest changed is off until confirmed again.
    pub plugin_consents: Vec<(String, String)>,
}

/// Automatic updates (*Settings → Privacy*).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Look for a newer version at the start.
    pub enabled: bool,
    /// Download it too; installing always asks.
    pub auto: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto: true,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "GithubDark".into(),
            follow_system_theme: true,
            language: "en".into(),
            ui_scale: 1.0,
            reduced_motion: false,
            high_contrast: false,
            secret_scan: true,
            preview_risky: true,
            ai: AiSettings::default(),
            graph_follow_lanes: true,
            builtin_reader: true,
            max_in_flight: 1,
            command_timeout_secs: 120,
            watcher_debounce_ms: 600,
            poll_interval_secs: 30,
            auto_fetch: false,
            auto_fetch_minutes: 30,
            fetch_on_start: true,
            protected_branches: vec!["main".into(), "master".into(), "release/*".into()],
            default_pull: PullPreference::Configured,
            conventional_commits: false,
            large_file_warning_mb: 5,
            signoff: false,
            analytics_enabled: true,
            analytics_max_commits: 50_000,
            shell: None,
            scrollback_lines: 10_000,
            editor: None,
            diff_tool: None,
            merge_tool: None,
            keybindings: Vec::new(),
            updates: UpdateSettings::default(),
            os_notifications: false,
            diff_cache_mb: 64,
            backup_retention_days: 30,
            plugin_consents: Vec::new(),
        }
    }
}

impl Settings {
    /// Does `branch` match a protected pattern (`*` suffix wildcard)?
    pub fn is_protected(&self, branch: &str) -> bool {
        self.protected_branches.iter().any(|p| match p.strip_suffix('*') {
            Some(prefix) => branch.starts_with(prefix),
            None => p == branch,
        })
    }
}

/// Per-tab graph view options.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphPrefs {
    pub first_parent: bool,
    pub current_branch_only: bool,
    pub hide_remotes: bool,
    pub hide_tags: bool,
    /// Same colour for a branch name across sessions (hash of the name).
    pub stable_colors: bool,
    /// Hidden graph columns (absent in old sessions = shown).
    pub hide_hash: bool,
    pub hide_author: bool,
    pub hide_date: bool,
    /// Compact table: only the graph and the summary (no hash/author/date columns).
    pub compact: bool,
    /// Clicking a commit does not open its details under the row.
    pub no_inline_details: bool,
    /// Merged branches folded into their merge commit (only HEAD and unmerged branches).
    pub collapse_merged: bool,
    /// Order of the hash / author / date columns (0 = hash, 1 = author, 2 = date);
    /// empty = default order.
    pub col_order: Vec<u8>,
    /// Widths of the hash / author / date columns in points; 0 or missing = default.
    pub col_widths: Vec<u16>,
    /// Branch whose history is highlighted (the rest dimmed); not saved across sessions.
    #[serde(skip)]
    pub focus_branch: Option<String>,
    pub scroll_row: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub open_tabs: Vec<ProjectId>,
    pub active_tab: Option<ProjectId>,
    pub sidebar_visible: bool,
    pub sidebar_width: f32,
    pub bottom_panel_open: bool,
    pub bottom_panel_height: f32,
    pub left_ratio: f32,
    pub right_top_ratio: f32,
    pub graph: Vec<(ProjectId, GraphPrefs)>,
    pub window_size: Option<[f32; 2]>,
    /// Set while running; still `true` at startup means the last run crashed.
    pub running: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            open_tabs: Vec::new(),
            active_tab: None,
            sidebar_visible: true,
            sidebar_width: 260.0,
            bottom_panel_open: false,
            bottom_panel_height: 220.0,
            left_ratio: 0.55,
            right_top_ratio: 0.42,
            graph: Vec::new(),
            window_size: None,
            running: false,
        }
    }
}

impl Session {
    pub fn graph_prefs(&self, id: ProjectId) -> GraphPrefs {
        self.graph
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, g)| g.clone())
            .unwrap_or_default()
    }
    pub fn set_graph_prefs(&mut self, id: ProjectId, prefs: GraphPrefs) {
        match self.graph.iter_mut().find(|(p, _)| *p == id) {
            Some(slot) => slot.1 = prefs,
            None => self.graph.push((id, prefs)),
        }
    }
}

/// A named sidebar filter (text, state toggles, group), applied from the sidebar or the
/// command palette.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedView {
    pub name: String,
    pub filter: String,
    pub dirty_only: bool,
    pub ahead_only: bool,
    pub behind_only: bool,
    pub group: Option<GroupId>,
}

/// One repository in a workspace snapshot.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepoState {
    pub project: ProjectId,
    /// Checked-out branch (`None` = detached).
    pub branch: Option<String>,
    pub head: String,
    pub dirty: bool,
}

/// The state of every repository at one moment, under a name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceSnapshot {
    pub name: String,
    pub time: i64,
    pub repos: Vec<RepoState>,
}

/// A change spanning several repositories: one branch name, one message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangeSet {
    pub name: String,
    pub branch: String,
    pub message: String,
    pub repos: Vec<ProjectId>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StoreData {
    pub schema_version: u32,
    pub next_id: u64,
    pub projects: Vec<Project>,
    pub groups: Vec<Group>,
    pub settings: Settings,
    pub session: Session,
    pub saved_views: Vec<SavedView>,
    pub snapshots: Vec<WorkspaceSnapshot>,
    pub change_sets: Vec<ChangeSet>,
}

impl Default for StoreData {
    fn default() -> Self {
        Self {
            schema_version: crate::CURRENT_VERSION,
            next_id: 1,
            projects: Vec::new(),
            groups: Vec::new(),
            settings: Settings::default(),
            session: Session::default(),
            saved_views: Vec::new(),
            snapshots: Vec::new(),
            change_sets: Vec::new(),
        }
    }
}

impl StoreData {
    pub(crate) fn next_id(&mut self) -> u64 {
        let max = self
            .projects
            .iter()
            .map(|p| p.id)
            .chain(self.groups.iter().map(|g| g.id))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(max + 1);
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// The least-used palette color (ties broken by palette order).
    pub fn next_color(&self) -> [u8; 3] {
        *PROJECT_PALETTE
            .iter()
            .min_by_key(|c| self.projects.iter().filter(|p| p.color == **c).count())
            .expect("palette not empty")
    }

    pub fn sorted_ids(&self) -> Vec<ProjectId> {
        let mut v: Vec<&Project> = self.projects.iter().collect();
        v.sort_by_key(|p| (p.order, p.id));
        v.into_iter().map(|p| p.id).collect()
    }

    pub(crate) fn renumber(&mut self) {
        let ids = self.sorted_ids();
        for (i, id) in ids.iter().enumerate() {
            if let Some(p) = self.projects.iter_mut().find(|p| p.id == *id) {
                p.order = i as u32;
            }
        }
    }

    /// Repair references after load (dangling groups, duplicate tabs).
    pub(crate) fn normalize(&mut self) {
        let groups: Vec<GroupId> = self.groups.iter().map(|g| g.id).collect();
        for p in &mut self.projects {
            if p.group.is_some_and(|g| !groups.contains(&g)) {
                p.group = None;
            }
        }
        let ids: Vec<ProjectId> = self.projects.iter().map(|p| p.id).collect();
        let mut seen = Vec::new();
        self.session.open_tabs.retain(|t| {
            ids.contains(t) && !seen.contains(t) && {
                seen.push(*t);
                true
            }
        });
        if self
            .session
            .active_tab
            .is_some_and(|a| !self.session.open_tabs.contains(&a))
        {
            self.session.active_tab = self.session.open_tabs.first().copied();
        }
        self.schema_version = crate::CURRENT_VERSION;
        self.renumber();
    }
}
