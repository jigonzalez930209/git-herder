//! Phase 9 gate: a bulk fetch over 50 repositories (every fifth with a broken remote)
//! never runs two Git commands at once, reports every repository, and a cancel takes
//! effect in under 100 ms.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, BulkOp, BulkScope, BulkStatus, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn step(h: &mut Harness<'_, App>) {
    h.run_steps(1);
    let running = h.state().engine.sched.snapshot().running.len();
    assert!(running <= 1, "{running} Git commands ran at once");
}

fn idle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        step(h);
        if h.state().engine.sched.is_idle() && h.state().bulk.is_none() && !h.state().watcher.has_pending() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("not idle after 180 s");
}

#[test]
fn fifty_repositories_sequential_every_outcome_and_fast_cancel() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut remotes = Vec::new();
    let mut repos = Vec::new();
    for i in 0..50 {
        let mut r = TestRepo::new();
        r.commit_file("a.txt", "a\n", "init");
        let bare = r.add_bare_remote();
        if i % 5 == 0 {
            std::fs::remove_dir_all(bare.path()).expect("break remote");
        }
        remotes.push(bare);
        repos.push(r);
    }
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1200.0, 800.0])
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
    for r in &repos {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    idle(&mut h);

    send(&mut h, Cmd::Bulk(BulkOp::Fetch, BulkScope::All));
    idle(&mut h);
    let r = h.state().bulk_report.clone().expect("report");
    assert_eq!(r.rows.len(), 50, "every repository has a row");
    assert!(r.rows.iter().all(|x| x.status != BulkStatus::Pending));
    assert_eq!(r.failed(), 10, "the ten broken remotes, and only them");
    assert_eq!(r.count(|s| matches!(s, BulkStatus::Ok(_))), 40);

    // Cancel right after starting: the action ends (report kept) within 100 ms.
    send(&mut h, Cmd::Bulk(BulkOp::Fetch, BulkScope::All));
    step(&mut h);
    let t0 = Instant::now();
    send(&mut h, Cmd::CancelBulk);
    while h.state().bulk.is_some() {
        step(&mut h);
        assert!(
            t0.elapsed() < Duration::from_millis(100),
            "cancel took over 100 ms"
        );
    }
    let r = h.state().bulk_report.clone().expect("report after cancel");
    assert!(
        r.count(|s| *s == BulkStatus::Cancelled) > 0,
        "queued repositories show as cancelled"
    );
    idle(&mut h);
    h.state_mut().shutdown();
}
