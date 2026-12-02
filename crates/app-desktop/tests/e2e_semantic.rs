//! End-to-end: Semantic Git on a real history — a function moved to another file, then
//! reformatted, then changed: the commit summary says so, the File view shows its churn,
//! its semantic blame (ignoring the reformat) and its timeline across the move.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::semantic::FileSymbols;
use git_herder::state::InspectorTab;
use git_semantic::{Change, Event};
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

#[test]
fn moves_reformats_and_logic_changes_are_told_apart() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    let parse = "fn parse(s: &str) -> u32 {\n    s.len() as u32\n}\n";
    r.commit_file("src/util.rs", &format!("fn keep() {{}}\n{parse}"), "add parse");
    // Move it to its own file.
    r.write("src/util.rs", "fn keep() {}\n");
    r.write("src/parser.rs", parse);
    let moved = r.commit_all("move parse to parser.rs");
    // Reformat only.
    r.commit_file(
        "src/parser.rs",
        "fn parse(s: &str) -> u32 {\n    // bytes\n    s.len()  as u32\n}\n",
        "fmt",
    );
    // Real change.
    r.commit_file(
        "src/parser.rs",
        "fn parse(s: &str) -> u32 {\n    s.trim().len() as u32\n}\n",
        "trim before counting",
    );

    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1800.0, 1000.0])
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

    // Commit summary: a move, not a deletion plus an addition.
    send(&mut h, Cmd::SelectCommit(id, moved.clone()));
    settle(&mut h);
    let (_, files) = h.state().views[&id].semantic.clone().expect("summary");
    let all: Vec<Change> = files.unwrap().into_iter().flat_map(|f| f.changes).collect();
    assert!(
        all.contains(&Change::MovedTo {
            name: "parse".into(),
            file: "src/parser.rs".into()
        }),
        "{all:?}"
    );
    assert!(all.contains(&Change::MovedFrom {
        name: "parse".into(),
        file: "src/util.rs".into()
    }));
    send(&mut h, Cmd::ShowView(id, InspectorTab::Commit));
    h.run_steps(3);
    h.get_by_label_contains("parse moved to src/parser.rs");

    // File view: symbols, churn and semantic blame; the timeline crosses the move.
    send(&mut h, Cmd::LoadSymbols(id, "src/parser.rs".into()));
    settle(&mut h);
    let fs = h.state().views[&id].symbols.clone().unwrap().unwrap();
    let (_, steps) = fs.symbols.iter().find(|(s, _)| s.name == "parse").expect("parse");
    let events: Vec<Event> = steps.iter().map(|s| s.event).collect();
    assert_eq!(
        events,
        vec![
            Event::Changed { signature: false },
            Event::Reformatted,
            Event::Created
        ]
    );
    // The timeline crosses the move: Git followed the file into src/util.rs (rename
    // detection), or the move was recognised from the commit's other files.
    assert!(
        steps[2].rev.path == "src/util.rs" || steps[2].moved_from.as_deref() == Some("src/util.rs"),
        "{:?}",
        steps[2]
    );
    assert_eq!(FileSymbols::churn(steps), 1, "the reformat is not churn");
    assert_eq!(
        FileSymbols::blame(steps).unwrap().rev.summary,
        "trim before counting"
    );
    send(&mut h, Cmd::ShowView(id, InspectorTab::File));
    h.run_steps(3);
    h.get_by_label("parse").click();
    h.run_steps(2);
    let crossed = h.query_by_label("as src/util.rs").is_some()
        || h.query_by_label("(moved from src/util.rs)").is_some();
    assert!(crossed, "the timeline shows where it came from");
    h.state_mut().shutdown();
}

#[test]
fn a_move_git_does_not_call_a_rename_is_still_found() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    let others: String = (0..30)
        .map(|i| format!("fn other{i}() -> u32 {{\n    {i}\n}}\n"))
        .collect();
    let parse = "fn parse(s: &str) -> u32 {\n    s.len() as u32\n}\n";
    r.commit_file("src/util.rs", &format!("{others}{parse}"), "add parse");
    r.write("src/util.rs", &others);
    r.write("src/parser.rs", parse);
    let moved = r.commit_all("move parse out");
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1600.0, 900.0])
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
    send(&mut h, Cmd::LoadSymbols(id, "src/parser.rs".into()));
    settle(&mut h);
    let fs = h.state().views[&id].symbols.clone().unwrap().unwrap();
    let (_, steps) = fs.symbols.iter().find(|(s, _)| s.name == "parse").expect("parse");
    assert_eq!(steps.len(), 1);
    assert_eq!(
        (steps[0].rev.oid.as_str(), steps[0].event),
        (moved.as_str(), Event::Created)
    );
    assert_eq!(steps[0].moved_from.as_deref(), Some("src/util.rs"));
    h.state_mut().shutdown();
}
