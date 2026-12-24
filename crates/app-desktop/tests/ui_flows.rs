//! What the interface offers in the less common moments: conflicts, a switch Git refuses,
//! amending, long diffs.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::DiffKey;
use git_herder::ops::GitOp;
use git_herder::ui::conflict::{OURS, UNSET};
use repo_store::ProjectId;
use test_fixtures::{TestRepo, git_raw, hermetic_env};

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
    settle(h);
}

fn open(repo: &TestRepo) -> (Harness<'static, App>, ProjectId, tempfile::TempDir) {
    hermetic_env();
    let dir = tempfile::tempdir().unwrap();
    let config_dir = dir.path().to_path_buf();
    let mut h = Harness::builder()
        .with_size([1280.0, 800.0])
        .build_eframe(move |cc| {
            App::new(
                &cc.egui_ctx,
                Options {
                    config_dir,
                    open: None,
                    remote_rx: None,
                    ephemeral: true,
                },
            )
        });
    send(&mut h, Cmd::AddPath(repo.path().to_path_buf()));
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    (h, id, dir)
}

/// `main` and `o` change the same line of `a.txt`.
fn diverged() -> TestRepo {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "one\n", "init");
    t.checkout_new("o");
    t.commit_file("a.txt", "THEIRS\n", "theirs");
    t.checkout("main");
    t.commit_file("a.txt", "OURS\n", "ours");
    t
}

#[test]
fn a_conflict_is_saved_only_after_choosing() {
    let t = diverged();
    let _ = git_raw(t.path(), &["merge", "o"]);
    let (mut h, id, _dir) = open(&t);
    assert!(h.query_by_label("Conflicts (1)").is_some());
    send(&mut h, Cmd::LoadConflict(id, "a.txt".into()));
    assert_eq!(h.state().views[&id].conflict_choice, [UNSET]);
    h.get_by_label("Save resolution").click();
    settle(&mut h);
    assert!(t.git(&["ls-files", "-u"]).contains("a.txt"), "nothing saved yet");
    h.state_mut().view(id).conflict_choice = vec![OURS];
    h.run_steps(2);
    h.get_by_label("Save resolution").click();
    settle(&mut h);
    assert_eq!(t.git(&["ls-files", "-u"]).trim(), "");
    assert_eq!(std::fs::read_to_string(t.path().join("a.txt")).unwrap(), "OURS\n");
}

#[test]
fn a_refused_switch_offers_to_stash() {
    let t = diverged();
    std::fs::write(t.path().join("a.txt"), "my edit\n").unwrap();
    let (mut h, id, _dir) = open(&t);
    let checkout = GitOp::Checkout {
        target: "o".into(),
        auto_stash: false,
    };
    send(&mut h, Cmd::Git(id, checkout));
    let c = h.state().confirm.as_ref().expect("asks what to do");
    assert!(c.message.contains('o'), "{}", c.message);
    assert!(matches!(&c.op, GitOp::Checkout { target, auto_stash: true } if target == "o"));
    assert_eq!(
        std::fs::read_to_string(t.path().join("a.txt")).unwrap(),
        "my edit\n"
    );
}

#[test]
fn amending_starts_from_the_last_message() {
    let t = diverged();
    let (mut h, id, _dir) = open(&t);
    std::fs::write(t.path().join("b.txt"), "b\n").unwrap();
    send(&mut h, Cmd::Refresh(id));
    send(
        &mut h,
        Cmd::ShowView(id, git_herder::state::InspectorTab::Changes),
    );
    h.get_by_label("Amend").click();
    settle(&mut h);
    assert_eq!(h.state().views[&id].commit_box.message.trim(), "ours");
}

#[test]
fn a_long_diff_only_draws_what_is_visible() {
    let mut t = TestRepo::new();
    let body = |p: &str| (0..6_000).map(|i| format!("{p} {i}\n")).collect::<String>();
    t.commit_file("big.txt", &body("old"), "init");
    t.write("big.txt", &body("new"));
    let (mut h, id, _dir) = open(&t);
    let key = DiffKey::Unstaged("big.txt".into());
    h.state_mut().view(id).selected_file = Some((key.clone(), "big.txt".into()));
    send(&mut h, Cmd::LoadDiff(id, key));
    for side_by_side in [false, true] {
        h.state_mut().view(id).side_by_side = side_by_side;
        h.run_steps(3);
        let drawn = h
            .query_all(egui_kittest::kittest::by().predicate(|n| {
                n.value().is_some_and(|v| v.contains("old ")) || n.label().is_some_and(|v| v.contains("old "))
            }))
            .count();
        assert!(
            (1..200).contains(&drawn),
            "{drawn} lines, side by side: {side_by_side}"
        );
    }
}
