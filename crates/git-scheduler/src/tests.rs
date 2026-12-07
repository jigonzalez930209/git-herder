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
    for (p, n) in [
        (Priority::P3, 1),
        (Priority::P2, 2),
        (Priority::P0, 3),
        (Priority::P2, 4),
        (Priority::P1, 5),
    ] {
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
        assert_eq!(
            s.submit(TaskSpec::new(Priority::P2, "status", |_| 2).key("status:1")),
            a
        );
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
    let s: Scheduler<()> = Scheduler::new(Config {
        max_in_flight: 4,
        ..Config::default()
    });
    let active = Arc::new(AtomicUsize::new(0));
    let violations = Arc::new(AtomicUsize::new(0));
    for _ in 0..40 {
        let (a, v) = (active.clone(), violations.clone());
        s.submit(
            TaskSpec::new(Priority::P2, "x", move |_| {
                if a.fetch_add(1, Ordering::SeqCst) > 0 {
                    v.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(1));
                a.fetch_sub(1, Ordering::SeqCst);
            })
            .repo(7),
        );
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

#[test]
fn cancel_where_passes_key_for_running_tasks() {
    let s = sched();
    let (tx, rx) = std::sync::mpsc::channel();
    s.submit(
        TaskSpec::new(Priority::P1, "keyed", move |t| {
            let _ = tx.send(());
            while !t.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            1
        })
        .key("my-running-key"),
    );
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let cancelled = s.cancel_where(|_, _, k| k == Some("my-running-key"));
    assert_eq!(cancelled, 1);
    let c = s.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(c.cancelled);
}
