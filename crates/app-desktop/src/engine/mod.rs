//! Bridges the UI and the sequential Git scheduler. Every Git call made by the
//! application is submitted here as a task with a priority and a coalescing key.
mod ai;
mod background;
pub mod forge;
mod history;
pub mod radar;
mod reader;
pub use reader::FORCE_ENV;
mod safety;
pub mod semantic;
mod simulate;
pub mod workspace;
pub use history::REFLOG_LIMIT;
pub use safety::HooksInfo;
mod images;
pub use images::{ImagePair, is_image};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use git_analytics::activity::Activity;
use git_analytics::disk::DiskUsage;
use git_analytics::health::Health;
use git_core::blame::BlameLine;
use git_core::diff::FileDiff;
use git_core::log::LogQuery;
use git_core::repo::CommitDetails;
use git_core::*;
use git_ops_journal::Journal;
use git_scheduler::{CommandLog, Completion, Config, Priority, Scheduler, TaskId, TaskSpec};
use parking_lot::Mutex;
use repo_store::{AnalyticsCache, ProjectId};
use serde::{Deserialize, Serialize};

use crate::ops::{GitOp, OpOutcome, run_op};

/// A search across every repository.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchSpec {
    pub text: String,
    /// Search the changes' content (pickaxe, `git log -S`) instead of messages, authors
    /// and hashes.
    pub content: bool,
    /// Only commits touching this path.
    pub path: Option<String>,
}

/// Branches, tags, stashes... everything shown in the resource views.
#[derive(Clone, Debug, Default)]
pub struct RepoInfo {
    pub branches: Vec<Branch>,
    pub tags: Vec<Tag>,
    pub stashes: Vec<Stash>,
    pub remotes: Vec<Remote>,
    pub worktrees: Vec<Worktree>,
    pub submodules: Vec<Submodule>,
    pub lfs: bool,
    pub shallow: bool,
    pub sparse: bool,
    pub signing: SigningInfo,
    pub risky_config: Vec<(String, String)>,
    pub bisect_refs: Vec<(String, String)>,
    pub template: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Analytics {
    pub disk: Option<DiskUsage>,
    pub activity: Activity,
    pub health: Health,
    pub computed_at: i64,
}

/// Which diff a request is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DiffKey {
    Unstaged(String),
    Staged(String),
    Untracked(String),
    Commit(String),
    Compare(String, Option<String>),
}

/// Results delivered back to the UI thread.
#[derive(Debug)]
pub enum Job {
    /// A risky operation simulated in a sandbox: its exact result.
    Simulation(
        ProjectId,
        Box<GitOp>,
        Result<crate::ops::sandbox::SimReport, String>,
    ),
    Deps(Vec<crate::workspace::deps::Edge>),
    Snapshot(repo_store::WorkspaceSnapshot),
    SnapshotDiff(String, String, Vec<crate::workspace::snapshot::RepoDiff>),
    AtDate(i64, workspace::AtDate),
    ReleasePlan(String, workspace::ReleasePlan),
    /// A multi-repository action finished: (label, per-repository result).
    Multi(String, workspace::MultiResult),
    /// Semantic summary of a commit.
    Semantic(ProjectId, String, Result<Vec<git_semantic::FileChanges>, String>),
    Symbols(ProjectId, Result<semantic::FileSymbols, String>),
    Radar(ProjectId, Result<radar::RadarReport, String>),
    /// A rehearsed rebase onto a target: (steps, the step that would stop).
    Rehearsal(ProjectId, String, radar::Rehearsal),
    /// An AI assistant answer (and a note on what was not sent).
    Ai(
        ProjectId,
        crate::ai::AiTask,
        Result<(String, Option<String>), String>,
    ),
    Reflog(ProjectId, Result<Vec<git_core::repo::ReflogEntry>, String>),
    RangeDiff(ProjectId, Result<Vec<git_core::repo::RangeDiffEntry>, String>),
    Hooks(ProjectId, Result<HooksInfo, String>),
    /// Secret scan before a commit / push: the operation and what was found.
    Preflight(
        ProjectId,
        Box<GitOp>,
        Result<Vec<crate::ops::secrets::Finding>, String>,
    ),
    Lfs(ProjectId, Box<crate::state::LfsState>),
    /// Directory listing at a commit: (rev, dir, entries).
    Tree(
        ProjectId,
        String,
        String,
        Result<Vec<git_core::repo::TreeEntry>, String>,
    ),
    /// A file written from a commit (and whether to open it).
    Exported(Result<PathBuf, String>, bool),
    /// Pull requests and CI of a repository.
    Forge(ProjectId, Box<crate::forge::ForgeData>),
    /// Result of creating / checking out a pull request (message or error).
    ForgeAction(ProjectId, Result<String, String>),
    Status(ProjectId, Result<RepoStatus, String>),
    Info(ProjectId, Result<Box<RepoInfo>, String>),
    Log {
        repo: ProjectId,
        generation: u64,
        skip: usize,
        result: Result<Vec<Commit>, String>,
    },
    Diff(ProjectId, DiffKey, bool, Result<Vec<FileDiff>, String>),
    Details(ProjectId, String, Result<Box<CommitDetails>, String>),
    Blame(ProjectId, String, Result<Vec<BlameLine>, String>),
    History(ProjectId, String, Result<Vec<Commit>, String>),
    Analytics(ProjectId, String, Result<Box<Analytics>, String>),
    Op(ProjectId, Box<OpOutcome>),
    Clone(Result<PathBuf, String>),
    Scan(Vec<PathBuf>),
    Conflict(ProjectId, String, Result<[Option<String>; 3], String>),
    RebasePlan(ProjectId, String, Result<Vec<RebaseTodoItem>, String>),
    Search(SearchSpec, Vec<(ProjectId, Commit)>),
    /// The user's own commits in every repository since a time (activity timeline).
    Activity(i64, Vec<(ProjectId, Commit)>),
    Preview(ProjectId, String, Result<String, String>),
    Images(ProjectId, Result<Box<ImagePair>, String>),
    Warnings(ProjectId, Vec<crate::ops::CommitWarning>),
    UpdateCheck(Result<Option<String>, String>),
    Discover(ProjectId, Result<PathBuf, String>),
}

pub struct Engine {
    pub git: Option<Git>,
    pub git_error: Option<String>,
    pub sched: Scheduler<Job>,
    pub log: CommandLog,
    pub journal: Arc<Mutex<Journal>>,
    pub cache: Option<Arc<Mutex<AnalyticsCache>>>,
    pub analytics_max_commits: usize,
    pub timeout: Duration,
    /// Repositories the user trusts: their own config (filters, hooks, textconv, …) may
    /// run programs. Every other repository runs Git with that config neutralised.
    pub trusted: std::collections::HashSet<PathBuf>,
    /// Parsed symbols by blob id (Semantic Git).
    pub symbols: semantic::SymbolCache,
    /// Empty folder used as `core.hooksPath` for untrusted repositories.
    pub no_hooks_dir: PathBuf,
    /// Open repositories of the built-in reader (read-only mode).
    gix: reader::GixCache,
}

fn err(e: GitError) -> String {
    match e {
        GitError::NeedsGit(_) => crate::i18n::t("error.needs_git").to_owned(),
        e => e.to_string(),
    }
}

impl Engine {
    pub fn new(journal: Journal, cache: Option<AnalyticsCache>, max_in_flight: usize) -> Self {
        let log = CommandLog::new(5_000);
        let (git, git_error) = if reader::forced() {
            (None, None)
        } else {
            match Git::discover() {
                Ok(g) => (Some(g.with_observer(Arc::new(log.clone()))), None),
                Err(e) => (None, Some(e.to_string())),
            }
        };
        Self {
            git,
            git_error,
            sched: Scheduler::new(Config {
                max_in_flight: max_in_flight.max(1),
                ..Config::default()
            }),
            log,
            journal: Arc::new(Mutex::new(journal)),
            cache: cache.map(|c| Arc::new(Mutex::new(c))),
            analytics_max_commits: 50_000,
            timeout: Duration::from_secs(120),
            trusted: Default::default(),
            symbols: Default::default(),
            no_hooks_dir: std::env::temp_dir().join("git-herder-no-hooks"),
            gix: Default::default(),
        }
    }

    pub fn repo(&self, path: &Path) -> Option<Repo> {
        self.git
            .as_ref()
            .map(|g| self.apply_trust(Repo::new(g.clone(), path)))
    }

    /// Untrusted unless the user trusted this repository ([`git_core::repo::trust`]).
    pub fn apply_trust(&self, repo: Repo) -> Repo {
        if self.trusted.contains(&repo.root) {
            repo
        } else {
            repo.untrusted(self.untrusted_policy())
        }
    }

    pub fn untrusted_policy(&self) -> git_core::repo::trust::UntrustedPolicy {
        git_core::repo::trust::UntrustedPolicy {
            hooks_dir: self.no_hooks_dir.clone(),
        }
    }

    pub fn poll(&self) -> Vec<Completion<Job>> {
        self.sched.poll()
    }

    fn submit(
        &self,
        id: Option<ProjectId>,
        prio: Priority,
        key: Option<String>,
        label: String,
        f: impl FnOnce(&CancelToken) -> Job + Send + 'static,
    ) -> Option<TaskId> {
        let mut spec = TaskSpec::new(prio, label, f);
        if let Some(id) = id {
            spec = spec.repo(id);
        }
        if let Some(k) = key {
            spec = spec.key(k);
        }
        Some(self.sched.submit(spec))
    }

    pub fn refresh_status(&self, id: ProjectId, path: &Path, prio: Priority) {
        let Some(repo) = self.reader(path) else { return };
        let name = short_name(path);
        self.submit(
            Some(id),
            prio,
            Some(format!("status:{id}")),
            format!("status {name}"),
            move |c| Job::Status(id, repo.status(c).map_err(err)),
        );
    }

    pub fn refresh_info(&self, id: ProjectId, path: &Path, prio: Priority) {
        let Some(repo) = self.repo(path) else {
            return self.refresh_info_read_only(id, path, prio);
        };
        let name = short_name(path);
        self.submit(
            Some(id),
            prio,
            Some(format!("info:{id}")),
            format!("refs {name}"),
            move |c| {
                let r = (|| -> Result<RepoInfo, GitError> {
                    Ok(RepoInfo {
                        branches: repo.branches(c)?,
                        tags: repo.tags(c)?,
                        stashes: repo.stashes(c)?,
                        remotes: repo.remotes(c)?,
                        worktrees: repo.worktrees(c).unwrap_or_default(),
                        submodules: repo.submodules(c).unwrap_or_default(),
                        lfs: repo.uses_lfs(),
                        shallow: repo.is_shallow(c).unwrap_or(false),
                        sparse: repo
                            .config_get("core.sparseCheckout", c)
                            .ok()
                            .flatten()
                            .is_some_and(|v| v == "true"),
                        signing: repo.signing_info(c).unwrap_or_default(),
                        risky_config: repo.risky_local_config(c).unwrap_or_default(),
                        bisect_refs: repo.bisect_refs(c).unwrap_or_default(),
                        template: repo.commit_template(c),
                    })
                })();
                Job::Info(id, r.map(Box::new).map_err(err))
            },
        );
    }

    pub fn load_log(&self, id: ProjectId, path: &Path, query: LogQuery, generation: u64, prio: Priority) {
        let Some(repo) = self.reader(path) else { return };
        let skip = query.skip;
        self.submit(
            Some(id),
            prio,
            Some(format!("log:{id}:{skip}")),
            format!("log {} @{skip}", short_name(path)),
            move |c| Job::Log {
                repo: id,
                generation,
                skip,
                result: repo.log(&query, c).map_err(err),
            },
        );
    }

    pub fn load_diff(&self, id: ProjectId, path: &Path, key: DiffKey, ignore_ws: bool) {
        let Some(reader) = self.reader(path) else { return };
        let cli = self.repo(path);
        let k = key.clone();
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("diff:{id}")),
            format!("diff {}", short_name(path)),
            move |c| {
                let r = match &k {
                    DiffKey::Unstaged(p) => reader.diff_worktree(Some(p), ignore_ws, c),
                    DiffKey::Staged(p) => reader.diff_staged(Some(p), ignore_ws, c),
                    DiffKey::Untracked(p) => reader.diff_untracked(p, c),
                    DiffKey::Commit(oid) => reader.diff_commit(oid, c),
                    DiffKey::Compare(a, b) => match &cli {
                        Some(repo) => repo.diff_range(a, b.as_deref(), c),
                        None => Err(GitError::NeedsGit("compare".into())),
                    },
                };
                Job::Diff(id, k, ignore_ws, r.map_err(err))
            },
        );
    }

    pub fn load_details(&self, id: ProjectId, path: &Path, oid: String) {
        let Some(repo) = self.reader(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("details:{id}")),
            format!("show {}", &oid[..oid.len().min(7)]),
            move |c| {
                Job::Details(
                    id,
                    oid.clone(),
                    repo.commit_details(&oid, c).map(Box::new).map_err(err),
                )
            },
        );
    }

    pub fn load_blame(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("blame:{id}")),
            format!("blame {file}"),
            move |c| Job::Blame(id, file.clone(), repo.blame(&file, Some("HEAD"), c).map_err(err)),
        );
    }

    pub fn load_history(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            Some(format!("history:{id}")),
            format!("history {file}"),
            move |c| Job::History(id, file.clone(), repo.file_history(&file, 500, c).map_err(err)),
        );
    }

    pub fn load_conflict(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            None,
            format!("conflict {file}"),
            move |c| Job::Conflict(id, file.clone(), repo.conflict_versions(&file, c).map_err(err)),
        );
    }

    pub fn load_rebase_plan(&self, id: ProjectId, path: &Path, base: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, None, "rebase plan".into(), move |c| {
            Job::RebasePlan(id, base.clone(), repo.rebase_plan(&base, c).map_err(err))
        });
    }

    pub fn preview(&self, id: ProjectId, path: &Path, what: &'static str) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P0,
            None,
            format!("preview {what}"),
            move |c| {
                let r = match what {
                    "clean" => repo.clean_preview(false, c).map(|v| {
                        if v.is_empty() {
                            "Nothing to clean".into()
                        } else {
                            v.join("\n")
                        }
                    }),
                    "clean-ignored" => repo.clean_preview(true, c).map(|v| v.join("\n")),
                    "large" => repo.largest_history_blobs(20, c).map(|v| {
                        let mut s: String = v
                            .iter()
                            .map(|b| format!("{:>10}  {}", crate::ui::bytes(b.size), b.path))
                            .collect::<Vec<_>>()
                            .join("\n");
                        if let Some(top) = v.first() {
                            s.push_str(&format!(
                                "\n\nThese stay in every clone even if deleted today. Removing one rewrites the \
                                 history (new commit hashes; everyone must re-clone), e.g. with git-filter-repo:\n\n  \
                                 git filter-repo --invert-paths --path {}\n\nGit Herder does not run it for you.",
                                crate::ops::shell_quote(&top.path)
                            ));
                        }
                        s
                    }),
                    "maintenance-start" => Ok("Registers this repository for Git's scheduled background maintenance \
                        (git maintenance start): hourly prefetch, daily loose-object and commit-graph upkeep, run \
                        by your system's scheduler (cron, launchd or Task Scheduler). Undo with Stop background \
                        maintenance."
                        .to_owned()),
                    "maintenance-stop" => Ok("Removes this repository from Git's scheduled maintenance \
                        (git maintenance unregister)."
                        .to_owned()),
                    "prune" => repo.prune_preview(c).map(|s| {
                        if s.trim().is_empty() {
                            "No unreachable loose objects".into()
                        } else {
                            s
                        }
                    }),
                    _ => repo.count_objects(c).map(|v| {
                        v.iter()
                            .map(|(k, v)| format!("{k}: {v}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    }),
                };
                Job::Preview(id, what.to_owned(), r.map_err(err))
            },
        );
    }
}

fn short_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}
