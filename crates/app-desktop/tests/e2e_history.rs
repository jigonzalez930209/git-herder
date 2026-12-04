//! End-to-end: recover a commit a reset left behind, from the reflog (round trip: lost →
//! branch → reachable again), and browse / export the files of a commit.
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
fn recover_a_lost_commit_from_the_reflog() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "keep");
    r.commit_file("b.txt", "precious\n", "precious work");
    let lost = r.head();
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let (mut h, id) = open(&r);

    send(&mut h, Cmd::ShowView(id, InspectorTab::Tools));
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reflog")
        .click();
    h.run_steps(2);
    h.get_by_label("Load reflog").click();
    settle(&mut h);
    let entries = h.state().views[&id].reflog.clone().expect("reflog loaded");
    let i = entries
        .iter()
        .position(|e| e.oid == lost && e.lost)
        .expect("the reset-away commit is marked lost");
    h.get_by_label_contains("1 lost");

    // Create a branch on it from its row, named through the prompt.
    h.get_all_by_label("Create branch here…")
        .nth(i)
        .expect("row button")
        .click();
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::Text("rescued".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(
        r.git(&["rev-parse", "rescued"]).trim(),
        lost,
        "branch points at the lost commit"
    );
    send(&mut h, Cmd::LoadReflog(id));
    settle(&mut h);
    let entries = h.state().views[&id].reflog.clone().unwrap();
    assert!(
        entries.iter().filter(|e| e.oid == lost).all(|e| !e.lost),
        "reachable again"
    );
    h.state_mut().shutdown();
}

#[test]
fn browse_and_export_the_files_of_a_commit() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("src/net/retry.rs", "fn retry() {}\n", "add retry");
    let old = r.head();
    r.commit_file("src/net/retry.rs", "fn retry() { /* v2 */ }\n", "change retry");
    let (mut h, id) = open(&r);

    send(&mut h, Cmd::SelectCommit(id, old.clone()));
    settle(&mut h);
    h.get_by_label("Browse files").click();
    settle(&mut h);
    h.get_by_label("src/").click();
    settle(&mut h);
    h.get_by_label("net/").click();
    settle(&mut h);
    let tb = h.state().views[&id].tree.clone().expect("browsing");
    assert_eq!(tb.dir, "src/net");
    assert_eq!(
        tb.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
        vec!["retry.rs"]
    );
    h.get_by_label("retry.rs");

    // Export it as it was at that commit (what Save as… and Open do).
    let out = tempfile::tempdir().unwrap();
    let dest = out.path().join("retry.rs");
    h.state()
        .engine
        .export_file(id, r.path(), old, "src/net/retry.rs".into(), dest.clone(), false);
    settle(&mut h);
    assert_eq!(
        std::fs::read_to_string(&dest).unwrap(),
        "fn retry() {}\n",
        "the old version"
    );
    h.state_mut().shutdown();
}
