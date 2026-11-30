//! Phase 0/1 gate: `egui_kittest` smoke tests of the whole workbench with an in-memory
//! store — empty workspace, 20 real repositories (strictly sequential Git), opening a
//! tab, selecting a commit, the smallest window size and Spanish.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

/// The UI language is process-global and tests run in parallel: every test that reads
/// or changes it holds this lock for its whole duration.
fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn harness(size: [f32; 2]) -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    Harness::builder().with_size(size).build_eframe(move |cc| {
        App::new(
            &cc.egui_ctx,
            Options {
                config_dir: dir,
                open: None,
                remote_rx: None,
                ephemeral: true,
            },
        )
    })
}

/// Step frames until the Git queue drains (or panic after `limit`).
fn settle(h: &mut Harness<'_, App>, limit: Duration) {
    let start = Instant::now();
    loop {
        h.run_steps(2);
        let app = h.state();
        if app.engine.sched.is_idle() && !app.watcher.has_pending() {
            h.run_steps(2);
            if h.state().engine.sched.is_idle() {
                return;
            }
        }
        if start.elapsed() >= limit {
            let snap = h.state().engine.sched.snapshot();
            let recent: Vec<String> = h
                .state()
                .engine
                .log
                .entries()
                .iter()
                .rev()
                .take(8)
                .map(|e| e.record.command_line.clone())
                .collect();
            panic!(
                "Git queue did not settle within {limit:?}: {snap:?}\nwatcher pending: {}\nrecent: {recent:#?}",
                h.state().watcher.has_pending()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

#[test]
fn empty_workspace_shows_welcome() {
    let _lang = lang_lock();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut h = harness([1200.0, 800.0]);
    h.run_steps(3);
    h.get_by_label("Welcome to Git Herder");
    assert!(h.state().store.data.projects.is_empty());
}

#[test]
fn twenty_repositories_load_sequentially_and_open() {
    let _lang = lang_lock();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repos: Vec<TestRepo> = (0..20)
        .map(|i| {
            let mut r = TestRepo::new();
            r.commit_file("a.txt", "a\n", "init");
            r.commit_file("b.txt", "b\n", &format!("second commit {i}"));
            if i % 4 == 0 {
                r.write("dirty.txt", "x");
            }
            r
        })
        .collect();
    let mut h = harness([1400.0, 900.0]);
    for r in &repos {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h, Duration::from_secs(60));

    let app = h.state();
    assert_eq!(app.store.data.projects.len(), 20);
    assert_eq!(
        app.engine.log.max_concurrent(),
        1,
        "more than one git process ran at once"
    );
    let dirty = app
        .views
        .values()
        .filter(|v| v.status.as_ref().is_some_and(|s| s.is_dirty()))
        .count();
    assert_eq!(dirty, 5);
    // Sidebar shows every repository name.
    let first = app.store.data.projects[0].clone();
    // Clean repositories are announced by name; dirty ones also announce their state.
    let clean = app.store.data.projects[1].name.clone();
    assert!(h.get_all_by_label(&clean).count() >= 1, "clean repo listed");
    assert!(
        h.get_all_by_label(&format!("{}, Changes", first.name)).count() >= 1,
        "dirty repo listed"
    );

    // Open a tab and wait for its graph.
    send(&mut h, Cmd::OpenTab(first.id));
    settle(&mut h, Duration::from_secs(30));
    let v = &h.state().views[&first.id];
    assert!(v.commits.len() >= 2, "graph loaded {} commits", v.commits.len());
    h.get_by_label("second commit 0");

    // Selecting a commit loads its details and diff.
    let oid = h.state().views[&first.id].commits[0].oid.clone();
    send(&mut h, Cmd::SelectCommit(first.id, oid.clone()));
    settle(&mut h, Duration::from_secs(30));
    let v = &h.state().views[&first.id];
    assert_eq!(v.details.as_ref().map(|d| d.oid.as_str()), Some(oid.as_str()));
    assert!(!v.details_files.is_empty());
    h.state_mut().shutdown();
}

#[test]
fn minimum_window_and_spanish_render() {
    let _lang = lang_lock();
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let mut h = harness([640.0, 420.0]);
    send(&mut h, Cmd::SetLanguage("es".into()));
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h, Duration::from_secs(30));
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::OpenSettings);
    settle(&mut h, Duration::from_secs(30));
    h.get_by_label("Apariencia");
    git_herder::i18n::set_language("en");
    h.state_mut().shutdown();
}

#[test]
fn external_git_activity_refreshes_graph_and_sidebar() {
    let _lang = lang_lock();
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let mut h = harness([1200.0, 800.0]);
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h, Duration::from_secs(30));
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h, Duration::from_secs(30));
    assert_eq!(h.state().views[&id].commits.len(), 1);

    // What the integrated console does: plain git commands outside the app.
    r.write("b.txt", "b\n");
    assert!(!h.state().views[&id].status.as_ref().unwrap().is_dirty());
    let start = Instant::now();
    while !h.state().views[&id].status.as_ref().is_some_and(|s| s.is_dirty()) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "watcher did not report the edit"
        );
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(50));
    }
    r.commit_all("external commit");
    let start = Instant::now();
    while h.state().views[&id].commits.len() < 2 {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "graph did not reload after an external commit"
        );
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!h.state().views[&id].status.as_ref().unwrap().is_dirty());
    h.state_mut().shutdown();
}

#[test]
fn diff_cache_cap_evicts_background_tabs_only() {
    let _lang = lang_lock();
    use git_core::diff::{DiffLine, FileDiff, FileStatus, Hunk, LineKind};
    hermetic_env();
    let (mut a, mut b) = (TestRepo::new(), TestRepo::new());
    a.commit_file("x", "x", "init");
    b.commit_file("x", "x", "init");
    let mut h = harness([800.0, 600.0]);
    send(&mut h, Cmd::AddPath(a.path().to_path_buf()));
    send(&mut h, Cmd::AddPath(b.path().to_path_buf()));
    settle(&mut h, Duration::from_secs(30));
    let ids: Vec<_> = h.state().store.data.projects.iter().map(|p| p.id).collect();
    send(&mut h, Cmd::OpenTab(ids[1]));
    let big = || FileDiff {
        old_path: "f".into(),
        new_path: "f".into(),
        status: FileStatus::Modified,
        binary: false,
        old_mode: None,
        new_mode: None,
        similarity: None,
        header: Vec::new(),
        hunks: vec![Hunk {
            header: "@@".into(),
            old_start: 1,
            old_lines: 1,
            new_start: 1,
            new_lines: 1,
            lines: (0..15_000)
                .map(|_| DiffLine {
                    kind: LineKind::Added,
                    content: "x".repeat(100),
                    old_no: None,
                    new_no: Some(1),
                })
                .collect(),
        }],
    };
    let app = h.state_mut();
    app.store.data.settings.diff_cache_mb = 2;
    for id in &ids {
        app.view(*id).details_files = vec![big()];
    }
    app.enforce_diff_cap();
    assert!(
        app.views[&ids[0]].details_files.is_empty(),
        "background tab evicted"
    );
    assert!(!app.views[&ids[1]].details_files.is_empty(), "active tab kept");
    app.shutdown();
}
