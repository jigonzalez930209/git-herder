//! Frames for the presentation film: the real UI rendered with wgpu, one PNG per beat,
//! saved to `$FILM_DIR` (default `target/film/`). Review only, never compared.
//!
//! Run:     cargo test -p git-herder --test film -- --ignored --nocapture
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, BottomTab, Cmd, Options, freeze_clock, freeze_versions};
use git_herder::ops::GitOp;
use git_herder::state::InspectorTab;
use test_fixtures::{Scenario, TestRepo, build_named, hermetic_env};

const NOW: i64 = 1_700_086_400;
const SIZE: [f32; 2] = [1440.0, 900.0];
const PPP: f32 = 1.5;

fn out_dir() -> PathBuf {
    std::env::var_os("FILM_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/film"),
        PathBuf::from,
    )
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
            h.run_steps(5);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("UI did not settle within 60 s");
}

fn settle_until(h: &mut Harness<'_, App>, done: impl Fn(&Harness<'_, App>) -> bool) {
    let start = Instant::now();
    while !done(h) {
        assert!(start.elapsed() < Duration::from_secs(60), "condition not reached");
        settle(h);
    }
}

fn shot(h: &mut Harness<'_, App>, name: &str, keep_toasts: bool) {
    settle(h);
    if !keep_toasts {
        h.state_mut().toasts = crisol::components::Toasts::default();
    }
    h.run_steps(3);
    let dir = out_dir();
    std::fs::create_dir_all(&dir).expect("film dir");
    let img = h.render().expect("render with wgpu");
    img.save(dir.join(format!("{name}.png"))).expect("save");
    eprintln!("saved {name}");
}

fn reset(h: &mut Harness<'_, App>) {
    let s = h.state_mut();
    s.palette.open = false;
    s.quick_open = false;
    s.settings_open = false;
    s.prompt = None;
    s.confirm = None;
    s.findings = None;
    s.toasts = crisol::components::Toasts::default();
    s.store.data.session.bottom_panel_open = false;
    h.run_steps(3);
}

fn id_of(h: &Harness<'_, App>, name: &str) -> repo_store::ProjectId {
    h.state()
        .store
        .data
        .projects
        .iter()
        .find(|p| p.path.file_name().is_some_and(|n| n == name))
        .expect("project")
        .id
}

fn demo_repo() -> TestRepo {
    let mut a = TestRepo::named("web-app");
    let msgs = [
        "feat: project skeleton",
        "feat(auth): login form",
        "fix(auth): trim e-mail",
        "feat(api): user endpoint",
        "docs: setup guide",
        "feat(ui): dark mode",
        "perf: cache avatars",
        "fix: race on reconnect",
        "feat(api): pagination",
        "test: e2e checkout",
        "chore: bump deps",
        "feat: notifications",
    ];
    for (i, m) in msgs.iter().enumerate() {
        a.commit_file(&format!("src/m{i}.rs"), &format!("// {m}\n"), m);
        if i == 4 {
            a.git(&["tag", "-a", "v0.1.0", "-m", "first"]);
            a.branch("feature/ui");
        }
        if i == 8 {
            a.git(&["tag", "v0.2.0"]);
        }
    }
    a.checkout("feature/ui");
    a.commit_file("src/panel.rs", "// panel\n", "feat(ui): settings panel");
    a.checkout("main");
    a.git(&["merge", "--no-ff", "--no-commit", "-q", "feature/ui"]);
    a.commit_staged("merge feature/ui");
    a.commit_file(
        "src/lib.rs",
        "pub fn total(items: &[u32]) -> u32 {\n    items.iter().sum()\n}\n",
        "feat: cart total",
    );
    a.write(
        "src/lib.rs",
        "/// Cart total with discount.\npub fn total(items: &[u32], discount: u32) -> u32 {\n    let sum: u32 = items.iter().sum();\n    sum.saturating_sub(discount)\n}\n",
    );
    a.write("README.md", "# web-app\n");
    a
}

#[test]
#[ignore = "film frames: needs a GPU or software renderer"]
fn film() {
    hermetic_env();
    freeze_clock(NOW);
    freeze_versions("0.1.2", "2.50.0");
    git_herder::i18n::set_language("en");

    let names = [
        (Scenario::Clean, "api-gateway"),
        (Scenario::Ahead, "payments"),
        (Scenario::Behind, "mobile-app"),
        (Scenario::Diverged, "auth-service"),
        (Scenario::Unstaged, "design-system"),
        (Scenario::Staged, "docs-site"),
        (Scenario::Conflict, "billing"),
        (Scenario::Untracked, "infra"),
        (Scenario::Detached, "analytics"),
        (Scenario::WithWorktree, "search"),
    ];
    let built: Vec<_> = names.iter().map(|(s, n)| build_named(*s, n)).collect();
    let web = demo_repo();

    let dir = std::env::temp_dir().join("git-herder-film").join("config");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("config dir");
    let mut h = Harness::builder()
        .with_size(SIZE)
        .with_pixels_per_point(PPP)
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
    send(&mut h, Cmd::AddPath(web.path().to_path_buf()));
    settle(&mut h);
    for b in &built {
        send(&mut h, Cmd::AddPath(b.repo.path().to_path_buf()));
        settle(&mut h);
    }
    let ids: Vec<_> = h.state().store.data.projects.iter().map(|p| p.id).collect();
    for id in &ids {
        send(&mut h, Cmd::Analytics(*id, false));
    }
    let start = Instant::now();
    while ids.iter().any(|id| {
        h.state()
            .views
            .get(id)
            .is_none_or(|v| v.analytics.is_none() && v.analytics_error.is_none())
    }) {
        assert!(start.elapsed() < Duration::from_secs(90), "analytics");
        settle(&mut h);
    }

    // 1. Every repository, one window.
    send(&mut h, Cmd::OpenDashboard);
    shot(&mut h, "f01-dashboard", false);

    // 2. Fetch everything: the bulk report.
    send(&mut h, Cmd::FetchAll);
    shot(&mut h, "f02-fetch-all", true);
    reset(&mut h);

    // 3. Diverged branch: pull / push badges.
    let auth = id_of(&h, "auth-service");
    send(&mut h, Cmd::OpenTab(auth));
    shot(&mut h, "f03-diverged", false);

    // 4. The graph and a commit.
    let id = id_of(&h, "web-app");
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::Analytics(id, true));
    shot(&mut h, "f04-graph", false);
    let oid = h.state().views[&id].commits[2].oid.clone();
    send(&mut h, Cmd::SelectCommit(id, oid));
    shot(&mut h, "f05-commit-detail", false);

    // 5. Changes and the diff.
    {
        use git_herder::engine::DiffKey;
        send(&mut h, Cmd::SelectCommit(id, "WORKTREE".into()));
        send(&mut h, Cmd::ShowView(id, InspectorTab::Changes));
        send(&mut h, Cmd::LoadDiff(id, DiffKey::Unstaged("src/lib.rs".into())));
        h.state_mut().view(id).selected_file =
            Some((DiffKey::Unstaged("src/lib.rs".into()), "src/lib.rs".into()));
        h.state_mut().store.data.session.right_top_ratio = 0.15;
        settle(&mut h);
        shot(&mut h, "f06-diff", false);
    }

    // 6. A token in the commit: the secret scan stops it.
    web.write(
        "config.yml",
        concat!("github_token: gh", "p_abcdefghijklmnopqrstuvwxyz0123456789\n"),
    );
    web.git(&["add", "config.yml", "src/lib.rs"]);
    send(&mut h, Cmd::Refresh(id));
    settle(&mut h);
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Commit {
                message: "feat: cart discount".into(),
                amend: false,
                signoff: false,
                no_verify: false,
                all: false,
            },
        ),
    );
    settle_until(&mut h, |h| h.state().findings.is_some());
    shot(&mut h, "f07-secret-scan", false);
    reset(&mut h);
    web.git(&["reset", "-q", "config.yml"]);
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Commit {
                message: "feat: cart discount".into(),
                amend: false,
                signoff: false,
                no_verify: false,
                all: false,
            },
        ),
    );
    settle(&mut h);
    shot(&mut h, "f08-committed", true);
    reset(&mut h);

    // 7. A conflict.
    let billing = id_of(&h, "billing");
    send(&mut h, Cmd::OpenTab(billing));
    shot(&mut h, "f09-conflict", false);

    // 8. A hard reset: confirmation, then undo.
    send(&mut h, Cmd::OpenTab(id));
    send(
        &mut h,
        Cmd::Git(
            id,
            GitOp::Reset {
                rev: "HEAD~3".into(),
                mode: git_core::model::ResetMode::Hard,
            },
        ),
    );
    shot(&mut h, "f10-reset-preview", false);
    send(&mut h, Cmd::RunPreviewed);
    settle(&mut h);
    if h.state().confirm.is_some() {
        h.get_by_label("Confirm").click();
        settle(&mut h);
    }
    reset(&mut h);
    shot(&mut h, "f11-after-reset", false);
    send(&mut h, Cmd::UndoLast(id));
    shot(&mut h, "f12-undo-ask", false);
    h.get_by_label("Confirm").click();
    settle(&mut h);
    h.state_mut().bottom_tab = BottomTab::Operations;
    h.state_mut().store.data.session.bottom_panel_open = true;
    shot(&mut h, "f12-undone", true);
    reset(&mut h);

    // 9. Command palette.
    send(&mut h, Cmd::OpenPalette);
    shot(&mut h, "f13-palette", false);
    reset(&mut h);

    // 10. Themes and Spanish.
    for theme in crisol::ThemeId::ALL {
        send(&mut h, Cmd::SetTheme(theme));
        shot(&mut h, &format!("f14-theme-{}", theme.as_setting()), false);
    }
    send(&mut h, Cmd::SetTheme(crisol::ThemeId::ALL[0]));
    send(&mut h, Cmd::SetLanguage("es".into()));
    shot(&mut h, "f15-es", false);
    send(&mut h, Cmd::SetLanguage("en".into()));
    h.state_mut().shutdown();
}
