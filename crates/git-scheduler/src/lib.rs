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
    pub fn new(priority: Priority, label: impl Into<String>, job: impl FnOnce(&CancelToken) -> T + Send + 'static) -> Self {
        Self { repo: None, priority, key: None, label: label.into(), deadline: None, job: Box::new(job) }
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
            Some((_, p, label, _)) => format!("Git Queue: {} {label} ({} pending)", p.label(), self.total_pending()),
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
        Self { max_in_flight: 1, preempt_heavy: true, default_deadline: Duration::from_secs(15 * 60) }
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
        Self { shared, rx, workers, watchdog, stop_watchdog }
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
                q.iter().position(|p| p.spec.key.as_deref() == Some(key)).map(|pi| (qi, pi))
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
        st.queues[p].push_back(Pending { id, spec, token: CancelToken::new(), enqueued: Instant::now() });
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
        for r in st.running.iter().filter(|r| f(r.repo, r.priority, None)) {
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
            pending: [st.queues[0].len(), st.queues[1].len(), st.queues[2].len(), st.queues[3].len()],
            running: st.running.iter().map(|r| (r.id, r.priority, r.label.clone(), r.started.elapsed())).collect(),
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

fn cancelled_completion<T>(p: Pending<T>) -> Completion<T> {
    Completion {
        id: p.id,
        repo: p.spec.repo,
        key: p.spec.key,
        label: p.spec.label,
        priority: p.spec.priority,
        output: None,
        cancelled: true,
        queued_for: p.enqueued.elapsed(),
        ran_for: Duration::ZERO,
    }
}

impl<T: Send + 'static> Drop for Scheduler<T> {
    fn drop(&mut self) {
        {
            let mut st = self.shared.state.lock();
            st.shutdown = true;
            for r in &st.running {
                r.token.cancel();
            }
            for q in st.queues.iter_mut() {
                q.clear();
            }
        }
        self.shared.cv.notify_all();
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
        self.stop_watchdog.store(true, Ordering::SeqCst);
        if let Some(w) = self.watchdog.take() {
            let _ = w.join();
        }
    }
}

fn worker<T: Send + 'static>(s: &Shared<T>) {
    loop {
        let (pending, label) = {
            let mut st = s.state.lock();
            loop {
                if st.shutdown {
                    return;
                }
                if !st.paused
                    && let Some(p) = take_next(&mut st)
                {
                    let label = p.spec.label.clone();
                    if let Some(repo) = p.spec.repo {
                        st.busy_repos.insert(repo);
                    }
                    st.running.push(Running {
                        id: p.id,
                        repo: p.spec.repo,
                        priority: p.spec.priority,
                        label: label.clone(),
                        token: p.token.clone(),
                        started: Instant::now(),
                        deadline: p.spec.deadline,
                    });
                    st.stats.max_running = st.stats.max_running.max(st.running.len());
                    break (p, label);
                }
                s.cv.wait(&mut st);
            }
        };
        let Pending { id, spec, token, enqueued } = pending;
        let TaskSpec { repo, priority, key, job, .. } = spec;
        let queued_for = enqueued.elapsed();
        let start = Instant::now();
        CURRENT.with(|c| c.set(Some((id, priority, repo))));
        let output = if token.is_cancelled() {
            None
        } else {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&token))) {
                Ok(v) => Some(v),
                Err(_) => {
                    tracing::error!(task = id, %label, "task panicked");
                    None
                }
            }
        };
        CURRENT.with(|c| c.set(None));
        let cancelled = token.is_cancelled();
        {
            let mut st = s.state.lock();
            st.running.retain(|r| r.id != id);
            if let Some(r) = repo {
                st.busy_repos.remove(&r);
            }
            if cancelled {
                st.stats.cancelled += 1;
            } else {
                st.stats.completed += 1;
            }
        }
        s.cv.notify_all();
        let _ = s.tx.send(Completion { id, repo, key, label, priority, output, cancelled, queued_for, ran_for: start.elapsed() });
    }
}

/// Highest-priority, oldest task whose repository is not busy.
fn take_next<T>(st: &mut State<T>) -> Option<Pending<T>> {
    for qi in 0..4 {
        let busy = &st.busy_repos;
        if let Some(pos) = st.queues[qi].iter().position(|p| p.spec.repo.is_none_or(|r| !busy.contains(&r))) {
            return st.queues[qi].remove(pos);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn sched() -> Scheduler<u32> {
        Scheduler::new(Config::default())
    }

    #[test]
    fn runs_by_priority_then_fifo() {
        let s = sched();
        s.set_paused(true);
        let order = Arc::new(Mutex::new(Vec::new()));
        for (p, n) in [(Priority::P3, 1), (Priority::P2, 2), (Priority::P0, 3), (Priority::P2, 4), (Priority::P1, 5)] {
            let o = order.clone();
            s.submit(TaskSpec::new(p, format!("t{n}"), move |_| {
                o.lock().push(n);
                n
            }));
        }
        assert_eq!(s.snapshot().pending, [1, 1, 2, 1]);
        s.set_paused(false);
        assert!(s.wait_idle(Duration::from_secs(5)));
        assert_eq!(*order.lock(), vec![3, 5, 2, 4, 1]);
        assert_eq!(s.poll().len(), 5);
    }

    #[test]
    fn coalesces_by_key_and_raises_priority() {
        let s = sched();
        s.set_paused(true);
        let a = s.submit(TaskSpec::new(Priority::P2, "status", |_| 1).key("status:1"));
        for _ in 0..200 {
            assert_eq!(s.submit(TaskSpec::new(Priority::P2, "status", |_| 2).key("status:1")), a);
        }
        s.submit(TaskSpec::new(Priority::P1, "status", |_| 3).key("status:1"));
        let snap = s.snapshot();
        assert_eq!(snap.pending, [0, 1, 0, 0]);
        assert_eq!(snap.stats.coalesced, 201);
        s.set_paused(false);
        let c = s.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(c.output, Some(3));
    }

    #[test]
    fn never_runs_two_tasks_of_the_same_repo_concurrently() {
        let s: Scheduler<()> = Scheduler::new(Config { max_in_flight: 4, ..Config::default() });
        let active = Arc::new(AtomicUsize::new(0));
        let violations = Arc::new(AtomicUsize::new(0));
        for _ in 0..40 {
            let (a, v) = (active.clone(), violations.clone());
            s.submit(TaskSpec::new(Priority::P2, "x", move |_| {
                if a.fetch_add(1, Ordering::SeqCst) > 0 {
                    v.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(1));
                a.fetch_sub(1, Ordering::SeqCst);
            })
            .repo(7));
        }
        assert!(s.wait_idle(Duration::from_secs(10)));
        assert_eq!(violations.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cancellation_and_preemption() {
        let s = sched();
        let started = Arc::new(AtomicBool::new(false));
        let st2 = started.clone();
        let heavy = s.submit(TaskSpec::new(Priority::P3, "disk scan", move |t| {
            st2.store(true, Ordering::SeqCst);
            while !t.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            0
        }));
        while !started.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(1));
        }
        let t0 = Instant::now();
        let pending = s.submit(TaskSpec::new(Priority::P2, "later", |_| 9));
        assert!(s.cancel(pending));
        s.submit(TaskSpec::new(Priority::P0, "commit", |_| 1));
        let mut got = Vec::new();
        while got.len() < 3 {
            got.push(s.recv_timeout(Duration::from_secs(5)).unwrap());
        }
        let h = got.iter().find(|c| c.id == heavy).unwrap();
        assert!(h.cancelled);
        assert!(t0.elapsed() < Duration::from_millis(50), "{:?}", t0.elapsed());
        assert!(got.iter().any(|c| c.label == "commit" && c.output == Some(1)));
    }

    #[test]
    fn watchdog_cancels_overdue_tasks_and_panics_are_contained() {
        let s = sched();
        s.submit(
            TaskSpec::new(Priority::P1, "stuck", |t| {
                while !t.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                0
            })
            .deadline(Duration::from_millis(50)),
        );
        let c = s.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(c.cancelled);
        assert_eq!(s.snapshot().stats.timed_out, 1);
        s.submit(TaskSpec::new(Priority::P1, "boom", |_| panic!("boom")));
        let c = s.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(c.output.is_none());
        s.submit(TaskSpec::new(Priority::P1, "after", |_| 5));
        assert_eq!(s.recv_timeout(Duration::from_secs(5)).unwrap().output, Some(5));
    }

    #[test]
    fn status_text() {
        let s = sched();
        assert_eq!(s.snapshot().status_text(), "Git Queue: Idle (0)");
    }
}
