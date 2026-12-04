//! Phase 7 gate: the remaining `egui_kittest` coverage — real keyboard shortcuts with
//! their contexts, every bundled theme, and the safe-close prompt.
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
use test_fixtures::{TestRepo, hermetic_env};

/// The UI language is process-global; tests that depend on it run one at a time.
fn lang_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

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

#[test]
fn shortcuts_open_overlays_and_respect_contexts() {
    let _lang = lang_lock();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut h = harness();
    h.run_steps(2);
    // Ctrl+Shift+P: command palette.
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::P);
    h.run_steps(2);
    assert!(h.state().palette.open, "palette opened by its shortcut");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // Ctrl+K: Settings opened to Shortcuts.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(2);
    assert!(h.state().settings_open);
    // Ctrl+Shift+H (jump to HEAD) needs a repository tab: harmless no-op here.
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::H);
    h.run_steps(2);
    // Ctrl+B toggles the sidebar.
    let before = h.state().store.data.session.sidebar_visible;
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    h.run_steps(2);
    assert_ne!(h.state().store.data.session.sidebar_visible, before);
}

#[test]
fn every_theme_renders() {
    let _lang = lang_lock();
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    h.run_steps(20);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    for theme in crisol::ThemeId::ALL {
        send(&mut h, Cmd::SetTheme(theme));
        h.run_steps(3);
        assert_eq!(h.state().store.data.settings.theme, theme.as_setting());
    }
    h.state_mut().shutdown();
}

#[test]
fn safe_close_prompts_while_work_is_running() {
    let _lang = lang_lock();
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    h.run_steps(20);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    // A running shell process counts as work in progress.
    send(&mut h, Cmd::NewTerminal(id));
    h.run_steps(5);
    assert!(h.state().has_running_work());
    // The window manager's close button.
    h.input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    h.run_steps(3);
    assert!(h.state().close_prompt, "closing with a live terminal asks first");
    h.get_by_label("Work in progress");
    h.state_mut().shutdown();
}

#[test]
fn graph_is_usable_with_a_screen_reader_and_keyboard() {
    let _lang = lang_lock();
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "first commit");
    r.commit_file("b.txt", "b\n", "second commit");
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    h.run_steps(20);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    for _ in 0..40 {
        h.run_steps(2);
        if h.state().views[&id].commits.len() == 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // Rows announce summary, refs, short hash and author.
    let label = |n: &egui_kittest::kittest::AccessKitNode<'_>, needle: &str| {
        n.label()
            .is_some_and(|l| l.contains(needle) && l.contains("Test Author"))
    };
    h.get_by(move |n| label(n, "second commit")).click();
    h.run_steps(3);
    let second = h.state().views[&id].commits[0].oid.clone();
    assert_eq!(h.state().views[&id].selected.as_deref(), Some(second.as_str()));
    // Keyboard only from here: arrow down moves the selection to the older commit.
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(3);
    let first = h.state().views[&id].commits[1].oid.clone();
    assert_eq!(h.state().views[&id].selected.as_deref(), Some(first.as_str()));
    h.state_mut().shutdown();
}

#[test]
fn high_contrast_turns_off_cleanly() {
    let _lang = lang_lock();
    hermetic_env();
    let mut h = harness();
    let normal = h.ctx.style_of(h.ctx.theme()).visuals.clone();
    send(&mut h, Cmd::ToggleHighContrast);
    h.run_steps(3);
    let hc = h.ctx.style_of(h.ctx.theme()).visuals.clone();
    assert_eq!(hc.widgets.inactive.bg_stroke.width, 1.5, "high contrast applied");
    send(&mut h, Cmd::ToggleHighContrast);
    h.run_steps(3);
    let mut after = h.ctx.style_of(h.ctx.theme()).visuals.clone();
    // The test harness disables cursor blinking; re-applying the theme turns it back on.
    after.text_cursor.blink = normal.text_cursor.blink;
    assert_eq!(after, normal, "theme visuals restored");
    h.state_mut().shutdown();
}

#[test]
fn commit_everything_with_ctrl_enter_when_nothing_is_staged() {
    let _lang = lang_lock();
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    r.write("a.txt", "changed\n").write("new.txt", "new\n");
    let mut h = harness();
    send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    h.run_steps(20);
    let id = h.state().store.data.projects[0].id;
    send(&mut h, Cmd::OpenTab(id));
    let ready = |h: &Harness<'_, App>| {
        h.state()
            .views
            .get(&id)
            .and_then(|v| v.status.as_ref())
            .is_some_and(|s| s.entries.len() == 2)
    };
    for _ in 0..100 {
        h.run_steps(2);
        if ready(&h) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(ready(&h), "status loaded");
    // Dirty repo defaults to Changes; clicking the tab keeps it selected.
    h.get_by_role_and_label(egui::accesskit::Role::Tab, "Changes")
        .click();
    h.run_steps(2);
    // The button offers to commit everything: nothing is staged.
    h.get_by_label_contains("Commit all 2 changes");
    // Type a message and press Ctrl/Cmd+Enter in it.
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).click();
    h.run_steps(2);
    h.get_by_role(egui::accesskit::Role::MultilineTextInput)
        .type_text("feat: everything");
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    for _ in 0..100 {
        h.run_steps(2);
        if r.git(&["log", "-1", "--format=%s"]).trim() == "feat: everything" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(r.git(&["log", "-1", "--format=%s"]).trim(), "feat: everything");
    assert_eq!(
        r.git(&["status", "--porcelain"]).trim(),
        "",
        "every change was committed"
    );
    h.state_mut().shutdown();
}
