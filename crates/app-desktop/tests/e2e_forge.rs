//! End-to-end: pull requests and CI from a recorded `gh` (a stand-in script returning
//! recorded JSON and logging its arguments; no network): the Pull requests view, the
//! `#N ✓` badge in the graph, checkout and create. Unix only (shell stand-in); the
//! parsers are covered on every OS by the unit tests in `forge`.
#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use git_herder::state::InspectorTab;
use git_herder::ui::probe;
use test_fixtures::{TestRepo, hermetic_env};

const PRS: &str = r#"[{"number":12,"title":"Retry with backoff","headRefName":"feat/retry","state":"OPEN",
 "isDraft":false,"url":"https://github.com/o/r/pull/12","reviewDecision":"APPROVED",
 "statusCheckRollup":[{"status":"COMPLETED","conclusion":"SUCCESS"}]}]"#;
const RUNS: &str =
    r#"[{"headBranch":"main","headSha":"MAINSHA","status":"completed","conclusion":"failure"}]"#;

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
fn pull_requests_from_a_recorded_gh() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.checkout_new("feat/retry");
    r.commit_file("b.txt", "b\n", "retry with backoff");
    r.git(&["checkout", "-q", "main"]);
    r.git(&["remote", "add", "origin", "https://github.com/o/r.git"]);
    let main_sha = r.git(&["rev-parse", "HEAD"]).trim().to_owned();

    // The stand-in `gh`.
    let bin = tempfile::tempdir().expect("tempdir");
    let log = bin.path().join("calls.log");
    std::fs::write(bin.path().join("prs.json"), PRS).unwrap();
    std::fs::write(bin.path().join("runs.json"), RUNS.replace("MAINSHA", &main_sha)).unwrap();
    let gh = bin.path().join("gh");
    std::fs::write(
        &gh,
        format!(
            "#!/bin/sh\necho \"$@\" >> '{log}'\ncase \"$1 $2\" in\n  'pr list') cat '{d}/prs.json';;\n  'run list') cat '{d}/runs.json';;\n  'pr checkout') exit 0;;\n  'pr create') echo https://github.com/o/r/pull/99;;\nesac\n",
            log = log.display(),
            d = bin.path().display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    test_fixtures::set_env("GIT_HERDER_GH", gh.as_os_str());

    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
        .with_size([2000.0, 1000.0])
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
    // Untrusted (the default): the forge CLI is never run.
    assert!(h.state().views[&id].forge.is_none());
    assert!(!log.exists(), "gh ran in an untrusted repository");
    send(&mut h, Cmd::TrustRepo(id));
    settle(&mut h);
    settle(&mut h);

    let f = h.state().views[&id]
        .forge
        .clone()
        .expect("forge data read when the tab opened");
    assert!(f.error.is_none(), "{:?}", f.error);
    assert_eq!(f.prs.len(), 1);
    assert_eq!(
        f.ci_for_commit(&main_sha),
        Some(git_herder::forge::CiState::Failure)
    );

    // Graph: the branch's PR badge with its CI, next to the branch badge.
    let feat = h.state().views[&id]
        .commits
        .iter()
        .find(|c| c.summary == "retry with backoff")
        .unwrap()
        .oid
        .clone();
    let badges = probe::shapes(&h.ctx)
        .into_iter()
        .filter(|s| s.kind == "badge" && s.key == feat)
        .count();
    assert_eq!(badges, 2, "branch badge + #12 ✓");

    // Pull requests view: checkout through gh.
    send(&mut h, Cmd::ShowView(id, InspectorTab::PullRequests));
    h.run_steps(3);
    h.get_by_label_contains("Retry with backoff");
    h.get_by_label("Checkout").click();
    settle(&mut h);
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.contains("pr checkout 12"), "{calls}");

    // main has no PR: create one, titled through the prompt.
    h.get_by_label_contains("Create pull request for main").click();
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::Text(" now".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(
        calls.contains("pr create --head=main --title=main now"),
        "{calls}"
    );
    h.state_mut().shutdown();
}
