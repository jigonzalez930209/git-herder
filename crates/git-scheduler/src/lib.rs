//! `git-scheduler`: every Git task in the application goes through one [`Scheduler`].
//!
//! * A fixed number of workers (`max_in_flight`, default **1**) drain four strict
//!   priority queues (`P0` interactive → `P3` heavy analytics).
//! * Two tasks for the same repository never run at the same time (per-repo lock).
//! * Tasks with the same coalescing key are merged while pending (newest job wins,
//!   highest priority wins).
//! * Every task has a [`CancelToken`]; a watchdog cancels tasks past their deadline and
//!   `P3` work can be preempted when interactive work arrives.
//! * [`CommandLog`] observes every `git` process (via `git_core::CommandObserver`) and
//!   tags it with the task's priority for the "Git Output" monitor.
mod worker;
#[allow(unused_imports)]
pub use worker::*;

mod log;

pub use git_core::CancelToken;
pub use log::{CommandLog, LoggedCommand};

use std::collections::{HashSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use parking_lot::{Condvar, Mutex};

pub type RepoId = u64;
pub type TaskId = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Priority {
    /// User-triggered (commit, checkout, open diff...).
    P0 = 0,
    /// Active project refresh.
    P1 = 1,
    /// Sidebar inventory of other projects.
    P2 = 2,
    /// Heavy analytics (disk scans, metrics).
    P3 = 3,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::P0, Priority::P1, Priority::P2, Priority::P3];
    pub fn label(self) -> &'static str {
        ["P0", "P1", "P2", "P3"][self as usize]
    }
}

type Job<T> = Box<dyn FnOnce(&CancelToken) -> T + Send + 'static>;

/// What to run.
pub struct TaskSpec<T> {
    pub repo: Option<RepoId>,
    pub priority: Priority,
    /// Pending tasks with the same key are merged.
    pub key: Option<String>,
    pub label: String,
    pub deadline: Option<Duration>,
    job: Job<T>,
}

impl<T> TaskSpec<T> {
    pub fn new(
        priority: Priority,
        label: impl Into<String>,
        job: impl FnOnce(&CancelToken) -> T + Send + 'static,
    ) -> Self {
        Self {
            repo: None,
            priority,
            key: None,
            label: label.into(),
            deadline: None,
            job: Box::new(job),
        }
    }
    pub fn repo(mut self, repo: RepoId) -> Self {
        self.repo = Some(repo);
        self
    }
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }
    pub fn deadline(mut self, d: Duration) -> Self {
        self.deadline = Some(d);
        self
    }
}

/// Result of a task.
#[derive(Debug)]
pub struct Completion<T> {
    pub id: TaskId,
    pub repo: Option<RepoId>,
    pub key: Option<String>,
    pub label: String,
    pub priority: Priority,
    /// `None` when the task was cancelled before it started.
    pub output: Option<T>,
    pub cancelled: bool,
    pub queued_for: Duration,
    pub ran_for: Duration,
}

struct Pending<T> {
    id: TaskId,
    spec: TaskSpec<T>,
    token: CancelToken,
    enqueued: Instant,
}

struct Running {
    id: TaskId,
    repo: Option<RepoId>,
    priority: Priority,
    key: Option<String>,
    label: String,
    token: CancelToken,
    started: Instant,
    deadline: Option<Duration>,
}

struct State<T> {
    queues: [VecDeque<Pending<T>>; 4],
    running: Vec<Running>,
    busy_repos: HashSet<RepoId>,
    next_id: TaskId,
    paused: bool,
    shutdown: bool,
    stats: Stats,
}

/// Counters exposed to the status bar and tests.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Stats {
    pub submitted: u64,
    pub coalesced: u64,
    pub completed: u64,
    pub cancelled: u64,
    pub timed_out: u64,
    pub max_running: usize,
}

/// Snapshot for the UI.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub pending: [usize; 4],
    pub running: Vec<(TaskId, Priority, String, Duration)>,
    /// Latest progress line per running task (network commands report percentages).
    pub progress: Vec<(TaskId, String)>,
    pub paused: bool,
    pub stats: Stats,
}

impl Snapshot {
    pub fn total_pending(&self) -> usize {
        self.pending.iter().sum()
    }
    /// e.g. `Git Queue: Idle (0)` / `Git Queue: status MyApi (3 pending)`.
    pub fn status_text(&self) -> String {
        match self.running.first() {
            None if self.paused => format!("Git Queue: Paused ({})", self.total_pending()),
            None => format!("Git Queue: Idle ({})", self.total_pending()),
            Some((_, p, label, _)) => format!(
                "Git Queue: {} {label} ({} pending)",
                p.label(),
                self.total_pending()
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    pub max_in_flight: usize,
    /// Cancel running `P3` work when `P0`/`P1` work is submitted.
    pub preempt_heavy: bool,
    pub default_deadline: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_in_flight: 1,
            preempt_heavy: true,
            default_deadline: Duration::from_secs(15 * 60),
        }
    }
}

struct Shared<T> {
    state: Mutex<State<T>>,
    cv: Condvar,
    tx: Sender<Completion<T>>,
    config: Config,
}

/// The orchestrator. Dropping it cancels everything and joins the workers.
pub struct Scheduler<T: Send + 'static> {
    shared: Arc<Shared<T>>,
    rx: Receiver<Completion<T>>,
    workers: Vec<JoinHandle<()>>,
    watchdog: Option<JoinHandle<()>>,
    stop_watchdog: Arc<AtomicBool>,
}

thread_local! {
    static CURRENT: std::cell::Cell<Option<(TaskId, Priority, Option<RepoId>)>> = const { std::cell::Cell::new(None) };
}

/// The task running on this thread (used by [`CommandLog`] to tag commands).
pub fn current_task() -> Option<(TaskId, Priority, Option<RepoId>)> {
    CURRENT.with(|c| c.get())
}

impl<T: Send + 'static> Scheduler<T> {
    pub fn new(config: Config) -> Self {
        let (tx, rx) = unbounded();
        let n = config.max_in_flight.max(1);
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                queues: Default::default(),
                running: Vec::new(),
                busy_repos: HashSet::new(),
                next_id: 1,
                paused: false,
                shutdown: false,
                stats: Stats::default(),
            }),
            cv: Condvar::new(),
            tx,
            config,
        });
        let workers = (0..n)
            .map(|i| {
                let s = shared.clone();
                std::thread::Builder::new()
                    .name(format!("git-worker-{i}"))
                    .spawn(move || worker(&s))
                    .expect("spawn worker")
            })
            .collect();
        let stop_watchdog = Arc::new(AtomicBool::new(false));
        let watchdog = {
            let s = shared.clone();
            let stop = stop_watchdog.clone();
            Some(
                std::thread::Builder::new()
                    .name("git-watchdog".into())
                    .spawn(move || {
                        while !stop.load(Ordering::SeqCst) {
                            std::thread::sleep(Duration::from_millis(25));
                            let mut st = s.state.lock();
                            let mut timed_out = 0;
                            for r in &st.running {
                                let limit = r.deadline.unwrap_or(s.config.default_deadline);
                                if r.started.elapsed() > limit && !r.token.is_cancelled() {
                                    tracing::warn!(task = r.id, label = %r.label, "task exceeded deadline; cancelling");
                                    r.token.cancel();
                                    timed_out += 1;
                                }
                            }
                            st.stats.timed_out += timed_out;
                        }
                    })
                    .expect("spawn watchdog"),
            )
        };
        Self {
            shared,
            rx,
            workers,
            watchdog,
            stop_watchdog,
        }
    }

    /// Submit a task. Returns its id (the existing id when coalesced).
    pub fn submit(&self, spec: TaskSpec<T>) -> TaskId {
        let mut st = self.shared.state.lock();
        st.stats.submitted += 1;
        if spec.priority <= Priority::P1 && self.shared.config.preempt_heavy {
            for r in st.running.iter().filter(|r| r.priority == Priority::P3) {
                r.token.cancel();
            }
        }
        if let Some(key) = &spec.key {
            let found = st.queues.iter().enumerate().find_map(|(qi, q)| {
                q.iter()
                    .position(|p| p.spec.key.as_deref() == Some(key))
                    .map(|pi| (qi, pi))
            });
            if let Some((qi, pi)) = found {
                st.stats.coalesced += 1;
                let mut old = st.queues[qi].remove(pi).expect("present");
                let id = old.id;
                let priority = old.spec.priority.min(spec.priority);
                old.spec = TaskSpec { priority, ..spec };
                st.queues[priority as usize].push_back(old);
                drop(st);
                self.shared.cv.notify_all();
                return id;
            }
        }
        let id = st.next_id;
        st.next_id += 1;
        let p = spec.priority as usize;
        st.queues[p].push_back(Pending {
            id,
            spec,
            token: CancelToken::new(),
            enqueued: Instant::now(),
        });
        drop(st);
        self.shared.cv.notify_all();
        id
    }

    /// Cancel a pending or running task.
    pub fn cancel(&self, id: TaskId) -> bool {
        let mut st = self.shared.state.lock();
        if let Some(r) = st.running.iter().find(|r| r.id == id) {
            r.token.cancel();
            return true;
        }
        for qi in 0..4 {
            if let Some(pos) = st.queues[qi].iter().position(|p| p.id == id) {
                let p = st.queues[qi].remove(pos).expect("present");
                st.stats.cancelled += 1;
                let _ = self.shared.tx.send(cancelled_completion(p));
                return true;
            }
        }
        false
    }

    /// Cancel every pending/running task matching the predicate (e.g. all `P3` of a repo).
    pub fn cancel_where(&self, f: impl Fn(Option<RepoId>, Priority, Option<&str>) -> bool) -> usize {
        let mut st = self.shared.state.lock();
        let mut n = 0;
        for r in st
            .running
            .iter()
            .filter(|r| f(r.repo, r.priority, r.key.as_deref()))
        {
            r.token.cancel();
            n += 1;
        }
        let mut removed = Vec::new();
        for q in st.queues.iter_mut() {
            let mut keep = VecDeque::new();
            while let Some(p) = q.pop_front() {
                if f(p.spec.repo, p.spec.priority, p.spec.key.as_deref()) {
                    removed.push(p);
                } else {
                    keep.push_back(p);
                }
            }
            *q = keep;
        }
        st.stats.cancelled += removed.len() as u64;
        n += removed.len();
        for p in removed {
            let _ = self.shared.tx.send(cancelled_completion(p));
        }
        n
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.state.lock().paused = paused;
        self.shared.cv.notify_all();
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = self.shared.state.lock();
        Snapshot {
            pending: [
                st.queues[0].len(),
                st.queues[1].len(),
                st.queues[2].len(),
                st.queues[3].len(),
            ],
            running: st
                .running
                .iter()
                .map(|r| (r.id, r.priority, r.label.clone(), r.started.elapsed()))
                .collect(),
            progress: st
                .running
                .iter()
                .filter_map(|r| r.token.progress().map(|p| (r.id, p)))
                .collect(),
            paused: st.paused,
            stats: st.stats.clone(),
        }
    }

    /// Non-blocking drain of finished tasks (call once per frame).
    pub fn poll(&self) -> Vec<Completion<T>> {
        self.rx.try_iter().collect()
    }

    pub fn recv_timeout(&self, d: Duration) -> Option<Completion<T>> {
        self.rx.recv_timeout(d).ok()
    }

    /// Returns the first running task belonging to `repo`, if any.
    pub fn running_for(&self, repo: RepoId) -> Option<(TaskId, Priority, String, Duration)> {
        let st = self.shared.state.lock();
        st.running
            .iter()
            .find(|r| r.repo == Some(repo))
            .map(|r| (r.id, r.priority, r.label.clone(), r.started.elapsed()))
    }

    pub fn is_idle(&self) -> bool {
        let st = self.shared.state.lock();
        st.running.is_empty() && st.queues.iter().all(VecDeque::is_empty)
    }

    /// True if a mutating/interactive (`P0`) task is running or queued (CloseGuard).
    pub fn has_interactive_work(&self) -> bool {
        let st = self.shared.state.lock();
        !st.queues[0].is_empty() || st.running.iter().any(|r| r.priority == Priority::P0)
    }

    /// Block until idle or `timeout` elapses (tests, shutdown).
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < timeout {
            if self.is_idle() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }
}

#[cfg(test)]
mod tests;
