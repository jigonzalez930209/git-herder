//! End-to-end: a repository tab detached into its own window and put back.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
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
