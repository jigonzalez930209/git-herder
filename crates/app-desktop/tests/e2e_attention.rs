//! End-to-end: the dashboard's "Needs attention" list on real repositories — what shows
//! up, most urgent first, and that a fix button really fixes it.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::attention::Attention;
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

#[test]
fn attention_board_lists_findings_and_fixes_them() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    // unpushed: 1 commit ahead. detached: HEAD on a commit. clean: nothing to report.
    let mut unpushed = TestRepo::new();
    unpushed.commit_file("a.txt", "a\n", "init");
    let _remote = unpushed.add_bare_remote();
    unpushed.commit_file("b.txt", "b\n", "not pushed yet");
    let mut detached = TestRepo::new();
    detached.commit_file("a.txt", "a\n", "init");
    detached.commit_file("a.txt", "b\n", "second");
    detached.git(&["checkout", "-q", "--detach", "HEAD~1"]);
    let mut clean = TestRepo::new();
    clean.commit_file("a.txt", "a\n", "init");

    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1300.0, 850.0])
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
    for r in [&unpushed, &detached, &clean] {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h);
    let ids = h.state().store.data.sorted_ids();
    let board = h.state().attention_board();
    assert_eq!(board.len(), 2, "the clean repository is not listed: {board:?}");
    // Most urgent first: the detached HEAD before the unpushed commit.
    // (The fixtures' dates are old, so `main`, not checked out, also counts as stale.)
    assert_eq!(board[0].0, ids[1]);
    assert_eq!(board[0].1[0], Attention::Detached);
    assert_eq!(board[1], (ids[0], vec![Attention::Unpushed(1)]));

    send(&mut h, Cmd::OpenDashboard);
    h.run_steps(4);
    h.get_by_label("1 commits not pushed");
    // The fix button next to it pushes; the finding goes away.
    h.get_by_label("Push").click();
    h.run_steps(3);
    // `main` is protected: the usual confirmation first.
    h.get_by_label("Confirm").click();
    h.run_steps(2);
    // The push goes secret scan → push: wait for it, not just for one idle queue.
    let start = std::time::Instant::now();
    while unpushed.git(&["rev-list", "--count", "@{u}..HEAD"]).trim() != "0" {
        assert!(start.elapsed() < Duration::from_secs(60), "push did not happen");
        settle(&mut h);
    }
    settle(&mut h);
    let board = h.state().attention_board();
    assert_eq!(board.len(), 1, "only the detached HEAD is left: {board:?}");
    h.state_mut().shutdown();
}
