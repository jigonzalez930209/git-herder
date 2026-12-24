//! End-to-end: a teammate pushes a branch that edits the same lines; after a fetch the
//! Conflict Radar names it (author, file, lines), the graph marks it, the rebase
//! rehearsal says where a rebase would stop — and the repository is untouched.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::ops::GitOp;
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

fn lines(edit: Option<(usize, &str)>) -> String {
    (1..=30)
        .map(|i| match edit {
            Some((n, t)) if n == i => t.to_owned(),
            _ => format!("line {i}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

#[test]
fn radar_names_the_branch_that_will_conflict() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut me = TestRepo::new();
    me.commit_file("src/parser.rs", &lines(None), "init");
    let remote = me.add_bare_remote();
    // Ana, on her clone, pushes a branch that rewrites line 12.
    let ana = TestRepo::clone_from(remote.path());
    ana.checkout_new("feature/lexer");
    ana.write("src/parser.rs", &lines(Some((12, "ana's twelve"))));
    ana.git(&[
        "commit",
        "-q",
        "-a",
        "--author=Ana <ana@example.com>",
        "-m",
        "lexer rewrite",
    ]);
    ana.git(&["push", "-q", "origin", "feature/lexer"]);
    // Meanwhile I change the same line locally.
    me.commit_file("src/parser.rs", &lines(Some((12, "my twelve"))), "my change");

    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([1800.0, 1000.0])
        .build_eframe(move |cc| {
            git_herder::ui::probe::enable(&cc.egui_ctx);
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
    send(&mut h, Cmd::AddPath(me.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    settle(&mut h);
    let refs = me.git(&["for-each-ref"]);

    // A fetch brings Ana's branch and re-runs the radar.
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Fetch {
                remote: None,
                prune: false,
            },
        ),
    );
    // The radar re-runs after the fetch (in the background, after interactive work).
    let start = Instant::now();
    loop {
        settle(&mut h);
        let v = &h.state().views[&id];
        let fresh = matches!(&v.radar, Some(Ok(r)) if r.unsupported || r.checked > 1 || !r.hits.is_empty());
        if fresh && !v.radar_loading {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "radar did not re-run: loading {}, {:?}, upstream {:?}",
            v.radar_loading,
            v.radar,
            v.status.as_ref().map(|s| &s.upstream)
        );
    }
    let r = h.state().views[&id]
        .radar
        .clone()
        .expect("radar ran")
        .expect("radar ok");
    if r.unsupported {
        eprintln!("git older than 2.38: skipped");
        return;
    }
    assert_eq!(r.hits.len(), 1, "{r:?}");
    let hit = &r.hits[0];
    assert_eq!(
        (hit.target.as_str(), hit.author.as_str()),
        ("origin/feature/lexer", "Ana")
    );
    assert_eq!(hit.conflicts[0].path, "src/parser.rs");
    let (a, b) = hit.conflicts[0].ranges[0];
    assert!(a <= 12 && 12 <= b);

    // The view names them; the rehearsal says where a rebase would stop.
    send(&mut h, Cmd::ShowView(id, InspectorTab::Radar));
    h.run_steps(3);
    h.get_by_label("Would conflict with origin/feature/lexer");
    h.get_by_label("last commit by Ana");
    h.get_by_label("Rehearse rebase").click();
    settle(&mut h);
    let (onto, res) = h.state().views[&id].rehearsal.clone().expect("rehearsed");
    assert_eq!(onto, "origin/feature/lexer");
    let stop = res.unwrap().1.expect("would stop");
    assert_eq!((stop.step, stop.summary.as_str()), (1, "my change"));
    // The graph marks the risky branch.
    let badges = git_herder::ui::probe::shapes(&h.ctx)
        .into_iter()
        .filter(|s| s.kind == "badge")
        .count();
    assert!(badges >= 2, "branch badge + conflict risk");
    h.get_by_label_contains("conflict risk");
    // Only simulated: my refs are unchanged (apart from the fetched remote branch).
    let after = me.git(&["for-each-ref"]);
    assert!(
        after
            .lines()
            .filter(|l| !l.contains("refs/remotes/"))
            .eq(refs.lines().filter(|l| !l.contains("refs/remotes/")))
    );
    h.state_mut().shutdown();
}
