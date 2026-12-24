//! Per-repository view state (everything the UI shows for one project).
use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::Instant;

use git_core::blame::BlameLine;
use git_core::diff::FileDiff;
use git_core::log::LogQuery;
use git_core::repo::CommitDetails;
use git_core::{Commit, FailureKind, RebaseTodoItem, RepoStatus};
use git_graph::{GraphLayout, GraphNode};
use repo_store::GraphPrefs;

use crate::engine::{Analytics, DiffKey, RepoInfo};
use crate::ops::{CommitWarning, OpOutcome};

pub const PAGE: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolsSubTab {
    #[default]
    Reflog,
    RebaseBisect,
    RangeDiff,
    Hooks,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InspectorTab {
    /// Metrics and health (what used to be the top-right pane).
    General,
    Changes,
    #[default]
    Commit,
    Branches,
    Stashes,
    Tags,
    Remotes,
    Worktrees,
    File,
    Tools,
    PullRequests,
    Radar,
}

impl InspectorTab {
    pub const ALL: [InspectorTab; 12] = [
        InspectorTab::General,
        InspectorTab::Changes,
        InspectorTab::Commit,
        InspectorTab::Branches,
        InspectorTab::PullRequests,
        InspectorTab::Radar,
        InspectorTab::Stashes,
        InspectorTab::Tags,
        InspectorTab::Remotes,
        InspectorTab::Worktrees,
        InspectorTab::File,
        InspectorTab::Tools,
    ];
    pub const PRIMARY: [InspectorTab; 5] = [
        InspectorTab::Changes,
        InspectorTab::Commit,
        InspectorTab::Branches,
        InspectorTab::PullRequests,
        InspectorTab::Radar,
    ];
    pub const SECONDARY: [InspectorTab; 2] = [InspectorTab::General, InspectorTab::Tools];

    /// Activity-bar group that owns `self`.
    pub fn group(self) -> Self {
        match self {
            Self::Branches | Self::Tags | Self::Stashes | Self::Remotes => Self::Branches,
            Self::Tools | Self::Worktrees | Self::File => Self::Tools,
            other => other,
        }
    }
    /// Lucide icon of the tab.
    pub fn icon(self) -> &'static str {
        match self {
            InspectorTab::General => "activity",
            InspectorTab::Changes => "file-diff",
            InspectorTab::Commit => "git-commit-horizontal",
            InspectorTab::Branches => "git-branch",
            InspectorTab::Stashes => "archive",
            InspectorTab::Tags => "tag",
            InspectorTab::Remotes => "cloud",
            InspectorTab::Worktrees => "folder-open",
            InspectorTab::File => "history",
            InspectorTab::Tools => "wrench",
            InspectorTab::PullRequests => "git-pull-request",
            InspectorTab::Radar => "radar",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            InspectorTab::General => "tab.general",
            InspectorTab::Changes => "tab.changes",
            InspectorTab::Commit => "tab.commit",
            InspectorTab::Branches => "tab.branches",
            InspectorTab::Stashes => "tab.stashes",
            InspectorTab::Tags => "tab.tags",
            InspectorTab::Remotes => "tab.remotes",
            InspectorTab::Worktrees => "tab.worktrees",
            InspectorTab::File => "tab.file",
            InspectorTab::Tools => "tab.tools",
            InspectorTab::PullRequests => "tab.pull_requests",
            InspectorTab::Radar => "tab.radar",
        }
    }
    /// Short explanation shown on hover in the activity bar.
    pub fn hint_key(self) -> &'static str {
        match self {
            InspectorTab::General => "tab.hint.general",
            InspectorTab::Changes => "tab.hint.changes",
            InspectorTab::Commit => "tab.hint.commit",
            InspectorTab::Branches => "tab.hint.branches",
            InspectorTab::Stashes => "tab.hint.stashes",
            InspectorTab::Tags => "tab.hint.tags",
            InspectorTab::Remotes => "tab.hint.remotes",
            InspectorTab::Worktrees => "tab.hint.worktrees",
            InspectorTab::File => "tab.hint.file",
            InspectorTab::Tools => "tab.hint.tools",
            InspectorTab::PullRequests => "tab.hint.pull_requests",
            InspectorTab::Radar => "tab.hint.radar",
        }
    }
}

/// Git LFS state of a repository.
#[derive(Clone, Debug, Default)]
pub struct LfsState {
    /// (path, downloaded) — not downloaded = pointer only.
    pub files: Vec<(String, bool)>,
    pub locks: Vec<git_core::repo::LfsLock>,
    pub error: Option<String>,
}

/// The directory of a commit being browsed.
#[derive(Clone, Debug, Default)]
pub struct TreeBrowse {
    pub rev: String,
    pub dir: String,
    pub entries: Vec<git_core::repo::TreeEntry>,
    pub loading: bool,
    pub error: Option<String>,
}

/// A row of the graph: a real commit or the virtual "uncommitted changes" node.
#[derive(Clone, Debug)]
pub struct GraphRow {
    pub id: String,
    pub parents: Vec<String>,
    pub commit: Option<usize>,
    /// Local / remote branch names at this commit (for stable lane colours).
    pub branches: Vec<String>,
}

impl GraphNode for GraphRow {
    fn id(&self) -> &str {
        &self.id
    }
    fn parent_ids(&self) -> &[String] {
        &self.parents
    }
    fn branch_names(&self) -> Vec<&str> {
        self.branches.iter().map(String::as_str).collect()
    }
}

pub const WORKTREE_ROW: &str = "WORKTREE";

#[derive(Default)]
pub struct CommitBox {
    pub message: String,
    pub amend: bool,
    pub signoff: bool,
    pub no_verify: bool,
    pub coauthor: String,
    /// The co-author field is expanded (collapsed by default to leave room for the diff).
    pub show_coauthor: bool,
    pub warnings: Vec<CommitWarning>,
    pub warnings_for: Option<u64>,
    pub prefilled_template: bool,
    /// The message of the commit being made: the button waits for it, and only that
    /// text is cleared when it succeeds (the user may already be writing the next one).
    pub sent: Option<String>,
    /// The last commit's message, put in the box when "Amend" was ticked.
    pub loaded: Option<String>,
}

#[derive(Default)]
pub struct RepoView {
    pub status: Option<RepoStatus>,
    pub status_error: Option<String>,
    pub failure: Option<FailureKind>,
    pub info: Option<RepoInfo>,
    pub info_error: Option<String>,
    // graph
    pub commits: Vec<Commit>,
    pub rows: Vec<GraphRow>,
    pub layout: GraphLayout,
    pub log_generation: u64,
    pub log_loading: bool,
    pub log_done: bool,
    /// A reload is in flight; the next first page replaces the rows shown.
    pub log_replace: bool,
    pub log_error: Option<String>,
    pub prefs: GraphPrefs,
    pub search: String,
    pub search_author: String,
    pub search_path: String,
    pub branch_filter: Option<String>,
    pub selected: Option<String>,
    pub compare: Option<String>,
    pub scroll_to_row: Option<usize>,
    pub graph_focused: bool,
    /// The selected commit's details are unfolded under its row (Git Graph style).
    pub inline_open: bool,
    /// Git LFS files and locks (Worktrees view).
    pub lfs: Option<LfsState>,
    /// Conflict Radar: last report, and the last rebase rehearsal (target, result).
    pub radar: Option<Result<crate::engine::radar::RadarReport, String>>,
    pub radar_loading: bool,
    pub radar_tried: bool,
    pub rehearsal: Option<(String, crate::engine::radar::Rehearsal)>,
    /// Semantic summary of the selected commit: (commit, per-file changes).
    pub semantic: Option<(String, Result<Vec<git_semantic::FileChanges>, String>)>,
    /// Symbols of the file in the File view, and the one whose timeline is shown.
    pub symbols: Option<Result<crate::engine::semantic::FileSymbols, String>>,
    pub symbol_open: Option<String>,
    /// Refactor-aware help for the open conflict, computed once per file.
    pub assists: Option<(String, Vec<crate::ui::inspector::semantic::Assist>)>,
    /// Hooks folder, hooks and whether pre-commit is configured (Tools view).
    pub hooks: Option<Result<crate::engine::HooksInfo, String>>,
    pub hooks_loading: bool,
    pub hooks_tried: bool,
    /// Commit being dragged in the graph, and a drop waiting for merge/rebase/cherry-pick.
    pub drag: Option<String>,
    pub drop: Option<crate::ui::graph::dnd::DropPlan>,
    /// HEAD's reflog (Tools view), newest first.
    pub reflog: Option<Vec<git_core::repo::ReflogEntry>>,
    pub reflog_loading: bool,
    pub reflog_tried: bool,
    /// Range diff (Tools view): the two ranges typed, the result and whether it runs.
    pub range_inputs: (String, String),
    pub range_diff: Option<Result<Vec<git_core::repo::RangeDiffEntry>, String>>,
    pub range_diff_loading: bool,
    /// Note being edited for a commit: (oid, text).
    pub note_edit: Option<(String, String)>,
    /// Browsing the files of a commit (Commit view).
    pub tree: Option<TreeBrowse>,
    /// Pull requests and CI from the forge CLI (`None` until read).
    pub forge: Option<crate::forge::ForgeData>,
    pub forge_loading: bool,
    /// Commits of the focused branch: (branch, loaded commits, set).
    pub focus_cache: Option<(String, usize, HashSet<String>)>,
    // inspector
    pub tab: InspectorTab,
    pub tab_chosen: bool,
    pub tools_sub: ToolsSubTab,
    pub tree_view: bool,
    pub diff: Option<(DiffKey, Vec<FileDiff>)>,
    pub diff_loading: bool,
    pub diff_generation: u64,
    /// Image diff previews by file path (several show at once in the stacked diff) and
    /// the files being loaded. Each entry carries its diff key, so stale ones are ignored.
    pub images: HashMap<String, crate::engine::ImagePair>,
    pub images_loading: HashSet<(DiffKey, String)>,
    pub side_by_side: bool,
    pub ignore_ws: bool,
    pub selected_file: Option<(DiffKey, String)>,
    pub line_sel: BTreeSet<(usize, usize)>,
    pub details: Option<CommitDetails>,
    pub details_files: Vec<FileDiff>,
    pub commit_box: CommitBox,
    pub blame: Option<(String, Vec<BlameLine>)>,
    pub history: Option<(String, Vec<Commit>)>,
    pub file_query: String,
    pub conflict: Option<(String, [Option<String>; 3])>,
    pub conflict_choice: Vec<u8>,
    /// Hunks of the open conflict, computed once.
    pub conflict_hunks: Option<std::sync::Arc<Vec<crate::ui::conflict::Hunk>>>,
    /// Branch being switched to: if local edits stop it, stashing them is offered.
    pub switching: Option<String>,
    pub rebase_plan: Option<(String, Vec<RebaseTodoItem>)>,
    pub bisect_good: String,
    pub bisect_bad: String,
    pub preview: Option<(String, String)>,
    // metrics
    pub analytics: Option<Analytics>,
    pub analytics_head: Option<String>,
    pub analytics_loading: bool,
    pub analytics_error: Option<String>,
    pub range_days: i64,
    pub plot_freq: crisol::components::plot::PlotState,
    pub plot_heat: crisol::components::plot::PlotState,
    pub plot_churn: crisol::components::plot::PlotState,
    // operations
    pub running_ops: usize,
    pub last_failure: Option<OpOutcome>,
    pub last_refresh: Option<Instant>,
    pub missing: bool,
}

impl RepoView {
    pub fn new() -> Self {
        Self {
            range_days: 30,
            tree_view: false,
            ..Default::default()
        }
    }

    pub fn apply_default_tab(&mut self, dirty: bool) {
        if !self.tab_chosen {
            self.tab = if dirty {
                InspectorTab::Changes
            } else {
                InspectorTab::Commit
            };
            self.tab_chosen = true;
        }
    }

    pub fn log_query(&self, skip: usize) -> LogQuery {
        let opt = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
        let mut q = LogQuery {
            skip,
            limit: PAGE,
            first_parent: self.prefs.first_parent,
            current_branch_only: self.prefs.current_branch_only,
            hide_remotes: self.prefs.hide_remotes,
            include_stash: false,
            author: opt(&self.search_author),
            grep: None,
            path: opt(&self.search_path),
            revisions: Vec::new(),
            since: None,
            until: None,
            pickaxe: None,
            collapse_merged: self.prefs.collapse_merged,
        };
        if let Some(b) = &self.branch_filter {
            q.revisions.push(b.clone());
        }
        q
    }

    /// Rebuild graph rows + layout from `commits` (cheap: only on new pages).
    pub fn rebuild_layout(&mut self) {
        let dirty = self.status.as_ref().is_some_and(|s| s.is_dirty());
        let head = self.status.as_ref().and_then(|s| s.head_oid.clone());
        let mut rows = Vec::with_capacity(self.commits.len() + 1);
        if dirty && self.selected_filter_is_clear() {
            rows.push(GraphRow {
                id: WORKTREE_ROW.into(),
                parents: head.into_iter().collect(),
                commit: None,
                branches: Vec::new(),
            });
        }
        let known: std::collections::HashSet<&str> = self.commits.iter().map(|c| c.oid.as_str()).collect();
        for (i, c) in self.commits.iter().enumerate() {
            // With filters (first-parent / search) parents may be outside the list.
            let parents = if self.prefs.first_parent {
                c.parents.iter().take(1).cloned().collect()
            } else {
                c.parents.clone()
            };
            let parents = if self.log_done {
                parents
                    .into_iter()
                    .filter(|p| known.contains(p.as_str()))
                    .collect()
            } else {
                parents
            };
            rows.push(GraphRow {
                id: c.oid.clone(),
                parents,
                commit: Some(i),
                branches: c
                    .refs
                    .iter()
                    .filter_map(|r| match r {
                        git_core::RefLabel::HeadBranch(n)
                        | git_core::RefLabel::Local(n)
                        | git_core::RefLabel::Remote(n) => {
                            Some(n.rsplit_once('/').map(|x| x.1).unwrap_or(n).to_owned())
                        }
                        _ => None,
                    })
                    .collect(),
            });
        }
        let mut layout = GraphLayout::new();
        if self.prefs.stable_colors {
            for b in rows.iter().flat_map(|r| &r.branches) {
                layout.pin_color(b.clone(), git_graph::stable_color(b));
            }
        }
        layout.extend(&rows);
        self.rows = rows;
        self.layout = layout;
    }

    fn selected_filter_is_clear(&self) -> bool {
        self.search_author.trim().is_empty()
            && self.search_path.trim().is_empty()
            && self.branch_filter.is_none()
    }

    pub fn row_of(&self, oid: &str) -> Option<usize> {
        self.layout.row_of(oid)
    }

    pub fn head_row(&self) -> Option<usize> {
        let head = self.status.as_ref()?.head_oid.as_deref()?;
        self.row_of(head)
    }

    /// Rows matching the quick search (message / hash / author).
    pub fn matches(&self, row: usize) -> bool {
        let q = self.search.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        let Some(c) = self
            .rows
            .get(row)
            .and_then(|r| r.commit)
            .and_then(|i| self.commits.get(i))
        else {
            return false;
        };
        c.summary.to_lowercase().contains(&q)
            || c.oid.starts_with(&q)
            || c.author_name.to_lowercase().contains(&q)
    }

    /// Approximate heap bytes held by cached diffs (content + per-line overhead).
    pub fn diff_bytes(&self) -> usize {
        let files = self.diff.iter().flat_map(|(_, f)| f).chain(&self.details_files);
        files
            .flat_map(|f| &f.hunks)
            .flat_map(|h| &h.lines)
            .map(|l| l.content.len() + std::mem::size_of::<git_core::diff::DiffLine>())
            .sum()
    }

    /// Drop cached diffs (they are reloaded on demand).
    pub fn evict_diffs(&mut self) {
        self.diff = None;
        self.details_files = Vec::new();
        self.images.clear();
        self.images_loading.clear();
        self.selected_file = None;
    }

    /// Starts a fresh log load but keeps the current rows on screen until the first new
    /// page arrives, so refreshes after push/pull/fetch don't blank the graph.
    pub fn soft_reset_log(&mut self) {
        self.log_generation += 1;
        self.log_replace = true;
        self.log_done = false;
        self.log_loading = false;
        self.log_error = None;
    }

    pub fn reset_log(&mut self) {
        self.log_replace = false;
        self.commits.clear();
        self.rows.clear();
        self.layout = GraphLayout::new();
        self.log_generation += 1;
        self.log_done = false;
        self.log_loading = false;
        self.log_error = None;
    }
}
