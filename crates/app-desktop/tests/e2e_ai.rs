//! End-to-end: the AI assistant is off by default and sends nothing (counted), refuses
//! untrusted repositories, asks once per repository, and with the deterministic fake
//! provider drafts a commit message and turns a question into an editable search.
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::ai::AiTask;
use git_herder::ai::transport::REQUESTS;
use git_herder::app::{App, Cmd, DASHBOARD, Options};
use test_fixtures::{TestRepo, hermetic_env};

fn settle(h: &mut Harness<'_, App>) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        h.run_steps(3);
        if h.state().engine.sched.is_idle() && !h.state().watcher.has_pending() && !h.state().ai.running {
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
fn ai_assistant_is_opt_in_consented_and_trusted_only() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.write("src/net.rs", "const RETRY_DELAY: u32 = 5;\n");
    r.git(&["add", "src/net.rs"]);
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
    let sent = REQUESTS.load(Ordering::SeqCst);

    // Off (the default, provider Ollama): nothing queued, nothing sent.
    assert!(!h.state().store.data.settings.ai.enabled);
    send(&mut h, Cmd::Ai(id, AiTask::CommitMessage));
    send(&mut h, Cmd::Ai(DASHBOARD, AiTask::AskHistory("when?".into())));
    settle(&mut h);
    assert_eq!(
        REQUESTS.load(Ordering::SeqCst),
        sent,
        "no request while the assistant is off"
    );
    assert!(h.state().views[&id].commit_box.message.is_empty());

    // On, with the deterministic fake provider.
    {
        let ai = &mut h.state_mut().store.data.settings.ai;
        ai.enabled = true;
        ai.provider = repo_store::AiProvider::Fake;
    }
    // Untrusted: refused.
    send(&mut h, Cmd::Ai(id, AiTask::CommitMessage));
    settle(&mut h);
    assert!(h.state().views[&id].commit_box.message.is_empty());
    assert!(h.state().ai.pending_consent.is_none());
    // Trusted: asked once; cancelling sends nothing.
    send(&mut h, Cmd::TrustRepo(id));
    settle(&mut h);
    send(&mut h, Cmd::Ai(id, AiTask::CommitMessage));
    h.run_steps(2);
    h.get_by_label("Allow for this repository");
    h.get_by_label("Cancel").click();
    settle(&mut h);
    assert!(h.state().views[&id].commit_box.message.is_empty());
    assert!(!h.state().store.project(id).unwrap().overrides.ai_consent);
    // Allowed: the draft fills the commit box; next time no question.
    send(&mut h, Cmd::Ai(id, AiTask::CommitMessage));
    h.run_steps(2);
    h.get_by_label("Allow for this repository").click();
    settle(&mut h);
    assert_eq!(
        h.state().views[&id].commit_box.message,
        "feat: update 1 files\n\nDrafted by the fake provider."
    );
    assert!(h.state().store.project(id).unwrap().overrides.ai_consent);
    send(&mut h, Cmd::Ai(id, AiTask::CommitMessage));
    h.run_steps(2);
    assert!(h.state().ai.pending_consent.is_none(), "consent remembered");
    settle(&mut h);

    // A question becomes a search in the fields, not run until the user presses Search.
    send(
        &mut h,
        Cmd::Ai(
            DASHBOARD,
            AiTask::AskHistory("when did we change the retry delay".into()),
        ),
    );
    settle(&mut h);
    let g = &h.state().global_search;
    assert_eq!(g.query, "delay");
    assert!(g.results.is_empty() && !g.running, "shown, not run");
    // The fake provider never touches the network.
    assert_eq!(REQUESTS.load(Ordering::SeqCst), sent);
    h.state_mut().shutdown();
}
