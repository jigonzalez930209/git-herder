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

#[test]
fn hooks_are_managed_only_in_trusted_repositories() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let hooks = r.path().join(".git/hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(hooks.join("pre-commit"), "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::write(hooks.join("pre-push.sample"), "#!/bin/sh\n").unwrap();
    let (mut h, id) = open(&r);
    send(&mut h, Cmd::ShowView(id, git_herder::state::InspectorTab::Tools));
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Hooks")
        .click();
    h.run_steps(2);
    // Untrusted: explained, nothing listed or run.
    h.get_by_label_contains("never runs the hooks of an untrusted repository");
    send(&mut h, Cmd::TrustRepo(id));
    settle(&mut h);
    h.get_by_label("Read hooks").click();
    settle_until(&mut h, |h| h.state().views[&id].hooks.is_some());
    let (_, list, _) = h.state().views[&id].hooks.clone().unwrap().unwrap();
    assert_eq!(list.len(), 1, "the sample is not listed");
    assert_eq!((list[0].name.as_str(), list[0].enabled), ("pre-commit", true));
    // Untick it: renamed to pre-commit.disabled (nothing deleted).
    h.get_by_label("pre-commit").click();
    settle_until(&mut h, |_| hooks.join("pre-commit.disabled").exists());
    assert!(!hooks.join("pre-commit").exists());
    let (_, list, _) = h.state().views[&id].hooks.clone().unwrap().unwrap();
    assert!(!list[0].enabled);
    h.state_mut().shutdown();
}

#[test]
fn protected_branch_policies_refuse_and_large_files_are_found() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.write_bytes("assets/video.bin", &vec![7u8; 300_000]);
    r.commit_all("add a big file");
    r.git(&["rm", "-q", "assets/video.bin"]);
    r.commit_all("remove it (still in history)");
    let (mut h, id) = open(&r);
    {
        let p = h.state_mut().store.project_mut(id).unwrap();
        p.overrides.policy.require_conventional = true;
        p.overrides.policy.no_force_push = true;
    }
    let before = r.head();
    r.write("b.txt", "b\n");
    r.git(&["add", "b.txt"]);
    // `main` is protected by default: a non-conventional message is refused up front.
    send(&mut h, Cmd::Git(id, commit("add b")));
    settle(&mut h);
    assert_eq!(r.head(), before, "refused");
    send(&mut h, Cmd::Git(id, commit("feat: add b")));
    settle_until(&mut h, |_| r.head() != before);
    // Force push refused before anything runs (no remote needed).
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Push {
                remote: None,
                branch: None,
                set_upstream: false,
                force_with_lease: true,
                tags: false,
            },
        ),
    );
    h.run_steps(2);
    assert!(h.state().confirm.is_none(), "not even asked: refused by policy");
    // Signed commits only: refused while signing is not enabled.
    h.state_mut()
        .store
        .project_mut(id)
        .unwrap()
        .overrides
        .policy
        .require_signed = true;
    let mid = r.head();
    r.write("c.txt", "c\n");
    r.git(&["add", "c.txt"]);
    send(&mut h, Cmd::Git(id, commit("feat: add c")));
    settle(&mut h);
    assert_eq!(r.head(), mid);

    // Maintenance: the file removed from the tree is still the biggest in history.
    send(&mut h, Cmd::Preview(id, "large"));
    settle_until(&mut h, |h| h.state().views[&id].preview.is_some());
    let (_, text) = h.state().views[&id].preview.clone().unwrap();
    assert!(
        text.lines().next().unwrap().ends_with("assets/video.bin"),
        "{text}"
    );
    assert!(
        text.contains("git filter-repo --invert-paths --path"),
        "guidance shown: {text}"
    );
    h.state_mut().shutdown();
}
