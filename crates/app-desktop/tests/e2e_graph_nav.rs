//! End-to-end: finding your way in the graph — branch focus, "Go to", collapse merged
//! branches, scroll-bar markers and the diff preview in the unfolded details. Driven
//! through the accessibility tree; checked with the layout probe (no screenshots).
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::ui::probe;
use repo_store::ProjectId;
use test_fixtures::{TestRepo, hermetic_env};

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// main with 6 merged feature branches and 6 unmerged ones, each tagged.
fn repo() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    for i in 0..12 {
        r.checkout_new(&format!("feature/f{i}"));
        r.commit_file(
            &format!("f{i}.txt"),
            &format!("line {i}\n"),
            &format!("feat: work {i}"),
        );
        r.git(&["tag", &format!("v0.{i}.0")]);
        r.git(&["checkout", "-q", "main"]);
        r.commit_file("a.txt", &format!("a{i}\n"), &format!("chore: main {i}"));
    }
    for i in 0..6 {
        r.git(&[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            &format!("Merge {i}"),
            &format!("feature/f{i}"),
        ]);
    }
    r
}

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

fn open(r: &TestRepo) -> (Harness<'static, App>, ProjectId) {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([2200.0, 1000.0])
        .build_eframe(move |cc| {
            probe::enable(&cc.egui_ctx);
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

fn row_of(h: &Harness<'_, App>, id: ProjectId, summary: &str) -> String {
    let v = &h.state().views[&id];
    v.commits
        .iter()
        .find(|c| c.summary == summary)
        .expect("commit")
        .oid
        .clone()
}

/// Dim factor recorded for each drawn row.
fn dims(h: &Harness<'_, App>) -> std::collections::HashMap<String, f32> {
    probe::shapes(&h.ctx)
        .into_iter()
        .filter(|s| s.kind == "dim")
        .map(|s| (s.key, s.rect.width()))
        .collect()
}

fn type_in(h: &mut Harness<'_, App>, field: &str, text: &str) {
    h.get_by_label(field).click();
    h.run_steps(1);
    h.input_mut().events.push(egui::Event::Text(text.into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

#[test]
fn focus_a_branch_from_the_context_menu_dims_the_rest() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let r = repo();
    let (mut h, id) = open(&r);
    let label = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        n.label().is_some_and(|l| l.starts_with("feat: work 8"))
    };
    h.get_by(label).hover();
    h.run_steps(2);
    h.get_by(label).click_secondary();
    h.run_steps(2);
    h.get_by_label("Focus feature/f8").click();
    h.run_steps(3);
    assert_eq!(
        h.state().views[&id].prefs.focus_branch.as_deref(),
        Some("feature/f8")
    );
    let d = dims(&h);
    let f8 = row_of(&h, id, "feat: work 8");
    let init = row_of(&h, id, "init");
    let other = row_of(&h, id, "feat: work 9");
    assert_eq!(d[&f8], 1.0, "the focused branch's tip is bright");
    assert_eq!(d[&init], 1.0, "its ancestors too");
    assert!(d[&other] < 1.0, "another branch is dimmed");
    // The toolbar shows the focus; clicking it ends the focus.
    h.get_by_label_contains("Focus: feature/f8").click();
    h.run_steps(3);
    assert!(h.state().views[&id].prefs.focus_branch.is_none());
    assert!(dims(&h).values().all(|d| *d == 1.0));
    h.state_mut().shutdown();
}

#[test]
fn go_to_a_tag_or_hash_selects_and_scrolls() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let r = repo();
    let (mut h, id) = open(&r);
    type_in(&mut h, "Go to tag, hash, date…", "v0.2.0");
    let want = row_of(&h, id, "feat: work 2");
    assert_eq!(h.state().views[&id].selected.as_deref(), Some(want.as_str()));
    let shown: Vec<String> = probe::shapes(&h.ctx)
        .into_iter()
        .filter(|s| s.kind == "row")
        .map(|s| s.key)
        .collect();
    assert!(shown.contains(&want), "scrolled into view");
    // A hash prefix.
    let init = row_of(&h, id, "init");
    h.state_mut().view(id).goto.clear();
    type_in(&mut h, "Go to tag, hash, date…", &init[..8]);
    assert_eq!(h.state().views[&id].selected.as_deref(), Some(init.as_str()));
    h.state_mut().shutdown();
}

#[test]
fn collapse_merged_hides_merged_branches_only() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let r = repo();
    let (mut h, id) = open(&r);
    let before = h.state().views[&id].commits.len();
    h.get_by_label("Collapse merged").click();
    settle(&mut h);
    let v = &h.state().views[&id];
    assert!(v.prefs.collapse_merged);
    let has = |s: &str| v.commits.iter().any(|c| c.summary == s);
    assert!(!has("feat: work 0"), "merged branch folded into its merge");
    assert!(has("feat: work 9"), "unmerged branch still shown");
    assert!(v.commits.len() < before);
    h.state_mut().shutdown();
}

#[test]
fn scroll_bar_markers_jump_to_tags() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let r = repo();
    let (mut h, id) = open(&r);
    h.run_steps(2);
    let target = row_of(&h, id, "feat: work 0");
    let m = probe::shapes(&h.ctx)
        .into_iter()
        .find(|s| s.kind == "marker" && s.key == target)
        .expect("a tag marker on the scroll bar");
    h.input_mut()
        .events
        .push(egui::Event::PointerMoved(m.rect.center()));
    h.run_steps(1);
    for pressed in [true, false] {
        h.input_mut().events.push(egui::Event::PointerButton {
            pos: m.rect.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(1);
    }
    h.run_steps(2);
    assert_eq!(h.state().views[&id].selected.as_deref(), Some(target.as_str()));
    h.state_mut().shutdown();
}

#[test]
fn unfolded_details_preview_the_selected_file() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let r = repo();
    let (mut h, id) = open(&r);
    h.get_by(|n| n.label().is_some_and(|l| l.starts_with("feat: work 9")))
        .click();
    settle(&mut h);
    assert!(h.state().views[&id].inline_open);
    // The panel's file (the Commit view lists it too): the first one is the panel's.
    h.get_all_by_label("f9.txt")
        .next()
        .expect("file in the panel")
        .click();
    h.run_steps(3);
    let p = probe::shapes(&h.ctx)
        .into_iter()
        .find(|s| s.kind == "inline-preview");
    assert!(
        p.is_some_and(|p| p.key == "f9.txt" && p.rect.height() > 4.0),
        "diff preview shown"
    );
    h.state_mut().shutdown();
}
