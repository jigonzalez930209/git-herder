//! Phase 4 gates: size accuracy (nested ignores, symlinks, temp files) and fast cancellation.
use std::path::Path;
use std::time::{Duration, Instant};

use git_analytics::disk::{analyze_disk, find_repositories};
use git_analytics::{AnalyticsError, activity, health};
use git_core::{CancelToken, Git, Repo};
use test_fixtures::{TestRepo, hermetic_env};

fn real_size(dir: &Path) -> u64 {
    walkdir::WalkDir::new(dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
        .filter(|e| !e.file_type().is_dir())
        .map(|e| e.metadata().unwrap().len())
        .sum()
}

#[test]
fn categories_sum_to_real_size() {
    hermetic_env();
    let mut t = TestRepo::new();
    t.write(".gitignore", "target/\n*.o\n");
    t.write("src/.gitignore", "generated/\n");
    t.write("src/main.rs", &"fn main() {}\n".repeat(100));
    t.commit_all("init");
    t.write("target/debug/app", &"x".repeat(50_000));
    t.write("target/release/app", &"y".repeat(20_000));
    t.write("src/generated/out.rs", &"g".repeat(3_000));
    t.write("lib.o", &"o".repeat(1_000));
    t.write("notes.txt", "untracked");
    t.write("debug.log", &"l".repeat(700));
    t.write("editor.swp", "s");
    #[cfg(unix)]
    {
        // A symlink loop must not hang the scan.
        std::os::unix::fs::symlink(t.path(), t.path().join("loop")).unwrap();
        std::os::unix::fs::symlink(t.path().join("src"), t.path().join("src/self")).unwrap();
    }
    let repo = Repo::new(Git::discover().unwrap(), t.path());
    let d = analyze_disk(&repo, &CancelToken::new()).unwrap();
    assert_eq!(d.categories_sum(), d.total);
    assert_eq!(d.total, real_size(t.path()), "{d:#?}");
    assert_eq!(d.ignored, 50_000 + 20_000 + 3_000 + 1_000);
    assert_eq!(d.top_ignored[0], ("target/".to_owned(), 70_000));
    assert_eq!(d.temporary, 701);
    assert_eq!(d.tracked_files, 3);
    assert!(d.git.total() > 0);
    assert_eq!(
        find_repositories(t.path().parent().unwrap(), 1, &CancelToken::new())
            .iter()
            .filter(|p| *p == t.path())
            .count(),
        1
    );
}

#[test]
fn cancellation_is_fast_and_leak_free() {
    hermetic_env();
    let mut t = TestRepo::new();
    t.commit_file("a", "a", "init");
    for i in 0..3_000 {
        t.write(
            &format!("node_modules/pkg{}/f{i}.js", i % 50),
            "module.exports = 1;\n",
        );
    }
    let repo = Repo::new(Git::discover().unwrap(), t.path());
    let threads_before = thread_count();
    // Rapidly "switch tabs" while scans run.
    let mut times = Vec::new();
    for _ in 0..11 {
        let token = CancelToken::new();
        let r = repo.clone();
        let tk = token.clone();
        let h = std::thread::spawn(move || analyze_disk(&r, &tk));
        std::thread::sleep(Duration::from_millis(3));
        let t0 = Instant::now();
        token.cancel();
        let res = h.join().unwrap();
        let took = t0.elapsed();
        times.push(took);
        assert!(matches!(res, Err(AnalyticsError::Cancelled) | Ok(_)));
    }
    // The median: a shared CI machine may stall one of them, slow code slows them all.
    times.sort();
    assert!(times[5] < Duration::from_millis(50), "cancel took {times:?}");
    assert!(times[10] < Duration::from_secs(2), "one cancel hung: {times:?}");
    std::thread::sleep(Duration::from_millis(20));
    if let (Some(a), Some(b)) = (threads_before, thread_count()) {
        assert!(b <= a + 1, "threads leaked: {a} -> {b}");
    }
}

fn thread_count() -> Option<usize> {
    std::fs::read_dir("/proc/self/task").ok().map(|d| d.count())
}

#[test]
fn activity_and_health_on_real_repo() {
    hermetic_env();
    let mut t = TestRepo::new();
    t.write(".mailmap", "Canonical Name <author@example.com>\n");
    t.commit_file("a", "1\n2\n", "one");
    t.commit_file("a", "1\n", "two");
    t.git(&["branch", "merged-one"]);
    t.git(&["stash", "list"]);
    let repo = Repo::new(Git::discover().unwrap(), t.path());
    let a = activity::analyze_activity(&repo, 10_000, &CancelToken::new()).unwrap();
    assert_eq!(a.total_commits, 2);
    assert_eq!(a.authors[0].name, "Canonical Name");
    let h = health::analyze_health(&repo, None, 2_000_000_000, &CancelToken::new()).unwrap();
    assert_eq!(h.total_commits, 2);
    assert_eq!(h.merged_branches, vec!["merged-one".to_owned()]);
    assert!(h.alerts.iter().any(|a| a.title == "Merged branches"));
}
