//! Phase 15 gate: snapshot → changes → restore loses no work (`git fsck` clean) and is
//! undone as one step; a change set's push with one failing repository is reported and
//! resumable; dependencies from manifests order the release train; the time machine.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, CsStep, Options};
use repo_store::ChangeSet;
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

fn until(h: &mut Harness<'_, App>, f: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !f(h.state()) {
        assert!(start.elapsed() < Duration::from_secs(60), "condition not reached");
        settle(h);
    }
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn harness(repos: &[&TestRepo]) -> Harness<'static, App> {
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
    for r in repos {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h);
    h
}

fn fsck_clean(r: &TestRepo) {
    let o = test_fixtures::git_raw(r.path(), &["fsck", "--no-progress"]);
    assert!(o.status.success(), "fsck: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn snapshot_restore_loses_nothing_and_undoes_as_one_step() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut a = TestRepo::new();
    a.commit_file("a.txt", "a\n", "init a");
    a.git(&["branch", "feature"]);
    let mut b = TestRepo::new();
    b.commit_file("b.txt", "b\n", "init b");
    let mut h = harness(&[&a, &b]);
    let (a_head, b_head) = (a.head(), b.head());

    send(&mut h, Cmd::WsSnapshot("before".into()));
    until(&mut h, |s| !s.store.data.snapshots.is_empty());
    // Change things: a on another branch; b one commit ahead plus uncommitted work.
    a.git(&["checkout", "-q", "feature"]);
    b.commit_file("b.txt", "b2\n", "later work");
    let later = b.head();
    b.write("b.txt", "precious uncommitted\n");
    for id in h.state().store.data.sorted_ids() {
        send(&mut h, Cmd::Refresh(id));
    }
    settle(&mut h);

    send(&mut h, Cmd::WsRestore(0));
    until(&mut h, |s| s.ws.last.is_some());
    let (_, res) = h.state().ws.last.clone().unwrap();
    assert!(res.iter().all(|(_, r)| r.is_ok()), "{res:?}");
    assert_eq!(a.git(&["branch", "--show-current"]).trim(), "main");
    assert_eq!(a.head(), a_head);
    // b's branch moved on: back at the recorded commit, detached; nothing lost.
    assert_eq!(b.head(), b_head);
    assert_eq!(
        b.git(&["stash", "list"]).lines().count(),
        1,
        "uncommitted work stashed"
    );
    assert!(
        b.git(&["show", "stash@{0}:b.txt"])
            .contains("precious uncommitted")
    );
    assert_eq!(
        b.git(&["rev-parse", "main"]).trim(),
        later,
        "the later commit is still on main"
    );
    fsck_clean(&a);
    fsck_clean(&b);

    // Undo the restore as one step: a back on feature, b back on main.
    send(&mut h, Cmd::WsUndoLast);
    settle(&mut h);
    settle(&mut h);
    assert_eq!(a.git(&["branch", "--show-current"]).trim(), "feature");
    fsck_clean(&b);

    // Compare the snapshot with now.
    send(&mut h, Cmd::WsDiff(0, None));
    until(&mut h, |s| s.ws.diff.is_some());
    assert!(!h.state().ws.diff.as_ref().unwrap().2.is_empty());
    h.state_mut().shutdown();
}

#[test]
fn change_set_push_reports_and_resumes_a_failure() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut repos = Vec::new();
    let mut remotes = Vec::new();
    for i in 0..3 {
        let mut r = TestRepo::new();
        r.commit_file("a.txt", "a\n", &format!("init {i}"));
        remotes.push(r.add_bare_remote());
        repos.push(r);
    }
    // The third remote is unreachable for now.
    let broken = remotes[2].path().to_path_buf();
    let moved = broken.with_extension("away");
    std::fs::rename(&broken, &moved).unwrap();
    let mut h = harness(&repos.iter().collect::<Vec<_>>());
    let ids = h.state().store.data.sorted_ids();
    h.state_mut().store.data.change_sets.push(ChangeSet {
        name: "retry-api".into(),
        branch: "feat/retry".into(),
        message: "feat: retry with backoff".into(),
        repos: ids.clone(),
    });
    send(&mut h, Cmd::WsChangeSet(0, CsStep::Branch));
    until(&mut h, |s| s.ws.last.is_some());
    for r in &repos {
        assert_eq!(r.git(&["branch", "--show-current"]).trim(), "feat/retry");
        r.write("a.txt", "retry\n");
    }
    // A token in one repository: that one is stopped by the secret scan.
    repos[1].write(
        "env.txt",
        concat!("token = gh", "p_abcdefghijklmnopqrstuvwxyz0123456789\n"),
    );
    send(&mut h, Cmd::WsChangeSet(0, CsStep::Commit));
    until(&mut h, |s| {
        s.ws.last.as_ref().is_some_and(|l| l.0.contains("Commit"))
    });
    let (_, res) = h.state().ws.last.clone().unwrap();
    assert!(
        res.iter()
            .find(|(id, _)| *id == ids[1])
            .unwrap()
            .1
            .as_ref()
            .unwrap_err()
            .contains("possible secrets")
    );
    std::fs::remove_file(repos[1].path().join("env.txt")).unwrap();
    send(&mut h, Cmd::WsChangeSet(0, CsStep::Commit));
    until(&mut h, |s| {
        s.ws.last
            .as_ref()
            .is_some_and(|l| l.1.iter().all(|(_, r)| r.is_ok()))
    });
    for r in &repos {
        assert!(
            r.git(&["log", "-1", "--format=%B"])
                .contains("Change-Set: retry-api")
        );
    }
    send(&mut h, Cmd::WsChangeSet(0, CsStep::Push));
    until(&mut h, |s| {
        s.ws.last.as_ref().is_some_and(|l| l.0.contains("Push"))
    });
    let (_, res) = h.state().ws.last.clone().unwrap();
    assert_eq!(
        res.iter().filter(|(_, r)| r.is_err()).count(),
        1,
        "the unreachable one failed: {res:?}"
    );
    assert!(res.iter().find(|(id, _)| *id == ids[2]).unwrap().1.is_err());
    // Resume: the remote is back; pushing again completes the set.
    std::fs::rename(&moved, &broken).unwrap();
    send(&mut h, Cmd::WsChangeSet(0, CsStep::Push));
    until(&mut h, |s| {
        s.ws.last
            .as_ref()
            .is_some_and(|l| l.1.iter().all(|(_, r)| r.is_ok()))
    });
    for r in &remotes {
        assert!(test_fixtures::git(r.path(), &["branch"]).contains("feat/retry"));
    }
    h.state_mut().shutdown();
}

#[test]
fn dependencies_order_the_release_train() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let parent = tempfile::tempdir().unwrap();
    let mk = |name: &str, toml: &str| {
        let dir = parent.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        test_fixtures::git(&dir, &["init", "-q", "-b", "main"]);
        test_fixtures::git(&dir, &["config", "user.name", "T"]);
        test_fixtures::git(&dir, &["config", "user.email", "t@x"]);
        std::fs::write(dir.join("Cargo.toml"), toml).unwrap();
        test_fixtures::git(&dir, &["add", "."]);
        test_fixtures::git(&dir, &["commit", "-q", "-m", &format!("init {name}")]);
        dir
    };
    let app_dir = mk(
        "app",
        "[package]\nname = \"app\"\n[dependencies]\ncore = { path = \"../core\" }\n",
    );
    let core_dir = mk("core", "[package]\nname = \"core\"\n");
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
    // The dependent one first, to show the order comes from the manifests.
    send(&mut h, Cmd::AddPath(app_dir.clone()));
    send(&mut h, Cmd::AddPath(core_dir.clone()));
    settle(&mut h);
    let ids = h.state().store.data.sorted_ids();
    send(&mut h, Cmd::WsDeps);
    until(&mut h, |s| s.ws.deps_loaded);
    let e = &h.state().ws.edges;
    assert_eq!(e.len(), 1);
    assert_eq!(
        (e[0].from, e[0].to, e[0].via),
        (ids[0], ids[1], "Cargo"),
        "app depends on core"
    );

    h.state_mut().ws.release_tag = "v2.0.0".into();
    h.state_mut().ws.release_pick = ids.iter().copied().collect();
    send(&mut h, Cmd::WsReleasePlan);
    until(&mut h, |s| s.ws.release_plan.is_some());
    let (_, plan) = h.state().ws.release_plan.clone().unwrap();
    assert_eq!(
        plan.iter().map(|p| p.0).collect::<Vec<_>>(),
        vec![ids[1], ids[0]],
        "core before app"
    );
    assert!(plan[0].2.contains("- init core"));
    send(&mut h, Cmd::WsRelease);
    until(&mut h, |s| s.ws.last.is_some());
    for d in [&app_dir, &core_dir] {
        assert_eq!(test_fixtures::git(d, &["tag"]).trim(), "v2.0.0");
    }

    // Time machine: today, each repository at its last commit.
    send(&mut h, Cmd::WsAt(0));
    until(&mut h, |s| s.ws.at.is_some());
    let (_, at) = h.state().ws.at.clone().unwrap();
    assert!(
        at.iter()
            .all(|(_, c)| c.as_ref().is_some_and(|c| c.1.starts_with("init")))
    );
    h.state_mut().shutdown();
}
