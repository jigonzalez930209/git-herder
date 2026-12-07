//! The worker thread loop and queue selection.
use super::*;

pub(crate) fn cancelled_completion<T>(p: Pending<T>) -> Completion<T> {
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

pub(crate) fn worker<T: Send + 'static>(s: &Shared<T>) {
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
                        key: p.spec.key.clone(),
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
        let Pending {
            id,
            spec,
            token,
            enqueued,
        } = pending;
        let TaskSpec {
            repo,
            priority,
            key,
            job,
            ..
        } = spec;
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
        let _ = s.tx.send(Completion {
            id,
            repo,
            key,
            label,
            priority,
            output,
            cancelled,
            queued_for,
            ran_for: start.elapsed(),
        });
    }
}

/// Highest-priority, oldest task whose repository is not busy.
pub(crate) fn take_next<T>(st: &mut State<T>) -> Option<Pending<T>> {
    for qi in 0..4 {
        let busy = &st.busy_repos;
        if let Some(pos) = st.queues[qi]
            .iter()
            .position(|p| p.spec.repo.is_none_or(|r| !busy.contains(&r)))
        {
            return st.queues[qi].remove(pos);
        }
    }
    None
}
