//! Security through the whole app: opening, browsing and diffing an untrusted repository
//! never runs programs from its own config; trusting it is an explicit step.
#![cfg(unix)]

use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::DiffKey;
use test_fixtures::{TestRepo, hermetic_env};

fn harness() -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    Harness::builder()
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
        })
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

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
    panic!("did not settle");
}

fn booby_trapped(markers: &Path) -> TestRepo {
    let mut r = TestRepo::new();
    r.write(".gitattributes", "*.txt filter=evil diff=evil\n");
    r.commit_file("a.txt", "a\n", "init");
    let m = |n: &str| markers.join(n).display().to_string();
    r.git(&[
        "config",
        "filter.evil.clean",
        &format!("sh -c 'touch {}; cat'", m("clean")),
    ]);
    r.git(&[
        "config",
        "filter.evil.process",
        &format!("sh -c 'touch {}; exit 1'", m("process")),
    ]);
    r.git(&[
        "config",
        "diff.evil.textconv",
        &format!("sh -c 'touch {}; cat \"$0\"'", m("textconv")),
    ]);
    r.git(&[
        "config",
        "core.fsmonitor",
        &format!("sh -c 'touch {}'", m("fsmonitor")),
    ]);
    r.write("a.txt", "changed\n");
    r
}

fn fired(markers: &Path) -> Vec<String> {
    std::fs::read_dir(markers)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn opening_an_untrusted_repository_runs_nothing_until_trusted() {
    hermetic_env();
    let markers = tempfile::tempdir().unwrap();
    let r = booby_trapped(markers.path());
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::Analytics(id, true));
    send(&mut h, Cmd::SelectCommit(id, "WORKTREE".into()));
    send(&mut h, Cmd::LoadDiff(id, DiffKey::Unstaged("a.txt".into())));
    send(&mut h, Cmd::LoadBlame(id, "a.txt".into()));
    settle(&mut h);
    settle(&mut h);
    assert!(
        fired(markers.path()).is_empty(),
        "ran: {:?}",
        fired(markers.path())
    );

    // The user is told, and the warning names what was turned off.
    let risky = h.state().views[&id]
        .info
        .as_ref()
        .map(|i| i.risky_config.clone())
        .unwrap_or_default();
    let keys: Vec<&str> = risky.iter().map(|(k, _)| k.as_str()).collect();
    for k in [
        "filter.evil.clean",
        "filter.evil.process",
        "diff.evil.textconv",
        "core.fsmonitor",
    ] {
        assert!(keys.contains(&k), "{k} missing from {keys:?}");
    }

    send(&mut h, Cmd::TrustRepo(id));
    settle(&mut h);
    assert!(h.state().store.project(id).unwrap().overrides.trusted);
    // The stored path is canonical (/private/var on macOS): the engine keys trust by it.
    let stored = h.state().store.project(id).unwrap().path.clone();
    assert!(h.state().engine.trusted.contains(&stored));
    h.state_mut().shutdown();
}
