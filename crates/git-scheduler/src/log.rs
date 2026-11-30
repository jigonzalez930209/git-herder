use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use git_core::{CommandObserver, CommandRecord};
use parking_lot::Mutex;

use crate::{Priority, RepoId, current_task};

/// A command as shown in the Git Output monitor.
#[derive(Clone, Debug)]
pub struct LoggedCommand {
    pub record: CommandRecord,
    pub priority: Option<Priority>,
    pub repo: Option<RepoId>,
    pub task: Option<u64>,
    pub running: bool,
}

/// Ring buffer of executed commands + live concurrency gauge. Install it with
/// `Git::with_observer(log.clone())`.
#[derive(Clone)]
pub struct CommandLog {
    inner: Arc<Inner>,
}

struct Inner {
    entries: Mutex<VecDeque<LoggedCommand>>,
    capacity: usize,
    concurrent: AtomicUsize,
    max_concurrent: AtomicUsize,
    total: AtomicUsize,
    failures: AtomicUsize,
    generation: AtomicUsize,
}

impl CommandLog {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Arc::new(Inner {
                entries: Mutex::new(VecDeque::with_capacity(capacity)),
                capacity,
                concurrent: AtomicUsize::new(0),
                max_concurrent: AtomicUsize::new(0),
                total: AtomicUsize::new(0),
                failures: AtomicUsize::new(0),
                generation: AtomicUsize::new(0),
            }),
        }
    }
    pub fn entries(&self) -> Vec<LoggedCommand> {
        self.inner.entries.lock().iter().cloned().collect()
    }
    /// Changes whenever an entry is added or updated (cheap UI invalidation).
    pub fn generation(&self) -> usize {
        self.inner.generation.load(Ordering::Relaxed)
    }
    /// Number of `git` processes alive right now.
    pub fn concurrent(&self) -> usize {
        self.inner.concurrent.load(Ordering::SeqCst)
    }
    /// The most `git` processes ever alive at once (startup stress gate: must be 1).
    pub fn max_concurrent(&self) -> usize {
        self.inner.max_concurrent.load(Ordering::SeqCst)
    }
    pub fn total(&self) -> usize {
        self.inner.total.load(Ordering::SeqCst)
    }
    pub fn failures(&self) -> usize {
        self.inner.failures.load(Ordering::SeqCst)
    }
    pub fn clear(&self) {
        self.inner.entries.lock().clear();
        self.inner.generation.fetch_add(1, Ordering::Relaxed);
    }
}

impl CommandObserver for CommandLog {
    fn started(&self, record: &CommandRecord) {
        let now = self.inner.concurrent.fetch_add(1, Ordering::SeqCst) + 1;
        self.inner.max_concurrent.fetch_max(now, Ordering::SeqCst);
        self.inner.total.fetch_add(1, Ordering::SeqCst);
        let task = current_task();
        let mut e = self.inner.entries.lock();
        if e.len() == self.inner.capacity {
            e.pop_front();
        }
        e.push_back(LoggedCommand {
            record: record.clone(),
            priority: task.map(|t| t.1),
            repo: task.and_then(|t| t.2),
            task: task.map(|t| t.0),
            running: true,
        });
        self.inner.generation.fetch_add(1, Ordering::Relaxed);
    }

    fn finished(&self, record: &CommandRecord) {
        self.inner.concurrent.fetch_sub(1, Ordering::SeqCst);
        if record.exit_code != Some(0) {
            self.inner.failures.fetch_add(1, Ordering::SeqCst);
        }
        let mut e = self.inner.entries.lock();
        if let Some(entry) = e.iter_mut().rev().find(|x| x.record.id == record.id) {
            entry.record = record.clone();
            entry.running = false;
        }
        self.inner.generation.fetch_add(1, Ordering::Relaxed);
    }
}
