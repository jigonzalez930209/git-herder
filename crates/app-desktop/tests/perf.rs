//! Phase 7 gates, measured (release build recommended):
//! `scripts/limited.sh cargo test --release -p git-herder --test perf -- --ignored --nocapture`
//!   * cold start (App::new + first frame) < 300 ms
//!   * tab switch frame < 16 ms
//!   * resident memory < 150 MB with 10 repository tabs open
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

fn rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|kb| kb.parse::<f64>().ok())
        .map(|kb| kb / 1024.0)
        .unwrap_or(0.0)
}

fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(120) {
        h.run_steps(2);
        if h.state().engine.sched.is_idle() && !h.state().watcher.has_pending() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "performance gate; run explicitly (preferably with --release)"]
fn phase7_performance_gates() {
    hermetic_env();
    let repos: Vec<TestRepo> = (0..10)
        .map(|_| {
            let r = TestRepo::new();
            r.fast_history(2_000, 40);
            r
        })
        .collect();
    let dir = tempfile::tempdir().unwrap().keep();

    let t0 = Instant::now();
    let mut h = Harness::builder()
        .with_size([1440.0, 900.0])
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
    h.step();
    let cold = t0.elapsed();

    let ctx = h.ctx.clone();
    for r in &repos {
        h.state_mut().handle(&ctx, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h);
    let ids: Vec<_> = h.state().store.data.projects.iter().map(|p| p.id).collect();
    for id in &ids {
        h.state_mut().handle(&ctx, Cmd::OpenTab(*id));
        settle(&mut h);
    }
    // Tab switch: the first frame after activating an already-loaded tab.
    let mut worst = Duration::ZERO;
    for id in ids.iter().cycle().take(30) {
        h.state_mut().handle(&ctx, Cmd::OpenTab(*id));
        let t = Instant::now();
        h.step();
        worst = worst.max(t.elapsed());
    }
    let rss = rss_mb();
    println!("cold start: {cold:?} | worst tab switch: {worst:?} | RSS with 10 tabs: {rss:.1} MB");
    assert!(cold < Duration::from_millis(300), "cold start {cold:?}");
    assert!(worst < Duration::from_millis(16), "tab switch {worst:?}");
    assert!(rss < 150.0, "RSS {rss:.1} MB");
    h.state_mut().shutdown();
}
