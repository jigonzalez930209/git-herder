//! Phase 1 gate: opening 50 real repositories never runs more than one `git` at a time.
use std::sync::Arc;
use std::time::{Duration, Instant};

use git_core::{Git, Repo, RepoStatus};
use git_scheduler::{CommandLog, Config, Priority, Scheduler, TaskSpec};
use test_fixtures::{TestRepo, hermetic_env};

#[test]
fn fifty_repos_startup_is_strictly_sequential() {
    hermetic_env();
    let repos: Vec<TestRepo> = (0..50)
        .map(|i| {
            let mut r = TestRepo::new();
            r.commit_file("a.txt", "a", "init");
            if i % 3 == 0 {
                r.write("dirty.txt", "x");
            }
            r
        })
        .collect();
    let log = CommandLog::new(10_000);
    let git = Git::discover().unwrap().with_observer(Arc::new(log.clone()));
    let sched: Scheduler<Result<RepoStatus, String>> = Scheduler::new(Config::default());
    // Queue the whole startup burst before the worker may pick anything, so
    // coalescing is deterministic (otherwise the first submit can start running).
    sched.set_paused(true);
    let start = Instant::now();
    for (i, r) in repos.iter().enumerate() {
        let repo = Repo::new(git.clone(), r.path());
        // A burst of watcher events per repo must coalesce into one refresh.
        for _ in 0..5 {
            let repo = repo.clone();
            sched.submit(
                TaskSpec::new(Priority::P2, format!("status {i}"), move |t| {
                    repo.status(t).map_err(|e| e.to_string())
                })
                .repo(i as u64)
                .key(format!("status:{i}")),
            );
        }
    }
    // An interactive task submitted mid-scan jumps the queue.
    let r0 = Repo::new(git.clone(), repos[49].path());
    let p0 = sched.submit(
        TaskSpec::new(Priority::P0, "user", move |t| {
            r0.status(t).map_err(|e| e.to_string())
        })
        .repo(49),
    );
    sched.set_paused(false);
    assert!(sched.wait_idle(Duration::from_secs(60)));
    let done = sched.poll();
    assert_eq!(
        done.len(),
        51,
        "coalescing should leave one task per repo (+1 P0)"
    );
    let p0_pos = done.iter().position(|c| c.id == p0).unwrap();
    assert!(p0_pos <= 2, "P0 ran at position {p0_pos}");
    let dirty = done
        .iter()
        .filter(|c| c.output.as_ref().is_some_and(|o| o.as_ref().unwrap().is_dirty()))
        .count();
    assert!(dirty >= 17);
    assert_eq!(log.max_concurrent(), 1, "more than one git process ran at once");
    assert_eq!(sched.snapshot().stats.max_running, 1);
    assert_eq!(log.failures(), 0);
    eprintln!("50 repos: {} git commands in {:?}", log.total(), start.elapsed());
}
