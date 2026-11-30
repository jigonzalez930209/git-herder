//! Renders the workbench to PNG files for visual review (not run by default):
//! `GH_SHOTS=/tmp/shots cargo test -p git-herder --test screenshots -- --ignored`
use std::time::{Duration, Instant};

use egui_kittest::Harness;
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
}

fn save(h: &mut Harness<'_, App>, dir: &std::path::Path, name: &str) {
    let img = h.render().expect("render");
    img.save(dir.join(format!("{name}.png"))).expect("save png");
}

#[test]
#[ignore = "visual review only"]
fn capture_workbench() {
    hermetic_env();
    let out = std::path::PathBuf::from(std::env::var("GH_SHOTS").unwrap_or_else(|_| "target/shots".into()));
    std::fs::create_dir_all(&out).unwrap();
    let mut a = TestRepo::new();
    for i in 0..12 {
        a.commit_file(
            &format!("f{i}.txt"),
            &format!("{i}\n"),
            &format!("feat: change number {i}"),
        );
        if i == 4 {
            a.git(&["tag", "-a", "v0.1.0", "-m", "first"]);
            a.branch("feature/ui");
        }
        if i == 8 {
            a.git(&["tag", "v0.2.0"]);
        }
    }
    a.checkout("feature/ui");
    a.commit_file("ui.txt", "ui\n", "feat(ui): new panel");
    a.checkout("main");
    a.git(&["merge", "--no-ff", "-q", "-m", "merge feature/ui", "feature/ui"]);
    a.write("dirty.txt", "x\n").write("f1.txt", "changed\n");
    let mut b = TestRepo::new();
    b.commit_file("a.txt", "a\n", "init");

    let dir = tempfile::tempdir().unwrap().keep();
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
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Cmd::AddPath(a.path().to_path_buf()));
    h.state_mut().handle(&ctx, Cmd::AddPath(b.path().to_path_buf()));
    settle(&mut h);
    save(&mut h, &out, "01-welcome");
    let id = h.state().store.data.projects[0].id;
    h.state_mut().handle(&ctx, Cmd::OpenTab(id));
    h.state_mut().handle(&ctx, Cmd::Analytics(id, true));
    settle(&mut h);
    save(&mut h, &out, "02-repo");
    let oid = h.state().views[&id].commits[1].oid.clone();
    h.state_mut().handle(&ctx, Cmd::SelectCommit(id, oid));
    settle(&mut h);
    save(&mut h, &out, "03-commit");
    h.state_mut().store.data.session.right_top_ratio = 0.85;
    settle(&mut h);
    save(&mut h, &out, "06-metrics");
    h.state_mut().store.data.session.right_top_ratio = 0.4;
    h.state_mut().handle(&ctx, Cmd::OpenDashboard);
    settle(&mut h);
    save(&mut h, &out, "04-dashboard");
    h.state_mut().handle(&ctx, Cmd::OpenSettings);
    settle(&mut h);
    save(&mut h, &out, "05-settings");
    h.state_mut().shutdown();
}
