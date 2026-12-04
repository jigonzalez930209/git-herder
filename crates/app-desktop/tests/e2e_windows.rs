//! End-to-end: a repository tab detached into its own window and put back.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, NativeApp, Options};
use test_fixtures::{TestRepo, hermetic_env};

fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        h.run_steps(3);
        if h.state().engine.sched.is_idle() && !h.state().watcher.has_pending() {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("UI did not settle");
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn open(r: &TestRepo) -> (Harness<'static, App>, repo_store::ProjectId) {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .build_eframe(move |cc| {
            App::new(
                &cc.egui_ctx,
                Options {
                    config_dir: dir,
                    open: None,
                    remote_rx: None,
                    ephemeral: true,
                },
            )
        });
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    (h, id)
}

#[test]
fn detach_a_repository_into_its_own_window_and_back() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "only in the detached window");
    let (mut h, id) = open(&r);
    let tabs = |h: &Harness<'_, App>| h.state().store.data.session.open_tabs.clone();
    assert!(tabs(&h).contains(&id));

    h.get_by_label("Open in a new window").click();
    settle(&mut h);
    assert_eq!(h.state().detached, vec![id]);
    assert!(!tabs(&h).contains(&id), "the tab left the strip");
    assert_ne!(h.state().active(), Some(id));
    // The window draws the repository's graph (embedded as a window in tests).
    assert!(
        h.query_all_by_label_contains("only in the detached window")
            .next()
            .is_some()
    );

    // Opening it again from the sidebar focuses its window instead of adding a tab.
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    assert!(!tabs(&h).contains(&id));
    assert_eq!(h.state().detached, vec![id]);

    h.get_by_label("Back to the main window").click();
    settle(&mut h);
    assert!(h.state().detached.is_empty());
    assert!(tabs(&h).contains(&id));
    assert_eq!(h.state().active(), Some(id));
    assert!(h.query_by_label("Back to the main window").is_none());
}

fn settle_native(h: &mut Harness<'_, NativeApp>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        h.run_steps(3);
        let idle = {
            let app = h.state().0.lock().unwrap();
            app.engine.sched.is_idle() && !app.watcher.has_pending()
        };
        if idle {
            h.run_steps(3);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("UI did not settle");
}

#[test]
fn deferred_native_app_detached_window_accepts_clicks_and_attaches_back() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "detached deferred commit");
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1600.0, 1000.0])
        .build_eframe(move |cc| {
            NativeApp::new(App::new(
                &cc.egui_ctx,
                Options {
                    config_dir: dir,
                    open: None,
                    remote_rx: None,
                    ephemeral: true,
                },
            ))
        });
    let ctx = h.ctx.clone();
    h.state()
        .0
        .lock()
        .unwrap()
        .handle(&ctx, Cmd::AddPath(r.path().to_path_buf()));
    settle_native(&mut h);
    let id = h.state().0.lock().unwrap().store.data.projects[0].id;
    h.state().0.lock().unwrap().handle(&ctx, Cmd::OpenTab(id));
    settle_native(&mut h);

    h.get_by_label("Open in a new window").click();
    settle_native(&mut h);
    assert_eq!(h.state().0.lock().unwrap().detached, vec![id]);
    assert!(
        h.query_all_by_label_contains("detached deferred commit")
            .next()
            .is_some()
    );

    // Click inside the detached window to ensure interactive controls work without deadlocks.
    h.get_by_label("Refs").click();
    settle_native(&mut h);
    assert_eq!(
        h.state().0.lock().unwrap().view(id).tab,
        git_herder::state::InspectorTab::Branches
    );

    h.get_by_label("Back to the main window").click();
    settle_native(&mut h);
    let app = h.state().0.lock().unwrap();
    assert!(app.detached.is_empty());
    assert!(app.store.data.session.open_tabs.contains(&id));
    assert_eq!(app.active(), Some(id));
}
