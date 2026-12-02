//! End-to-end tests of the commit table without screenshots: the app runs on a real
//! repository, is driven through its accessibility tree (clicks, keys) and the layout
//! probe (`ui::probe`) reports what was drawn where. The tests check layout rules —
//! nothing overlaps, text starts after its row's lanes, the details unfold under their
//! row — so they hold on every OS, font and renderer.
use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::Rect;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::ui::probe::{self, Shape};
use repo_store::ProjectId;
use test_fixtures::{TestRepo, hermetic_env};

/// The UI language is process-global: one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Twelve feature branches (each with a tag), six merged back, one commit carrying many
/// refs, long summaries: the worst case for lanes and badges.
fn busy_repo() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init: first commit of the project");
    for i in 0..12 {
        r.checkout_new(&format!("feature/a-rather-long-branch-name-{i}"));
        r.commit_file(
            &format!("f{i}.txt"),
            "x\n",
            &format!("feat: work on branch {i} with a summary that is fairly long"),
        );
        r.git(&["tag", &format!("v0.{i}.0-beta")]);
        if i == 3 {
            for t in 0..8 {
                r.git(&["tag", &format!("release-candidate-{t}")]);
            }
        }
        r.git(&["checkout", "-q", "main"]);
        r.commit_file("a.txt", &format!("a{i}\n"), &format!("chore: commit on main {i}"));
    }
    for i in 0..6 {
        r.git(&[
            "merge",
            "-q",
            "--no-ff",
            "-m",
            &format!("Merge branch {i}"),
            &format!("feature/a-rather-long-branch-name-{i}"),
        ]);
    }
    r
}

fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        h.run_steps(3);
        if h.state().engine.sched.is_idle() && !h.state().watcher.has_pending() {
            h.run_steps(4);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("UI did not settle within 60 s");
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
}

fn open(size: [f32; 2], repo: &TestRepo) -> (Harness<'static, App>, ProjectId) {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder().with_size(size).build_eframe(move |cc| {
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
    send(&mut h, Cmd::AddPath(repo.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    (h, id)
}

/// Shapes of the last frame, grouped by commit.
struct Frame {
    all: Vec<Shape>,
}

impl Frame {
    fn take(h: &Harness<'_, App>) -> Self {
        Self {
            all: probe::shapes(&h.ctx),
        }
    }
    fn one(&self, kind: &str) -> Option<Rect> {
        self.all.iter().find(|s| s.kind == kind).map(|s| s.rect)
    }
    fn of(&self, kind: &str, key: &str) -> Vec<Rect> {
        self.all
            .iter()
            .filter(|s| s.kind == kind && s.key == key)
            .map(|s| s.rect)
            .collect()
    }
    fn rows(&self) -> Vec<(String, Rect)> {
        let mut rows: Vec<_> = self
            .all
            .iter()
            .filter(|s| s.kind == "row")
            .map(|s| (s.key.clone(), s.rect))
            .collect();
        rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
        rows
    }
}

const EPS: f32 = 0.5;

fn overlap(a: Rect, b: Rect) -> bool {
    let i = a.intersect(b);
    i.width() > EPS && i.height() > EPS
}

/// The layout rules every frame of the commit table must follow.
fn check_layout(f: &Frame, ctx: &str) {
    let rows = f.rows();
    assert!(!rows.is_empty(), "{ctx}: no rows drawn");
    let view = f.one("graph-view").expect("graph viewport");
    let content = f.one("graph-content").expect("graph content");
    assert!(
        content.width() + EPS >= view.width(),
        "{ctx}: content narrower than the pane"
    );
    // Whatever is drawn in the content must be reachable: nothing past its right edge,
    // and no sideways scroll unless the content really needs more than the pane.
    for sh in &f.all {
        if sh.kind.starts_with("col-") && sh.kind != "col-header" && sh.kind != "col-handle" {
            assert!(
                sh.rect.right() <= content.right() + EPS,
                "{ctx}: {} past the content",
                sh.kind
            );
        }
    }

    let inline: HashMap<String, Rect> = f
        .all
        .iter()
        .filter(|s| s.kind == "inline")
        .map(|s| (s.key.clone(), s.rect))
        .collect();
    for w in rows.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        assert!(
            a.1.bottom() <= b.1.top() + EPS,
            "{ctx}: rows {} and {} overlap",
            a.0,
            b.0
        );
        if let Some(p) = inline.get(&a.0) {
            assert!(p.top() >= a.1.bottom() - EPS, "{ctx}: details above their row");
            assert!(p.bottom() <= b.1.top() + EPS, "{ctx}: details cover the next row");
        }
    }
    for (oid, row) in &rows {
        let lanes = f.of("lanes", oid)[0];
        for d in f.of("dot", oid) {
            assert!(
                lanes.expand(EPS).contains_rect(d),
                "{ctx}: {oid} dot outside its lanes"
            );
        }
        let badges = f.of("badge", oid);
        let summary = f.of("summary", oid);
        let cols: Vec<Rect> = ["col-hash", "col-author", "col-date"]
            .iter()
            .flat_map(|k| f.of(k, oid))
            .collect();
        // Text starts after this row's own lanes.
        for r in badges.iter().chain(&summary) {
            assert!(
                r.left() >= lanes.right() - EPS,
                "{ctx}: {oid} text over the lanes"
            );
            assert!(
                row.expand(EPS).contains_rect(*r),
                "{ctx}: {oid} text outside its row"
            );
        }
        // Badges never overlap each other, the summary or the fixed columns.
        for (i, a) in badges.iter().enumerate() {
            for b in &badges[i + 1..] {
                assert!(!overlap(*a, *b), "{ctx}: {oid} badges overlap");
            }
            for s in &summary {
                assert!(!overlap(*a, *s), "{ctx}: {oid} badge over the summary");
            }
            for c in &cols {
                assert!(!overlap(*a, *c), "{ctx}: {oid} badge over a column");
            }
        }
        for s in &summary {
            assert!(
                s.width() >= 40.0 - EPS,
                "{ctx}: {oid} summary squeezed to {}",
                s.width()
            );
            for c in &cols {
                assert!(!overlap(*s, *c), "{ctx}: {oid} summary over a column");
            }
        }
        for (i, a) in cols.iter().enumerate() {
            for b in &cols[i + 1..] {
                assert!(!overlap(*a, *b), "{ctx}: {oid} columns overlap");
            }
            assert!(a.right() <= row.right() + EPS, "{ctx}: {oid} column past the row");
        }
    }
}

const SIZES: [[f32; 2]; 3] = [[1400.0, 850.0], [1024.0, 768.0], [640.0, 420.0]];

#[test]
fn layout_rules_hold_at_every_size_and_mode() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    for size in SIZES {
        let (mut h, id) = open(size, &repo);
        let n = h.state().views[&id].rows.len();
        assert!(n > 30, "the busy repository loaded ({n} rows)");
        // Top, middle (many refs) and bottom of the history.
        for row in [0, n / 2, n - 1] {
            h.state_mut().view(id).scroll_to_row = Some(row);
            h.run_steps(3);
            check_layout(&Frame::take(&h), &format!("{size:?} row {row}"));
        }
        // Compact: no columns at all.
        h.state_mut().view(id).prefs.compact = true;
        h.run_steps(3);
        let f = Frame::take(&h);
        check_layout(&f, &format!("{size:?} compact"));
        assert!(
            !f.all.iter().any(|s| s.kind.starts_with("col-")),
            "compact shows no columns"
        );
        h.state_mut().view(id).prefs.compact = false;
        h.run_steps(3);
        h.state_mut().shutdown();
    }
}

#[test]
fn text_hugs_each_rows_lanes() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, _id) = open([1400.0, 850.0], &repo);
    h.run_steps(3);
    let f = Frame::take(&h);
    // Rows with fewer lanes start their text further left (no common, widest gutter).
    let starts: Vec<f32> = f
        .rows()
        .iter()
        .filter_map(|(oid, _)| f.of("summary", oid).first().map(|s| s.left()))
        .collect();
    let (min, max) = starts
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    assert!(max - min > 40.0, "text start follows the lanes ({min}..{max})");
    // Setting off: one aligned column after the widest lane, and the rules still hold.
    h.state_mut().store.data.settings.graph_follow_lanes = false;
    h.run_steps(3);
    let f = Frame::take(&h);
    check_layout(&f, "aligned column");
    let starts: Vec<f32> = f
        .rows()
        .iter()
        .filter(|(oid, _)| f.of("badge", oid).is_empty())
        .filter_map(|(oid, _)| f.of("summary", oid).first().map(|s| s.left()))
        .collect();
    assert!(starts.len() > 5);
    assert!(
        starts.iter().all(|x| (x - starts[0]).abs() < EPS),
        "with the setting off every summary starts in one column: {starts:?}"
    );
    h.state_mut().shutdown();
}

#[test]
fn narrow_pane_scrolls_sideways_instead_of_overlapping() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, _id) = open([640.0, 420.0], &repo);
    h.run_steps(3);
    let f = Frame::take(&h);
    let view = f.one("graph-view").unwrap();
    let content = f.one("graph-content").unwrap();
    assert!(
        content.width() > view.width() + 10.0,
        "narrow pane: the table is wider than the pane ({} vs {})",
        content.width(),
        view.width()
    );
    check_layout(&f, "narrow");
    h.state_mut().shutdown();
}

#[test]
fn clicking_a_commit_unfolds_and_folds_its_details() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, id) = open([1400.0, 850.0], &repo);
    let row_label = |n: &egui_kittest::kittest::AccessKitNode<'_>| {
        n.label()
            .is_some_and(|l| l.starts_with("chore: commit on main 5"))
    };
    // First click: selected, details under the row, inspector on the same commit.
    h.get_by(row_label).click();
    settle(&mut h);
    let oid = h.state().views[&id].selected.clone().expect("selected");
    assert!(h.state().views[&id].inline_open);
    let f = Frame::take(&h);
    assert_eq!(
        f.of("inline", &oid).len(),
        1,
        "details drawn under the clicked row"
    );
    check_layout(&f, "inline open");
    assert_eq!(
        h.state().views[&id].details.as_ref().map(|d| d.oid.as_str()),
        Some(oid.as_str()),
        "the inspector shows the same commit"
    );
    // Second click on the same row folds them.
    h.get_by(row_label).click();
    h.run_steps(3);
    assert!(!h.state().views[&id].inline_open);
    assert!(Frame::take(&h).of("inline", &oid).is_empty());
    // Keyboard: Enter unfolds, ↓ moves the details with the selection, Esc folds.
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().views[&id].inline_open);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    let next = h.state().views[&id].selected.clone().unwrap();
    assert_ne!(next, oid);
    assert_eq!(
        Frame::take(&h).of("inline", &next).len(),
        1,
        "details follow the selection"
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().views[&id].inline_open);
    // Turned off in Filters: a click selects without unfolding.
    h.state_mut().view(id).prefs.no_inline_details = true;
    h.get_by(row_label).click();
    h.run_steps(3);
    assert!(Frame::take(&h).all.iter().all(|s| s.kind != "inline"));
    h.state_mut().shutdown();
}

#[test]
fn compact_button_hides_the_columns() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, id) = open([1400.0, 850.0], &repo);
    assert!(Frame::take(&h).all.iter().any(|s| s.kind == "col-hash"));
    h.get_by_label("Compact").click();
    h.run_steps(3);
    assert!(h.state().views[&id].prefs.compact);
    assert!(!Frame::take(&h).all.iter().any(|s| s.kind.starts_with("col-")));
    h.state_mut().shutdown();
}

fn pointer(h: &mut Harness<'_, App>, pos: egui::Pos2, button: egui::PointerButton, pressed: bool) {
    h.input_mut().events.push(egui::Event::PointerMoved(pos));
    h.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
}

#[test]
fn columns_resize_and_reorder_from_the_header() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, id) = open([2200.0, 900.0], &repo);
    h.run_steps(3);
    let f = Frame::take(&h);
    // Wide window: the table fits, no sideways scroll, every column inside the pane.
    let view = f.one("graph-view").unwrap();
    assert!(
        f.one("graph-content").unwrap().width() <= view.width() + EPS,
        "no sideways scroll needed"
    );
    assert!(
        f.of("col-header", "col-date")[0].right() <= view.right() + EPS,
        "date column visible"
    );
    // The header sits exactly over its column.
    let head = f.of("col-header", "col-author")[0];
    let (oid, _) = f.rows()[1].clone();
    let cell = f.of("col-author", &oid)[0];
    assert!((head.left() - cell.left()).abs() < EPS && (head.width() - cell.width()).abs() < EPS);

    // Drag the author column's left edge 60 pt to the left: 60 pt wider, saved.
    let handle = f.of("col-handle", "col-author")[0].center();
    pointer(&mut h, handle, egui::PointerButton::Primary, true);
    h.run_steps(1);
    for dx in [10.0, 30.0, 60.0] {
        h.input_mut()
            .events
            .push(egui::Event::PointerMoved(handle - egui::vec2(dx, 0.0)));
        h.run_steps(1);
    }
    pointer(
        &mut h,
        handle - egui::vec2(60.0, 0.0),
        egui::PointerButton::Primary,
        false,
    );
    h.run_steps(3);
    let f = Frame::take(&h);
    let wider = f.of("col-author", &oid)[0];
    assert!(
        (wider.width() - (cell.width() + 60.0)).abs() < 2.0,
        "{} -> {}",
        cell.width(),
        wider.width()
    );
    assert!(
        h.state().views[&id]
            .prefs
            .col_widths
            .get(1)
            .is_some_and(|w| *w > 0)
    );
    check_layout(&f, "resized column");

    // Right-click the Date header → Move left: date now before author.
    h.get_by_label_contains("Date column").hover();
    h.run_steps(2);
    h.get_by_label_contains("Date column").click_secondary();
    h.run_steps(1);
    h.run_steps(1);
    h.get_by_label("Move left").click();
    h.run_steps(3);
    let f = Frame::take(&h);
    assert!(f.of("col-date", &oid)[0].left() < f.of("col-author", &oid)[0].left());
    check_layout(&f, "reordered columns");
    h.state_mut().shutdown();
}

#[test]
fn a_table_that_fits_has_no_sideways_scroll_and_every_column_visible() {
    let _s = serial();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let repo = busy_repo();
    let (mut h, _id) = open([2200.0, 900.0], &repo);
    h.run_steps(3);
    let f = Frame::take(&h);
    let view = f.one("graph-view").unwrap();
    assert!(
        f.one("graph-content").unwrap().width() <= view.width() + EPS,
        "no sideways scroll needed"
    );
    let (oid, _) = f.rows()[1].clone();
    assert!(
        f.of("col-date", &oid)[0].right() <= view.right() + EPS,
        "date column visible"
    );
    h.state_mut().shutdown();
}
