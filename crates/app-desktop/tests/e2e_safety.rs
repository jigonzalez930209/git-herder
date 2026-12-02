//! End-to-end: the secret scan stops a commit with a token, the user unstages the file
//! from the findings window and commits the rest; a clean commit is not stopped; and
//! "Continue anyway" runs it.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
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

/// Settles until `done` holds (the scan → commit hand-off spans several frames).
fn settle_until(h: &mut Harness<'_, App>, done: impl Fn(&Harness<'_, App>) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(60), "condition not reached");
        settle(h);
    }
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn commit(msg: &str) -> GitOp {
    GitOp::Commit {
        message: msg.into(),
        amend: false,
        signoff: false,
        no_verify: false,
        all: false,
    }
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
fn a_token_stops_the_commit_until_the_file_is_unstaged() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.write(
        "config.yml",
        concat!("github_token: gh", "p_abcdefghijklmnopqrstuvwxyz0123456789\n"),
    );
    r.write("notes.md", "plain notes\n");
    r.git(&["add", "config.yml", "notes.md"]);
    let (mut h, id) = open(&r);
    let before = r.head();

    send(&mut h, Cmd::Git(id, commit("add config")));
    settle_until(&mut h, |h| h.state().findings.is_some());
    assert_eq!(r.head(), before, "the commit did not run");
    let (_, _, found) = h.state().findings.clone().expect("findings shown");
    assert_eq!(found.len(), 1);
    assert_eq!(
        (found[0].path.as_str(), found[0].rule),
        ("config.yml", "GitHub token")
    );
    assert!(!found[0].excerpt.contains("0123456789"), "the secret is masked");
    h.get_by_label("Possible secrets");

    // Unstage it from the window, cancel, commit again: only notes.md goes in.
    h.get_by_label("Unstage file").click();
    settle(&mut h);
    h.get_by_label("Cancel").click();
    h.run_steps(2);
    assert!(h.state().findings.is_none());
    send(&mut h, Cmd::Git(id, commit("add notes")));
    settle_until(&mut h, |_| r.head() != before);
    assert_ne!(r.head(), before, "clean commit ran");
    let files = r.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.trim(), "notes.md");
    assert!(h.state().findings.is_none(), "a clean commit is not stopped");

    // Continue anyway: the user's explicit choice runs it.
    r.git(&["add", "config.yml"]);
    send(&mut h, Cmd::Git(id, commit("on purpose")));
    settle_until(&mut h, |h| h.state().findings.is_some());
    assert!(h.state().findings.is_some());
    let mid = r.head();
    h.get_by_label("Continue anyway").click();
    settle_until(&mut h, |_| r.head() != mid);
    assert!(
        r.git(&["show", "--name-only", "--format=", "HEAD"])
            .contains("config.yml")
    );
    h.state_mut().shutdown();
}
