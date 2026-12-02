//! End-to-end: Git LFS files listed in the Worktrees view (skipped when git-lfs is not
//! installed). Locks need a server: their parsing is unit-tested in git-core.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::state::InspectorTab;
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
fn lfs_files_are_listed() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    if !test_fixtures::git_raw(r.path(), &["lfs", "version"])
        .status
        .success()
    {
        eprintln!("git-lfs not installed: skipped");
        return;
    }
    r.git(&["lfs", "install", "--local"]);
    r.git(&["lfs", "track", "*.bin"]);
    r.write("big.bin", "binary-ish content\n");
    r.commit_all("add a file in LFS");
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
    // LFS reads Git config (filters): trusted repositories only.
    send(&mut h, Cmd::TrustRepo(id));
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    send(&mut h, Cmd::LoadLfs(id));
    settle(&mut h);
    let l = h.state().views[&id].lfs.clone().expect("LFS state read");
    assert_eq!(l.files, vec![("big.bin".to_owned(), true)]);
    send(&mut h, Cmd::ShowView(id, InspectorTab::Worktrees));
    h.run_steps(3);
    h.get_by_label_contains("1 files in LFS, 0 not downloaded");
    h.state_mut().shutdown();
}
