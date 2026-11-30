//! Frame-time benchmark of the full workbench (Phase 2/7 gates): one repository with
//! a large history open in a tab, graph + metrics + inspector visible.
//! Run with `cargo bench -p git-herder --bench ui`; `GH_BENCH_COMMITS` sets the size.
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group, criterion_main};
use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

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

fn frame(c: &mut Criterion) {
    hermetic_env();
    let n: usize = std::env::var("GH_BENCH_COMMITS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);
    let repo = TestRepo::new();
    repo.fast_history(n, 25);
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
    let ctx = h.ctx.clone();
    h.state_mut()
        .handle(&ctx, Cmd::AddPath(repo.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    h.state_mut().handle(&ctx, Cmd::OpenTab(id));
    settle(&mut h);
    c.bench_function(&format!("workbench_frame_{n}_commits"), |b| b.iter(|| h.step()));
    h.state_mut().shutdown();
}

criterion_group! {
    name = benches;
    config = Criterion::default().sample_size(50).measurement_time(Duration::from_secs(5));
    targets = frame
}
criterion_main!(benches);
