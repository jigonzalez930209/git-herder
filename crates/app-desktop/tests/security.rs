//! Security through the whole app: opening, browsing and diffing an untrusted repository
//! never runs programs from its own config; trusting it is an explicit step.
#![cfg(unix)]

use std::path::Path;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use git_herder::app::{App, Cmd, Options};
use git_herder::engine::DiffKey;
use test_fixtures::{TestRepo, hermetic_env};

fn harness() -> Harness<'static, App> {
    let dir = tempfile::tempdir().expect("tempdir").keep();
    Harness::builder()
        .with_size([1200.0, 800.0])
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
        })
}

fn send(h: &mut Harness<'_, App>, cmd: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().handle(&ctx, cmd);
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
    panic!("did not settle");
}

fn booby_trapped(markers: &Path) -> TestRepo {
    let mut r = TestRepo::new();
    r.write(".gitattributes", "*.txt filter=evil diff=evil\n");
    r.commit_file("a.txt", "a\n", "init");
    let m = |n: &str| markers.join(n).display().to_string();
    r.git(&[
        "config",
        "filter.evil.clean",
        &format!("sh -c 'touch {}; cat'", m("clean")),
    ]);
    r.git(&[
        "config",
        "filter.evil.process",
        &format!("sh -c 'touch {}; exit 1'", m("process")),
    ]);
    r.git(&[
        "config",
        "diff.evil.textconv",
        &format!("sh -c 'touch {}; cat \"$0\"'", m("textconv")),
    ]);
    r.git(&[
        "config",
        "core.fsmonitor",
        &format!("sh -c 'touch {}'", m("fsmonitor")),
    ]);
    r.write("a.txt", "changed\n");
    r
}

fn fired(markers: &Path) -> Vec<String> {
    std::fs::read_dir(markers)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn opening_an_untrusted_repository_runs_nothing_until_trusted() {
    hermetic_env();
    let markers = tempfile::tempdir().unwrap();
    let r = booby_trapped(markers.path());
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::Analytics(id, true));
    send(&mut h, Cmd::SelectCommit(id, "WORKTREE".into()));
    send(&mut h, Cmd::LoadDiff(id, DiffKey::Unstaged("a.txt".into())));
    send(&mut h, Cmd::LoadBlame(id, "a.txt".into()));
    settle(&mut h);
    settle(&mut h);
    assert!(
        fired(markers.path()).is_empty(),
        "ran: {:?}",
        fired(markers.path())
    );

    // The user is told, and the warning names what was turned off.
    let risky = h.state().views[&id]
        .info
        .as_ref()
        .map(|i| i.risky_config.clone())
        .unwrap_or_default();
    let keys: Vec<&str> = risky.iter().map(|(k, _)| k.as_str()).collect();
    for k in [
        "filter.evil.clean",
        "filter.evil.process",
        "diff.evil.textconv",
        "core.fsmonitor",
    ] {
        assert!(keys.contains(&k), "{k} missing from {keys:?}");
    }

    send(&mut h, Cmd::TrustRepo(id));
    settle(&mut h);
    assert!(h.state().store.project(id).unwrap().overrides.trusted);
    // The stored path is canonical (/private/var on macOS): the engine keys trust by it.
    let stored = h.state().store.project(id).unwrap().path.clone();
    assert!(h.state().engine.trusted.contains(&stored));
    h.state_mut().shutdown();
}

#[test]
fn untrusted_run_in_terminal_is_refused() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    assert!(!h.state().store.project(id).unwrap().overrides.trusted);

    send(&mut h, Cmd::RunInTerminal(id, "git status".into()));
    assert!(
        !h.state().store.data.session.bottom_panel_open && !h.state().console.is_active(),
        "terminal spawned for untrusted repository"
    );
    h.state_mut().shutdown();
}

#[test]
fn relocate_resets_trust_and_ai_consent() {
    hermetic_env();
    let mut r1 = TestRepo::new();
    r1.commit_file("a.txt", "a\n", "init");
    let mut r2 = TestRepo::new();
    r2.commit_file("b.txt", "b\n", "init");
    let mut store = repo_store::Store::in_memory();
    let id = store.add_project(r1.path()).unwrap();
    store.project_mut(id).unwrap().overrides.trusted = true;
    store.project_mut(id).unwrap().overrides.ai_consent = true;

    store.relocate(id, r2.path()).unwrap();
    let p = store.project(id).unwrap();
    assert!(!p.overrides.trusted);
    assert!(!p.overrides.ai_consent);
}

#[test]
fn ai_transport_rejects_cleartext_api_key_over_non_loopback_http() {
    let mut s = repo_store::AiSettings {
        enabled: true,
        provider: repo_store::AiProvider::OpenAiCompatible,
        base_url: "http://api.example.com".into(),
        model: "gpt-4o-mini".into(),
        api_key_env: "TEST_GH_AI_KEY_DUMMY".into(),
    };
    unsafe_free_env_check(&s);
    // Use Claude provider or set env? Actually without unsafe set_var, test with PATH or existing env var:
    s.api_key_env = "PATH".into();
    let err = git_herder::ai::transport::ask(&s, "sys", "prompt", &git_core::CancelToken::new()).unwrap_err();
    assert!(err.contains("https://"), "unexpected error: {err}");
}

fn unsafe_free_env_check(_: &repo_store::AiSettings) {}
