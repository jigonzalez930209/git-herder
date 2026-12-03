//! End-to-end: read-only mode (no system Git, forced with `GIT_HERDER_READ_ONLY=1`).
//! The views are filled by the built-in reader exactly as the Git CLI fills them, and
//! every change is refused with "Needs Git".
//!
//! The switch is an environment variable read when the engine starts: the test runs
//! itself again as a child process with it set (no `unsafe` `set_var`).
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::DiffKey;
use git_herder::ops::GitOp;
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

const NAME: &str = "read_only_mode_shows_the_repository_and_refuses_changes";

#[test]
fn read_only_mode_shows_the_repository_and_refuses_changes() {
    if std::env::var_os(git_herder::engine::FORCE_ENV).is_none() {
        let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([NAME, "--exact", "--nocapture"])
            .env(git_herder::engine::FORCE_ENV, "1")
            .output()
            .expect("run the test in read-only mode");
        assert!(
            out.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        return;
    }
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "one\n", "init");
    r.branch("feature");
    let second = r.commit_file("a.txt", "one\ntwo\n", "second");
    r.git(&["tag", "v1"]);
    r.write("a.txt", "one\ntwo\nthree\n");
    r.write("new.txt", "fresh\n");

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
    assert!(h.state().engine.read_only());
    assert!(
        h.state()
            .banners
            .iter()
            .any(|b| b.text.contains("read-only mode")),
        "read-only banner shown"
    );

    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);

    // History, refs and status come from the built-in reader.
    let v = &h.state().views[&id];
    assert_eq!(v.log_error, None);
    let subjects: Vec<&str> = v.commits.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(subjects, ["second", "init"]);
    let info = v.info.as_ref().expect("refs loaded");
    let mut branches: Vec<&str> = info.branches.iter().map(|b| b.name.as_str()).collect();
    branches.sort_unstable();
    assert!(branches.contains(&"feature"), "{branches:?}");
    assert_eq!(
        info.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
        ["v1"]
    );
    let status = v.status.as_ref().expect("status loaded");
    assert_eq!(status.head_oid.as_deref(), Some(second.as_str()));
    assert_eq!(status.unstaged(), 1, "{status:?}");
    assert_eq!(status.untracked(), 1, "{status:?}");

    // A work tree diff.
    send(&mut h, Cmd::SelectCommit(id, "WORKTREE".into()));
    send(&mut h, Cmd::LoadDiff(id, DiffKey::Unstaged("a.txt".into())));
    settle(&mut h);
    let (key, files) = h.state().views[&id].diff.clone().expect("diff loaded");
    assert_eq!(key, DiffKey::Unstaged("a.txt".into()));
    assert_eq!(files.len(), 1);
    assert!(
        files[0]
            .hunks
            .iter()
            .flat_map(|h| &h.lines)
            .any(|l| l.content.contains("three")),
        "{files:?}"
    );

    // A change is refused: nothing runs, the repository stays as it was.
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Commit {
                message: "nope".into(),
                amend: false,
                signoff: false,
                no_verify: false,
                all: true,
            },
        ),
    );
    settle(&mut h);
    assert_eq!(h.state().views[&id].running_ops, 0);
    assert_eq!(r.git(&["rev-parse", "HEAD"]).trim(), second);
}
