//! End-to-end: global search in the changes' content (pickaxe) with a path filter, and
//! the activity timeline (the user's own commits across repositories, Markdown export).
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options, freeze_clock};
use git_herder::engine::SearchSpec;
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

fn harness(repos: &[&TestRepo]) -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1300.0, 850.0])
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

#[test]
fn content_search_and_activity_timeline() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut api = TestRepo::new();
    api.commit_file("src/net.rs", "fn main() {}\n", "init api");
    api.commit_file("src/net.rs", "const RETRY_DELAY: u32 = 5;\n", "tune the client");
    api.commit_file("docs/notes.md", "RETRY_DELAY explained\n", "docs");
    // A teammate's commit: not in my timeline.
    api.write("other.txt", "x\n");
    api.git(&["add", "other.txt"]);
    api.git(&["commit", "-q", "--author=Ana <ana@example.com>", "-m", "by Ana"]);
    let mut web = TestRepo::new();
    web.commit_file("index.html", "<p>hi</p>\n", "init web");
    let mut h = harness(&[&api, &web]);
    let ids = h.state().store.data.sorted_ids();

    // Content: the commits that added the text, not the ones whose message mentions it.
    send(
        &mut h,
        Cmd::GlobalSearch(SearchSpec {
            text: "RETRY_DELAY".into(),
            content: true,
            path: None,
        }),
    );
    settle(&mut h);
    let mut found: Vec<String> = h
        .state()
        .global_search
        .results
        .iter()
        .map(|(_, c)| c.summary.clone())
        .collect();
    found.sort();
    assert_eq!(found, vec!["docs", "tune the client"]);
    // With a path filter only the code commit is left.
    send(
        &mut h,
        Cmd::GlobalSearch(SearchSpec {
            text: "RETRY_DELAY".into(),
            content: true,
            path: Some("src".into()),
        }),
    );
    settle(&mut h);
    let r = &h.state().global_search.results;
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].0, r[0].1.summary.as_str()), (ids[0], "tune the client"));

    // Timeline: "now" is a day after the fixtures' commits.
    freeze_clock(1_700_000_000 + 86_400);
    send(&mut h, Cmd::LoadActivity(7));
    settle(&mut h);
    let tl = &h.state().timeline;
    let mine: Vec<&str> = tl.items.iter().map(|(_, c)| c.summary.as_str()).collect();
    assert_eq!(mine.len(), 4, "my commits in both repositories: {mine:?}");
    assert!(!mine.contains(&"by Ana"), "a teammate's commit is not mine");
    let names = |id| {
        h.state()
            .store
            .project(id)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    };
    let md = git_herder::ui::timeline::markdown(&tl.items, &names);
    assert!(md.starts_with("## 2023-11-1"), "{md}");
    assert!(md.contains("  - tune the client (`"), "{md}");
    // A range with nothing in it.
    freeze_clock(1_700_000_000 + 400 * 86_400);
    send(&mut h, Cmd::LoadActivity(1));
    settle(&mut h);
    assert!(h.state().timeline.items.is_empty());
    h.state_mut().shutdown();
}
