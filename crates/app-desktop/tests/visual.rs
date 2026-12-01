//! Visual regression suite: every screen, dialog, state, theme, language and size is
//! rendered with the real renderer (wgpu) and compared with the baseline image of the
//! current OS in `tests/snapshots/visual/<os>/`.
//!
//! Run:     cargo test -p git-herder --test visual -- --ignored
//! Update:  UPDATE_SNAPSHOTS=1 cargo test -p git-herder --test visual -- --ignored
//!
//! A mismatch leaves `<name>.new.png` and `<name>.diff.png` next to the baseline.
//! Names, paths and "now" are fixed (named fixtures, frozen clock) so runs are identical.
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::{Harness, SnapshotOptions, SnapshotResults};
use git_herder::app::{App, BottomTab, Cmd, Options, freeze_clock, freeze_versions};
use test_fixtures::{Scenario, TestRepo, build_named, hermetic_env};

/// "Now" for every relative date: one day after the fixtures' first commit.
const NOW: i64 = 1_700_086_400;

/// Language, theme and clock are process-global: scenes run one test at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

fn options() -> SnapshotOptions {
    SnapshotOptions::new().output_path(PathBuf::from("tests/snapshots/visual").join(os()))
}

/// Fixed clock and versions; call before anything renders.
fn freeze() {
    hermetic_env();
    freeze_clock(NOW);
    freeze_versions("1.0.0", "2.50.0");
}

fn harness(size: [f32; 2]) -> Harness<'static, App> {
    // A fixed config folder: its path is shown in About and Settings.
    let dir = std::env::temp_dir().join("git-herder-fixtures").join("config");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("config dir");
    Harness::builder().with_size(size).build_eframe(move |cc| {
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

/// Runs frames until background Git work and the watcher are idle.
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

/// Closes every overlay and toast, so the next scene starts from the plain workbench.
fn reset(h: &mut Harness<'_, App>) {
    let s = h.state_mut();
    s.palette.open = false;
    s.quick_open = false;
    s.settings_open = false;
    s.shortcuts_open = false;
    s.about_open = false;
    s.prompt = None;
    s.clone = None;
    s.confirm = None;
    s.toasts = crisol::components::Toasts::default();
    s.store.data.session.bottom_panel_open = false;
    h.run_steps(3);
}

/// The size of `.git` varies by a few hundred bytes between runs (Git's internal files):
/// show fixed figures so the metrics panel is reproducible.
fn pin_disk(h: &mut Harness<'_, App>) {
    for v in h.state_mut().views.values_mut() {
        if let Some(d) = v.analytics.as_mut().and_then(|a| a.disk.as_mut()) {
            d.git = git_analytics::disk::GitDbUsage {
                packs: 0,
                loose: 7_000,
                lfs: 0,
                other: 34_000,
                loose_count: 48,
                pack_count: 0,
            };
            d.total = d.categories_sum();
        }
    }
}

fn shot(h: &mut Harness<'_, App>, results: &mut SnapshotResults, name: &str) {
    settle(h);
    pin_disk(h);
    // Toasts from the previous step (repository added, …) are not part of the scene.
    h.state_mut().toasts = crisol::components::Toasts::default();
    h.run_steps(3);
    results.add(h.try_snapshot_options(name, &options()));
}

/// The demo repository: history with branches, tags and a merge, a dirty work tree, a
/// syntax-highlighted source change and an image change.
fn demo_repo() -> TestRepo {
    let mut a = TestRepo::named("demo-app");
    for i in 0..12 {
        a.commit_file(
            &format!("f{i}.txt"),
            &format!("{i}\n"),
            &format!("feat: change number {i}"),
        );
        if i == 4 {
            a.git(&["tag", "-a", "v0.1.0", "-m", "first"]);
            a.branch("feature/ui");
        }
        if i == 8 {
            a.git(&["tag", "v0.2.0"]);
        }
    }
    a.checkout("feature/ui");
    a.commit_file("ui.txt", "ui\n", "feat(ui): new panel");
    a.checkout("main");
    // The merge commit gets a fixed date too (stable hashes and relative dates).
    a.git(&["merge", "--no-ff", "--no-commit", "-q", "feature/ui"]);
    a.commit_staged("merge feature/ui");
    a.commit_file(
        "lib.rs",
        "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n",
        "feat: add",
    );
    let png = |c: [u8; 4]| {
        let mut buf = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_fn(48, 32, |x, _| {
            if x < 24 {
                image::Rgba(c)
            } else {
                image::Rgba([0, 0, 0, 0])
            }
        })
        .write_to(&mut buf, image::ImageFormat::Png)
        .expect("png");
        buf.into_inner()
    };
    a.write_bytes("logo.png", &png([200, 40, 40, 255]));
    a.commit_all("feat: logo");
    a.write_bytes("logo.png", &png([40, 120, 220, 255]));
    a.write(
        "lib.rs",
        "/// Adds two numbers.\npub fn add(a: u32, b: u32) -> u32 {\n    let s = \"sum\"; // note\n    a + b + 0\n}\n",
    );
    a.write("dirty.txt", "x\n").write("f1.txt", "changed\n");
    a
}

fn setup(size: [f32; 2]) -> (Harness<'static, App>, TestRepo, repo_store::ProjectId) {
    freeze();
    let repo = demo_repo();
    let mut h = harness(size);
    send(&mut h, Cmd::AddPath(repo.path().to_path_buf()));
    settle(&mut h);
    let id = h.state().store.data.projects[0].id;
    (h, repo, id)
}

fn show_diff(h: &mut Harness<'_, App>, id: repo_store::ProjectId, file: &str) {
    use git_herder::engine::DiffKey;
    send(h, Cmd::SelectCommit(id, "WORKTREE".into()));
    send(h, Cmd::LoadDiff(id, DiffKey::Unstaged(file.into())));
    h.state_mut().view(id).selected_file = Some((DiffKey::Unstaged(file.into()), file.into()));
    // Give the diff most of the right column.
    h.state_mut().store.data.session.right_top_ratio = 0.15;
    settle(h);
    settle(h);
}

/// Main screens of a repository and of the workspace.
#[test]
#[ignore = "visual regression: needs a GPU or software renderer"]
fn screens() {
    let _serial = serial();
    let mut results = SnapshotResults::new();
    let mut h = harness([1440.0, 900.0]);
    freeze();
    shot(&mut h, &mut results, "screen-welcome-empty");
    drop(h);

    let (mut h, _repo, id) = setup([1440.0, 900.0]);
    shot(&mut h, &mut results, "screen-welcome");
    send(&mut h, Cmd::OpenTab(id));
    send(&mut h, Cmd::Analytics(id, true));
    shot(&mut h, &mut results, "screen-repo-graph");
    let oid = h.state().views[&id].commits[1].oid.clone();
    send(&mut h, Cmd::SelectCommit(id, oid));
    shot(&mut h, &mut results, "screen-commit-detail");
    show_diff(&mut h, id, "lib.rs");
    shot(&mut h, &mut results, "screen-diff-syntax");
    show_diff(&mut h, id, "logo.png");
    shot(&mut h, &mut results, "screen-diff-image");
    h.state_mut().store.data.session.right_top_ratio = 0.85;
    shot(&mut h, &mut results, "screen-metrics");
    h.state_mut().store.data.session.right_top_ratio = 0.4;
    for (tab, name) in [
        (BottomTab::Output, "screen-console-output"),
        (BottomTab::Operations, "screen-console-operations"),
    ] {
        h.state_mut().bottom_tab = tab;
        h.state_mut().store.data.session.bottom_panel_open = true;
        shot(&mut h, &mut results, name);
    }
    reset(&mut h);
    send(&mut h, Cmd::OpenDashboard);
    shot(&mut h, &mut results, "screen-dashboard");
    h.state_mut().shutdown();
}

/// Every dialog and overlay, on top of an open repository.
#[test]
#[ignore = "visual regression: needs a GPU or software renderer"]
fn dialogs() {
    let _serial = serial();
    let mut results = SnapshotResults::new();
    let (mut h, _repo, id) = setup([1440.0, 900.0]);
    send(&mut h, Cmd::OpenTab(id));
    let head = h.state().views[&id].commits[0].oid.clone();
    let scenes: Vec<(&str, Cmd)> = vec![
        ("dialog-settings", Cmd::OpenSettings),
        ("dialog-command-palette", Cmd::OpenPalette),
        ("dialog-quick-open", Cmd::QuickOpen),
        ("dialog-shortcuts", Cmd::ShowShortcuts),
        ("dialog-about", Cmd::About),
        ("dialog-clone", Cmd::CloneDialog),
        ("dialog-new-group", Cmd::NewGroup),
        ("dialog-new-branch", Cmd::BranchPrompt(id, Some(head.clone()))),
        ("dialog-new-tag", Cmd::TagPrompt(id, head.clone())),
        (
            "dialog-rename-branch",
            Cmd::RenameBranchPrompt(id, "feature/ui".into()),
        ),
        ("dialog-add-remote", Cmd::RemotePrompt(id)),
        ("dialog-worktree", Cmd::WorktreePrompt(id, None)),
        ("dialog-rename-file", Cmd::RenameFilePrompt(id, "lib.rs".into())),
    ];
    for (name, cmd) in scenes {
        reset(&mut h);
        send(&mut h, cmd);
        shot(&mut h, &mut results, name);
    }
    h.state_mut().shutdown();
}

/// Repository states (clean, dirty, ahead, behind, diverged, detached, conflict, …) in the
/// sidebar, and the conflict and detached views.
#[test]
#[ignore = "visual regression: needs a GPU or software renderer"]
fn repository_states() {
    let _serial = serial();
    let mut results = SnapshotResults::new();
    freeze();
    let built: Vec<_> = Scenario::ALL
        .into_iter()
        .map(|s| (s, build_named(s, &format!("{s:?}").to_lowercase())))
        .collect();
    let mut h = harness([1440.0, 900.0]);
    for (_, b) in &built {
        send(&mut h, Cmd::AddPath(b.repo.path().to_path_buf()));
        settle(&mut h);
    }
    // The dashboard's size column comes from each repository's analytics, computed in
    // the background: wait for all of them so no row shows "—" by chance.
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
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "analytics did not finish"
        );
        settle(&mut h);
    }
    send(&mut h, Cmd::OpenDashboard);
    shot(&mut h, &mut results, "state-sidebar-dashboard");
    for (s, b) in &built {
        if matches!(
            s,
            Scenario::Conflict | Scenario::Detached | Scenario::Empty | Scenario::Diverged
        ) {
            let id = h
                .state()
                .store
                .data
                .projects
                .iter()
                // Stored paths are canonical (/private/var on macOS, \\?\ on Windows).
                .find(|p| p.path.file_name() == b.repo.path().file_name())
                .expect("project")
                .id;
            send(&mut h, Cmd::OpenTab(id));
            shot(
                &mut h,
                &mut results,
                &format!("state-{}", format!("{s:?}").to_lowercase()),
            );
        }
    }
    h.state_mut().shutdown();
}

/// Every bundled theme, high contrast, zoom, Spanish and the minimum window size.
#[test]
#[ignore = "visual regression: needs a GPU or software renderer"]
fn appearance() {
    let _serial = serial();
    let mut results = SnapshotResults::new();
    let (mut h, _repo, id) = setup([1280.0, 800.0]);
    send(&mut h, Cmd::OpenTab(id));
    for theme in crisol::ThemeId::ALL {
        send(&mut h, Cmd::SetTheme(theme));
        shot(&mut h, &mut results, &format!("theme-{}", theme.as_setting()));
    }
    send(&mut h, Cmd::SetTheme(crisol::ThemeId::ALL[0]));
    send(&mut h, Cmd::ToggleHighContrast);
    shot(&mut h, &mut results, "a11y-high-contrast");
    send(&mut h, Cmd::ToggleHighContrast);
    send(&mut h, Cmd::ZoomIn);
    send(&mut h, Cmd::ZoomIn);
    send(&mut h, Cmd::ZoomIn);
    shot(&mut h, &mut results, "a11y-zoom-130");
    send(&mut h, Cmd::ZoomReset);
    send(&mut h, Cmd::SetLanguage("es".into()));
    shot(&mut h, &mut results, "lang-es-repo");
    send(&mut h, Cmd::OpenSettings);
    shot(&mut h, &mut results, "lang-es-settings");
    reset(&mut h);
    send(&mut h, Cmd::SetLanguage("en".into()));
    h.state_mut().shutdown();
    drop(h);

    let (mut h, _repo, id) = setup([640.0, 420.0]);
    send(&mut h, Cmd::OpenTab(id));
    shot(&mut h, &mut results, "size-minimum");
    // Many refs on one commit: the badges wrap onto extra lines, the pane never widens.
    for b in ["release/2026-12", "feature/long-branch-name", "hotfix/login"] {
        _repo.git(&["branch", b]);
    }
    for tg in ["v1.0.0-rc.4", "v1.0.0-rc.5"] {
        _repo.git(&["tag", tg]);
    }
    send(&mut h, Cmd::ReloadGraph(id));
    settle(&mut h);
    shot(&mut h, &mut results, "size-minimum-refs");
    h.state_mut().shutdown();
    drop(h);

    // A common laptop size (and the Windows CI screen): the right column must fit.
    let (mut h, _repo, id) = setup([1024.0, 768.0]);
    send(&mut h, Cmd::OpenTab(id));
    shot(&mut h, &mut results, "size-1024x768");
    // Metrics still computing: spinner next to the controls, title not overlapped.
    {
        let v = h.state_mut().view(id);
        v.analytics = None;
        v.analytics_loading = true;
    }
    h.run_steps(3);
    h.state_mut().toasts = crisol::components::Toasts::default();
    h.run_steps(3);
    // The spinner's angle depends on elapsed frames: allow its ~20×20 px to differ, and
    // nothing more.
    results.add(h.try_snapshot_options("size-1024x768-metrics-loading", &options().max_failed_pixels(150)));
    h.state_mut().shutdown();
}
