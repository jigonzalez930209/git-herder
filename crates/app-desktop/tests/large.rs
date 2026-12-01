//! Large-repository stress test (100 000 commits, 10 000 tracked files, 2 000 untracked).
//! Every step is timed against a generous budget meant for shared CI runners.
//! Run: `cargo test --release -p git-herder --test large -- --ignored --nocapture`
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_core::log::LogQuery;
use git_core::{CancelToken, Git, Repo};
use git_graph::{GraphLayout, SimpleNode};
use git_herder::app::{App, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

const COMMITS: usize = 100_000;
const TRACKED: usize = 10_000;
const UNTRACKED: usize = 2_000;

fn rss_mb() -> Option<f64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let kb = status
        .lines()
        .find(|l| l.starts_with("VmRSS:"))?
        .split_whitespace()
        .nth(1)?;
    Some(kb.parse::<f64>().ok()? / 1024.0)
}

fn timed<T>(label: &str, budget: Duration, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let out = f();
    let took = t.elapsed();
    println!("{label:<34} {took:>10.1?}  (budget {budget:?})");
    assert!(took <= budget, "{label} took {took:?}, budget {budget:?}");
    out
}

fn big_repo() -> TestRepo {
    let mut t = TestRepo::new();
    t.fast_history(COMMITS, 100);
    for i in 0..TRACKED {
        t.write(
            &format!("src/d{}/f{i}.rs", i % 100),
            &format!("pub fn f{i}() {{}}\n"),
        );
    }
    t.commit_all("add many files");
    for i in 0..UNTRACKED {
        t.write(&format!("new/n{i}.txt"), "x\n");
    }
    t
}

#[test]
#[ignore = "large-repository stress test; run explicitly with --release"]
fn large_repository_budgets() {
    hermetic_env();
    let t = timed("create fixture", Duration::from_secs(600), big_repo);
    let repo = Repo::new(Git::discover().unwrap(), t.path());
    let c = CancelToken::new();

    let st = timed(
        "status (10k tracked, 2k untracked)",
        Duration::from_secs(10),
        || repo.status(&c).unwrap(),
    );
    assert_eq!(st.untracked(), UNTRACKED);

    let first = timed("log: first page (500)", Duration::from_secs(3), || {
        repo.log(
            &LogQuery {
                limit: 500,
                ..Default::default()
            },
            &c,
        )
        .unwrap()
    });
    assert_eq!(first.len(), 500);

    let all = timed("log: 20 pages (10 000 commits)", Duration::from_secs(20), || {
        let mut out = Vec::new();
        for page in 0..20 {
            out.extend(
                repo.log(
                    &LogQuery {
                        skip: page * 500,
                        limit: 500,
                        ..Default::default()
                    },
                    &c,
                )
                .unwrap(),
            );
        }
        out
    });
    let nodes: Vec<SimpleNode> = all
        .iter()
        .map(|c| SimpleNode {
            id: c.oid.clone(),
            parents: c.parents.clone(),
            branches: Vec::new(),
        })
        .collect();
    timed("graph layout (10 000 rows)", Duration::from_millis(500), || {
        let mut l = GraphLayout::new();
        for page in nodes.chunks(500) {
            l.extend(page);
        }
        l.check_collisions().unwrap();
    });

    timed(
        "analytics: activity (50 000 commits)",
        Duration::from_secs(60),
        || git_analytics::activity::analyze_activity(&repo, 50_000, &c).unwrap(),
    );
    let disk = timed("analytics: disk breakdown", Duration::from_secs(60), || {
        git_analytics::disk::analyze_disk(&repo, &c).unwrap()
    });
    assert!(disk.tracked_files as usize >= TRACKED);
    timed("analytics: health", Duration::from_secs(30), || {
        git_analytics::health::analyze_health(&repo, Some(&disk), 1_700_000_000, &c).unwrap()
    });

    // The whole app with the large repository open.
    let dir = tempfile::tempdir().unwrap().keep();
    let mut h = Harness::builder()
        .with_size([1440.0, 900.0])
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
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, Cmd::AddPath(t.path().to_path_buf()));
    let id = h.state().store.data.projects[0].id;
    h.state_mut().handle(&ctx, Cmd::OpenTab(id));
    timed(
        "app: tab ready (status + first page)",
        Duration::from_secs(30),
        || {
            let start = Instant::now();
            while h
                .state()
                .views
                .get(&id)
                .is_none_or(|v| v.commits.is_empty() || v.status.is_none())
            {
                assert!(start.elapsed() < Duration::from_secs(30));
                h.run_steps(2);
                std::thread::sleep(Duration::from_millis(5));
            }
        },
    );
    // Diagnostic: the same frames with the Commit tab instead of Changes.
    if std::env::var_os("GH_LARGE_PROBE").is_some() {
        h.state_mut().view(id).tab = git_herder::state::InspectorTab::Branches;
        h.run_steps(3);
        let mut w = Duration::ZERO;
        for _ in 0..30 {
            let f = Instant::now();
            h.step();
            w = w.max(f.elapsed());
        }
        println!("probe: worst frame with Branches tab {w:?}");
        h.state_mut().view(id).tab = git_herder::state::InspectorTab::Changes;
        h.run_steps(3);
    }
    // Worst frame of 60, in three rounds; the best round counts. A real regression is
    // slow in every round, a hiccup of a shared CI machine only in one.
    let worst = (0..3)
        .map(|_| {
            let mut w = Duration::ZERO;
            for _ in 0..60 {
                let f = Instant::now();
                h.step();
                w = w.max(f.elapsed());
            }
            w
        })
        .min()
        .unwrap_or_default();
    println!("{:<34} {worst:>10.1?}  (budget 16ms)", "app: worst frame over 60");
    assert!(worst < Duration::from_millis(16), "worst frame {worst:?}");
    if let Some(mb) = rss_mb() {
        println!("{:<34} {mb:>8.1} MB  (budget 400 MB)", "resident memory");
        assert!(mb < 400.0, "RSS {mb:.1} MB");
    }
    h.state_mut().shutdown();
}
