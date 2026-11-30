//! Bridges the UI and the sequential Git scheduler. Every Git call made by the
//! application is submitted here as a task with a priority and a coalescing key.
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
    Status(ProjectId, Result<RepoStatus, String>),
    Info(ProjectId, Result<Box<RepoInfo>, String>),
    Log { repo: ProjectId, generation: u64, skip: usize, result: Result<Vec<Commit>, String> },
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
    Search(String, Vec<(ProjectId, Commit)>),
    Preview(ProjectId, String, Result<String, String>),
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
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Engine {
    pub fn new(journal: Journal, cache: Option<AnalyticsCache>, max_in_flight: usize) -> Self {
        let log = CommandLog::new(5_000);
        let (git, git_error) = match Git::discover() {
            Ok(g) => (Some(g.with_observer(Arc::new(log.clone()))), None),
            Err(e) => (None, Some(e.to_string())),
        };
        Self {
            git,
            git_error,
            sched: Scheduler::new(Config { max_in_flight: max_in_flight.max(1), ..Config::default() }),
            log,
            journal: Arc::new(Mutex::new(journal)),
            cache: cache.map(|c| Arc::new(Mutex::new(c))),
            analytics_max_commits: 50_000,
            timeout: Duration::from_secs(120),
        }
    }

    pub fn repo(&self, path: &Path) -> Option<Repo> {
        self.git.as_ref().map(|g| Repo::new(g.clone(), path))
    }

    pub fn poll(&self) -> Vec<Completion<Job>> {
        self.sched.poll()
    }

    fn submit(&self, id: Option<ProjectId>, prio: Priority, key: Option<String>, label: String, f: impl FnOnce(&CancelToken) -> Job + Send + 'static) -> Option<TaskId> {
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
        let Some(repo) = self.repo(path) else { return };
        let name = short_name(path);
        self.submit(Some(id), prio, Some(format!("status:{id}")), format!("status {name}"), move |c| {
            Job::Status(id, repo.status(c).map_err(err))
        });
    }

    pub fn refresh_info(&self, id: ProjectId, path: &Path, prio: Priority) {
        let Some(repo) = self.repo(path) else { return };
        let name = short_name(path);
        self.submit(Some(id), prio, Some(format!("info:{id}")), format!("refs {name}"), move |c| {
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
                    sparse: repo.config_get("core.sparseCheckout", c).ok().flatten().is_some_and(|v| v == "true"),
                    signing: repo.signing_info(c).unwrap_or_default(),
                    risky_config: repo.risky_local_config(c).unwrap_or_default(),
                    bisect_refs: repo.bisect_refs(c).unwrap_or_default(),
                    template: repo.commit_template(c),
                })
            })();
            Job::Info(id, r.map(Box::new).map_err(err))
        });
    }

    pub fn load_log(&self, id: ProjectId, path: &Path, query: LogQuery, generation: u64, prio: Priority) {
        let Some(repo) = self.repo(path) else { return };
        let skip = query.skip;
        self.submit(Some(id), prio, Some(format!("log:{id}:{skip}")), format!("log {} @{skip}", short_name(path)), move |c| {
            Job::Log { repo: id, generation, skip, result: repo.log(&query, c).map_err(err) }
        });
    }

    pub fn load_diff(&self, id: ProjectId, path: &Path, key: DiffKey, ignore_ws: bool) {
        let Some(repo) = self.repo(path) else { return };
        let k = key.clone();
        self.submit(Some(id), Priority::P0, Some(format!("diff:{id}")), format!("diff {}", short_name(path)), move |c| {
            let r = match &k {
                DiffKey::Unstaged(p) => repo.diff_worktree(Some(p), ignore_ws, c),
                DiffKey::Staged(p) => repo.diff_staged(Some(p), ignore_ws, c),
                DiffKey::Untracked(p) => repo.diff_untracked(p, c),
                DiffKey::Commit(oid) => repo.diff_commit(oid, c),
                DiffKey::Compare(a, b) => repo.diff_range(a, b.as_deref(), c),
            };
            Job::Diff(id, k, ignore_ws, r.map_err(err))
        });
    }

    pub fn load_details(&self, id: ProjectId, path: &Path, oid: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, Some(format!("details:{id}")), format!("show {}", &oid[..oid.len().min(7)]), move |c| {
            Job::Details(id, oid.clone(), repo.commit_details(&oid, c).map(Box::new).map_err(err))
        });
    }

    pub fn load_blame(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, Some(format!("blame:{id}")), format!("blame {file}"), move |c| {
            Job::Blame(id, file.clone(), repo.blame(&file, Some("HEAD"), c).map_err(err))
        });
    }

    pub fn load_history(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, Some(format!("history:{id}")), format!("history {file}"), move |c| {
            Job::History(id, file.clone(), repo.file_history(&file, 500, c).map_err(err))
        });
    }

    pub fn load_conflict(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, None, format!("conflict {file}"), move |c| {
            Job::Conflict(id, file.clone(), repo.conflict_versions(&file, c).map_err(err))
        });
    }

    pub fn load_rebase_plan(&self, id: ProjectId, path: &Path, base: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, None, "rebase plan".into(), move |c| {
            Job::RebasePlan(id, base.clone(), repo.rebase_plan(&base, c).map_err(err))
        });
    }

    pub fn preview(&self, id: ProjectId, path: &Path, what: &'static str) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(Some(id), Priority::P0, None, format!("preview {what}"), move |c| {
            let r = match what {
                "clean" => repo.clean_preview(false, c).map(|v| if v.is_empty() { "Nothing to clean".into() } else { v.join("\n") }),
                "clean-ignored" => repo.clean_preview(true, c).map(|v| v.join("\n")),
                "prune" => repo.prune_preview(c).map(|s| if s.trim().is_empty() { "No unreachable loose objects".into() } else { s }),
                _ => repo.count_objects(c).map(|v| v.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")),
            };
            Job::Preview(id, what.to_owned(), r.map_err(err))
        });
    }

    /// Heavy analytics at P3; served from cache when HEAD did not change.
    pub fn analytics(&self, id: ProjectId, path: &Path, force: bool, disk: bool, now: i64) {
        let Some(repo) = self.repo(path) else { return };
        let cache = self.cache.clone();
        let max = self.analytics_max_commits;
        self.submit(Some(id), Priority::P3, Some(format!("analytics:{id}")), format!("analytics {}", short_name(path)), move |c| {
            let head = repo.head_oid(c).ok().flatten().unwrap_or_default();
            if !force
                && let Some(cache) = &cache
                && let Ok(Some(json)) = cache.lock().get_fresh(id, "analytics", &head)
                && let Ok(a) = serde_json::from_str::<Analytics>(&json)
            {
                return Job::Analytics(id, head, Ok(Box::new(a)));
            }
            let r = (|| -> Result<Analytics, git_analytics::AnalyticsError> {
                let disk = if disk { Some(git_analytics::disk::analyze_disk(&repo, c)?) } else { None };
                let activity = git_analytics::activity::analyze_activity(&repo, max, c)?;
                let health = git_analytics::health::analyze_health(&repo, disk.as_ref(), now, c)?;
                Ok(Analytics { disk, activity, health, computed_at: now })
            })();
            if let (Ok(a), Some(cache)) = (&r, &cache)
                && let Ok(json) = serde_json::to_string(a)
            {
                let _ = cache.lock().put(id, "analytics", &head, &json);
            }
            Job::Analytics(id, head, r.map(Box::new).map_err(err))
        });
    }

    /// Run a user operation at P0, through the journal.
    pub fn run(&self, id: ProjectId, path: &Path, op: GitOp) -> Option<TaskId> {
        let repo = self.repo(path)?;
        let journal = self.journal.clone();
        let label = op.label();
        let network = op.is_network();
        self.submit(Some(id), Priority::P0, None, label, move |c| {
            let repo = Repo { background: true, ..repo };
            let _ = network;
            Job::Op(id, Box::new(run_op(&repo, &op, &journal, c)))
        })
    }

    /// Background network op for bulk actions (P2, sequential).
    pub fn run_background(&self, id: ProjectId, path: &Path, op: GitOp) -> Option<TaskId> {
        let repo = self.repo(path)?;
        let journal = self.journal.clone();
        self.submit(Some(id), Priority::P2, Some(format!("bulk:{id}:{}", op.label())), format!("{} {}", op.label(), short_name(path)), move |c| {
            Job::Op(id, Box::new(run_op(&repo, &op, &journal, c)))
        })
    }

    pub fn clone_repo(&self, url: String, dest: PathBuf, depth: Option<u32>, blobless: bool) -> Option<TaskId> {
        let git = self.git.clone()?;
        self.submit(None, Priority::P0, None, format!("clone {url}"), move |c| {
            Job::Clone(crate::ops::clone(&git, &url, &dest, depth, blobless, c).map(|r| r.root).map_err(err))
        })
    }

    pub fn scan_root(&self, root: PathBuf) {
        self.submit(None, Priority::P0, None, format!("scan {}", root.display()), move |c| {
            Job::Scan(git_analytics::disk::find_repositories(&root, 4, c))
        });
    }

    /// Resolve a dropped/added path to its repository top level.
    pub fn discover(&self, id: ProjectId, path: PathBuf) {
        let Some(git) = self.git.clone() else { return };
        self.submit(None, Priority::P0, None, "discover".into(), move |c| {
            Job::Discover(id, Repo::discover(git, &path, c).map(|r| r.root).map_err(err))
        });
    }

    /// Cross-repository commit search (sequential, P1).
    pub fn global_search(&self, query: String, repos: Vec<(ProjectId, PathBuf)>) {
        let Some(git) = self.git.clone() else { return };
        self.submit(None, Priority::P1, Some("global-search".into()), format!("search {query}"), move |c| {
            let mut out = Vec::new();
            for (id, path) in repos {
                if c.is_cancelled() {
                    break;
                }
                let repo = Repo::new(git.clone(), &path);
                let is_hash = query.len() >= 4 && query.chars().all(|ch| ch.is_ascii_hexdigit());
                let mut q = LogQuery::page(0, 50);
                if is_hash {
                    if let Ok(oid) = repo.rev_parse(&query, c)
                        && let Ok(mut v) = repo.log(&LogQuery { revisions: vec![oid], ..LogQuery::page(0, 1) }, c)
                    {
                        out.extend(v.drain(..).map(|cm| (id, cm)));
                    }
                    continue;
                }
                q.grep = Some(query.clone());
                if let Ok(v) = repo.log(&q, c) {
                    out.extend(v.into_iter().map(|cm| (id, cm)));
                }
                q.grep = None;
                q.author = Some(query.clone());
                if let Ok(v) = repo.log(&q, c) {
                    for cm in v {
                        if !out.iter().any(|(_, o)| o.oid == cm.oid) {
                            out.push((id, cm));
                        }
                    }
                }
            }
            out.sort_by(|a, b| b.1.committer_time.cmp(&a.1.committer_time));
            out.truncate(300);
            Job::Search(query.clone(), out)
        });
    }

    /// Opt-in update check: `git ls-remote --tags` on the project repository (no HTTP client).
    pub fn check_update(&self, current: &'static str) {
        let Some(git) = self.git.clone() else { return };
        self.submit(None, Priority::P2, Some("update-check".into()), "update check".into(), move |c| {
            let cmd = GitCommand::network(std::env::temp_dir())
                .args(["ls-remote", "--tags", "--refs", crate::REPOSITORY_URL])
                .timeout(Duration::from_secs(20));
            let r = git.run(&cmd, c).map_err(err).map(|o| crate::update::newer_version(current, &o.stdout_str()));
            Job::UpdateCheck(r)
        });
    }
}

fn short_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}
