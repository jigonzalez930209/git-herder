//! Phase 16 gate: a simulated operation never touches the real repository (refs, index,
//! work tree compared), its preview equals the real result (trees and subjects) for a
//! corpus of operations, and sandboxes are cleaned up (on drop and after a crash).
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_core::ResetMode;
use git_herder::app::{App, Cmd, Options};
use git_herder::ops::GitOp;
use git_herder::ops::sandbox::{Mark, cleanup_stale};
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

/// Everything that identifies the repository's state.
fn fingerprint(r: &TestRepo) -> (String, Vec<u8>, String, String) {
    (
        r.git(&["for-each-ref"]),
        std::fs::read(r.path().join(".git/index")).unwrap_or_default(),
        r.git(&["status", "--porcelain"]),
        r.git(&["rev-parse", "HEAD"]),
    )
}

fn sandboxes() -> usize {
    std::fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with(&format!("gh-sandbox-{}-", std::process::id()))
        })
        .count()
}

/// main: base → m1; feature (from base): f1, f2.
fn repo() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "base\n", "base");
    r.checkout_new("feature");
    r.commit_file("f1.txt", "one\n", "f1");
    r.commit_file("f2.txt", "two\n", "f2");
    r.git(&["checkout", "-q", "main"]);
    r.commit_file("m.txt", "main\n", "m1");
    r
}

#[test]
fn previews_are_exact_and_harmless() {
    hermetic_env();
    git_herder::i18n::set_language("en");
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
    let corpus: Vec<(&str, &str, GitOp)> = vec![
        (
            "rebase feature onto main",
            "feature",
            GitOp::Rebase { onto: "main".into() },
        ),
        (
            "reset --hard",
            "feature",
            GitOp::Reset {
                rev: "HEAD~1".into(),
                mode: ResetMode::Hard,
            },
        ),
        ("cherry-pick", "main", GitOp::CherryPick("feature".into())),
        ("revert", "main", GitOp::Revert("HEAD".into())),
    ];
    for (what, branch, op) in corpus {
        let r = repo();
        r.git(&["checkout", "-q", branch]);
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
        settle(&mut h);
        let id = *h.state().store.data.sorted_ids().last().unwrap();
        send(&mut h, Cmd::Refresh(id));
        settle(&mut h);
        let before = fingerprint(&r);

        send(&mut h, Cmd::Git(id, op.clone()));
        settle(&mut h);
        let (_, _, report) = h
            .state()
            .simulation
            .clone()
            .unwrap_or_else(|| panic!("{what}: previewed ({:?})", h.state().sim_error));
        assert_eq!(
            fingerprint(&r),
            before,
            "{what}: the real repository is untouched"
        );
        assert_eq!(sandboxes(), 0, "{what}: sandbox removed");
        assert!(
            report.error.is_none() && report.conflicts.is_empty(),
            "{what}: {report:?}"
        );

        send(&mut h, Cmd::RunPreviewed);
        settle(&mut h);
        settle(&mut h);
        let real: Vec<String> = r
            .git(&["log", "-n10", "--format=%T %s", "HEAD"])
            .lines()
            .map(str::to_owned)
            .collect();
        let predicted: Vec<String> = report
            .after
            .iter()
            .take(10)
            .map(|(c, _)| format!("{} {}", c.tree, c.summary))
            .collect();
        assert_eq!(real, predicted, "{what}: the preview equals the real result");
        match what {
            "rebase feature onto main" => assert_eq!(report.count(Mark::Rewritten), 2),
            "reset --hard" => assert_eq!(report.count(Mark::Dropped), 1),
            _ => assert_eq!(report.count(Mark::New), 1),
        }
        send(&mut h, Cmd::RemoveProject(id));
        settle(&mut h);
    }
    h.state_mut().shutdown();
}

#[test]
fn conflicts_are_predicted_and_stale_sandboxes_cleaned() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "base\n", "base");
    r.checkout_new("feature");
    r.commit_file("a.txt", "feature\n", "feature edit");
    r.git(&["checkout", "-q", "main"]);
    r.commit_file("a.txt", "main\n", "main edit");
    r.git(&["checkout", "-q", "feature"]);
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
    let before = fingerprint(&r);
    send(&mut h, Cmd::Git(id, GitOp::Rebase { onto: "main".into() }));
    settle(&mut h);
    let (_, _, report) = h.state().simulation.clone().expect("previewed");
    assert_eq!(report.conflicts, vec!["a.txt"]);
    assert_eq!(
        fingerprint(&r),
        before,
        "no rebase in progress in the real repository"
    );
    assert!(!r.path().join(".git/rebase-merge").exists());
    send(&mut h, Cmd::DismissPreview);

    // A sandbox left by a crash: removed when older than the limit.
    let stale = std::env::temp_dir().join("gh-sandbox-crashed-test");
    std::fs::create_dir_all(&stale).unwrap();
    // This process's own sandboxes (maybe in use by another test) are never touched.
    let mine = std::env::temp_dir().join(format!("gh-sandbox-{}-live", std::process::id()));
    std::fs::create_dir_all(&mine).unwrap();
    assert!(cleanup_stale(Duration::ZERO) >= 1);
    assert!(!stale.exists());
    assert!(mine.exists(), "a live sandbox of this process is kept");
    std::fs::remove_dir_all(&mine).unwrap();
    h.state_mut().shutdown();
}

#[test]
fn the_commit_being_written_shows_as_a_ghost_in_the_graph() {
    use egui_kittest::kittest::Queryable;
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.write("b.txt", "b\n");
    r.git(&["add", "b.txt"]);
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
    assert!(h.query_by_label_contains("next commit:").is_none());
    h.state_mut().view(id).commit_box.message = "feat: add b\n\nbody".into();
    h.run_steps(3);
    h.get_by_label("next commit: feat: add b (1 files)");
    h.state_mut().shutdown();
}
