//! End-to-end: read-only mode (no system Git, forced with `GIT_HERDER_READ_ONLY=1`).
//! The views are filled by the built-in reader exactly as the Git CLI fills them, and
//! every change is refused with "Needs Git".
//!
//! The switch is an environment variable read when the engine starts: the test runs
//! itself again as a child process with it set (no `unsafe` `set_var`).
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::NodeT;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::DiffKey;
use git_herder::ops::GitOp;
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

/// Runs test `name` again in a child process with read-only mode forced.
fn child(name: &str) {
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([name, "--exact", "--nocapture"])
        .env(git_herder::engine::FORCE_ENV, "1")
        .output()
        .expect("run the test in read-only mode");
    assert!(
        out.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn read_only_mode_shows_the_repository_and_refuses_changes() {
    if std::env::var_os(git_herder::engine::FORCE_ENV).is_none() {
        child("read_only_mode_shows_the_repository_and_refuses_changes");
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

    // A dialog for a change does not open either.
    send(&mut h, Cmd::BranchPrompt(id, None));
    h.run_steps(2);
    assert!(h.state().prompt.is_none(), "no branch prompt in read-only mode");

    // A view that needs Git says so instead of loading forever.
    send(&mut h, Cmd::Analytics(id, true));
    settle(&mut h);
    let v = &h.state().views[&id];
    assert!(!v.analytics_loading);
    assert_eq!(
        v.analytics_error.as_deref(),
        Some("Needs Git — install it to make changes")
    );

    // Controls that change the repository are drawn disabled, the rest are not.
    send(&mut h, Cmd::ShowView(id, InspectorTab::Changes));
    h.run_steps(4);
    let buttons = |label: &str| -> Vec<bool> {
        h.root()
            .children_recursive()
            .filter(|n| n.accesskit_node().label().as_deref() == Some(label))
            .map(|n| n.accesskit_node().is_disabled())
            .collect()
    };
    let stage_all = buttons("Stage all");
    assert!(!stage_all.is_empty(), "Stage all shown");
    assert!(stage_all.iter().all(|d| *d), "Stage all disabled");

    // A disabled group (the commit box) tells why on hover.
    let at = h
        .root()
        .children_recursive()
        .find(|n| n.accesskit_node().placeholder() == Some("Commit message (subject, blank line, body)"))
        .and_then(|n| n.accesskit_node().bounding_box())
        .expect("commit message field shown");
    h.hover_at(egui::pos2(
        ((at.x0 + at.x1) / 2.0) as f32,
        ((at.y0 + at.y1) / 2.0) as f32,
    ));
    // Tooltips wait for the pointer to rest.
    for _ in 0..40 {
        h.run_steps(1);
        std::thread::sleep(Duration::from_millis(20));
    }
    let tip = h.root().children_recursive().any(|n| {
        n.accesskit_node()
            .label()
            .is_some_and(|l| l.contains("Needs Git"))
            || n.accesskit_node()
                .value()
                .is_some_and(|l| l.contains("Needs Git"))
    });
    assert!(tip, "Needs Git tooltip over the commit box");
}

#[test]
fn turning_the_built_in_reader_off_keeps_the_views_empty() {
    if std::env::var_os(git_herder::engine::FORCE_ENV).is_none() {
        child("turning_the_built_in_reader_off_keeps_the_views_empty");
        return;
    }
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "one\n", "init");
    let dir = tempfile::tempdir().expect("tempdir").keep();
    {
        let (mut store, _) = repo_store::Store::open(&dir.join("workspace.json")).expect("store");
        store.data.settings.builtin_reader = false;
        store.save().expect("save settings");
    }
    let mut h = Harness::builder()
        .with_size([1200.0, 800.0])
        .build_eframe(move |cc| {
            App::new(
                &cc.egui_ctx,
                Options {
                    config_dir: dir,
                    open: None,
                    remote_rx: None,
                    ephemeral: false,
                },
            )
        });
    assert!(!h.state().store.data.settings.builtin_reader, "setting loaded");
    assert!(!h.state().engine.read_only());
    assert!(
        !h.state()
            .banners
            .iter()
            .any(|b| b.text.contains("read-only mode")),
        "no read-only banner"
    );
    assert!(
        h.state()
            .banners
            .iter()
            .any(|b| b.text.contains("GIT_HERDER_READ_ONLY=1")),
        "the app says why the views stay empty"
    );
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    let v = &h.state().views[&id];
    assert!(v.commits.is_empty() && v.status.is_none());
}
