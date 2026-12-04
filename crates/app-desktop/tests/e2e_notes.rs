//! End-to-end: a note on a commit (add, show, remove) and a range diff after a rewrite.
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

/// Types into the text field named `label` (the visible label has the same name).
fn type_into(h: &mut Harness<'_, App>, label: &str, text: &str) {
    let by = || {
        egui_kittest::kittest::by()
            .label(label)
            .role(egui::accesskit::Role::TextInput)
    };
    h.get(by()).click();
    h.run_steps(1);
    h.get(by()).type_text(text);
    h.run_steps(1);
}

#[test]
fn add_edit_and_remove_a_note_on_a_commit() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    let oid = r.commit_file("a.txt", "a\n", "first");
    let (mut h, id) = open(&r);
    send(&mut h, Cmd::SelectCommit(id, oid.clone()));
    settle(&mut h);

    h.get_by_label("Add note…").click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
        .type_text("reviewed by QA");
    h.run_steps(2);
    h.get_by_label("Save note").click();
    settle(&mut h);
    assert_eq!(r.git(&["notes", "show", &oid]).trim(), "reviewed by QA");
    let d = h.state().views[&id].details.clone().expect("details");
    assert_eq!(d.note.as_deref(), Some("reviewed by QA"));
    h.get_by_label("reviewed by QA");

    h.get_by_label("Remove note").click();
    settle(&mut h);
    assert!(r.git(&["notes", "list"]).trim().is_empty());
    assert_eq!(h.state().views[&id].details.clone().unwrap().note, None);
    h.get_by_label("Add note…");
}

#[test]
fn range_diff_after_a_rewrite() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("base.txt", "base\n", "base");
    r.git(&["tag", "base"]);
    r.commit_file("a.txt", "1\n2\n3\n4\n5\na\n", "edit a");
    r.commit_file("c.txt", "c\n", "drop c");
    r.git(&["tag", "old"]);
    r.git(&["reset", "-q", "--hard", "base"]);
    r.commit_file("a.txt", "1\n2\n3\n4\n5\na2\n", "edit a");
    let (mut h, id) = open(&r);

    send(&mut h, Cmd::ShowView(id, InspectorTab::Tools));
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Range diff")
        .click();
    h.run_steps(2);
    type_into(&mut h, "Old range", "base..old");
    type_into(&mut h, "New range", "base..HEAD");
    h.run_steps(2);
    h.get_by_label("Compare").click();
    settle(&mut h);
    let rd = h.state().views[&id]
        .range_diff
        .clone()
        .expect("loaded")
        .expect("no error");
    assert_eq!(rd.len(), 2, "{rd:?}");
    h.get_by_label("0 same, 1 changed, 0 added, 1 removed");
    // A changed pair unfolds to the diff of its two patches.
    h.get_by_label_contains("!  edit a").click();
    h.run_steps(2);
    h.get_by_label_contains("a2");
}
