//! What the interface offers in the less common moments: conflicts, a switch Git refuses,
//! amending, long diffs.
use std::time::{Duration, Instant};

use crisol::egui;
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
    let (mut h, dir) = welcome();
    send(&mut h, Cmd::AddPath(repo.path().to_path_buf()));
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    (h, id, dir)
}

/// The app without repositories.
fn welcome() -> (Harness<'static, App>, tempfile::TempDir) {
    hermetic_env();
    let dir = tempfile::tempdir().unwrap();
    let config_dir = dir.path().to_path_buf();
    let h = Harness::builder()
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
    (h, dir)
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

#[test]
fn the_welcome_screen_offers_to_clone_and_scan() {
    let (mut h, dir) = welcome();
    h.run_steps(3);
    for size in [[1280.0, 800.0], [640.0, 420.0]] {
        h.set_size(size.into());
        h.run_steps(5);
        // The sidebar offers the same actions: the welcome screen's are further right.
        let find = |label: &str| {
            h.query_all_by_label(label)
                .map(|n| n.rect())
                .filter(|r| r.top() > 70.0) // not the "+" of the tab bar
                .max_by(|a, b| a.left().total_cmp(&b.left()))
                .unwrap_or_else(|| panic!("no {label:?} at {size:?}"))
        };
        // Not clicked: scanning opens the system's folder dialog.
        let rows = [
            "Welcome to Git Herder",
            "Add repository…",
            "Clone repository…",
            "Scan folder for repositories…",
        ]
        .map(find);
        for r in rows {
            assert!(r.left() > 160.0 && r.bottom() < size[1], "{r:?} at {size:?}");
        }
        for w in rows.windows(2) {
            assert!(w[0].bottom() <= w[1].top(), "{w:?} at {size:?}");
        }
    }
    h.query_all_by_label("Clone repository…")
        .max_by(|a, b| a.rect().left().total_cmp(&b.rect().left()))
        .unwrap()
        .click();
    h.run_steps(3);
    assert!(h.state().clone.is_some(), "the clone dialog opens");
    // What scanning does with the chosen folder.
    let repo = dir.path().join("work/one");
    std::fs::create_dir_all(&repo).unwrap();
    test_fixtures::git(&repo, &["init", "-q"]);
    h.state().engine.scan_root(dir.path().join("work"));
    settle(&mut h);
    assert_eq!(h.state().store.data.projects.len(), 1);
}

#[test]
fn closing_the_clone_dialog_stops_the_clone() {
    // A server that accepts and never answers: the clone would wait for minutes.
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("git://{}/x.git", server.local_addr().unwrap());
    let (accepted, connected) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let held = server.accept();
        let _ = accepted.send(());
        std::thread::sleep(Duration::from_secs(120));
        drop(held);
    });
    let (mut h, dir) = welcome();
    let dest = dir.path().join("cloned");
    send(&mut h, Cmd::CloneDialog);
    let c = h.state_mut().clone.as_mut().unwrap();
    c.url = url;
    c.dest = dest.display().to_string();
    h.run_steps(3);
    h.get_by_label("Clone").click();
    h.run_steps(3);
    assert!(h.state().clone.as_ref().unwrap().running);
    connected
        .recv_timeout(Duration::from_secs(30))
        .expect("Git reached the server");
    h.run_steps(1);
    h.get_by_label("Cancel").click();
    let t0 = Instant::now();
    settle(&mut h);
    assert!(t0.elapsed() < Duration::from_secs(20), "took {:?}", t0.elapsed());
    assert!(h.state().clone.is_none());
    assert!(!dest.exists(), "nothing half-cloned is left");
    assert!(h.state().store.data.projects.is_empty());
}

#[test]
fn removing_a_repository_asks_and_keeps_the_files() {
    let t = diverged();
    let (mut h, id, _dir) = open(&t);
    let name = h.state().store.data.projects[0].name.clone();
    // The sidebar row is the leftmost widget with the name.
    let row = |h: &Harness<'_, App>| {
        h.query_all_by_label(&name)
            .map(|n| n.rect())
            .min_by(|a, b| a.left().total_cmp(&b.left()))
            .expect("sidebar row")
            .center()
    };
    let at = row(&h);
    h.hover_at(at);
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        h.run_steps(2);
    }
    h.get_by_label_contains("Remove from workspace").click();
    h.run_steps(5);
    assert!(h.state().store.project(id).is_some(), "asks first");
    assert!(h.query_by_label("The files stay on disk.").is_some());
    h.get_by_label("Remove").click();
    settle(&mut h);
    assert!(h.state().store.project(id).is_none());
    assert!(t.path().join("a.txt").exists());
}

/// The update window offers the next step, and only that.
#[test]
fn the_update_window_follows_the_update() {
    use git_herder::update::ui::State;
    use git_herder::update::{Asset, Kind, Next, Target};
    let (mut h, _dir) = welcome();
    let asset = Asset {
        name: "git-herder-v9.9.9-linux-x86_64.tar.gz".into(),
        url: String::new(),
        sha256: String::new(),
        size: 14_700_000,
    };
    let show = |h: &mut Harness<'_, App>, state| {
        h.state_mut().updates.state = state;
        h.state_mut().updates.open = true;
        h.run_steps(4);
    };
    show(&mut h, State::UpToDate);
    assert!(h.query_by_label("You have the latest version.").is_some());
    show(&mut h, State::Available("9.9.9".into(), Some(asset.clone())));
    assert!(h.query_by_label("Version 9.9.9 is available").is_some());
    assert!(h.query_by_label("Update 9.9.9 available").is_some(), "status bar");
    h.get_by_label("Download");
    show(&mut h, State::Available("9.9.9".into(), None));
    assert!(h.query_by_label("Download").is_none());
    show(&mut h, State::Ready("9.9.9".into(), asset, "x".into()));
    h.get_by_label("Install");
    let next = Next::Restart(Target {
        kind: Kind::LinuxBinary,
        path: "x".into(),
    });
    show(&mut h, State::Installed("9.9.9".into(), next.clone()));
    assert!(h.state().updates.next.is_none());
    h.get_by_label("Restart now").click();
    h.run_steps(2);
    assert_eq!(h.state().updates.next, Some(next));
    // Closing the window keeps what was found.
    h.state_mut().updates.open = false;
    h.run_steps(2);
    assert!(h.query_by_label("Update 9.9.9 available").is_some());
}
