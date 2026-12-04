//! End-to-end: saved sidebar views — save the current filter under a name, apply it
//! from the command palette, keep it in the store, delete it.
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Cmd, Options};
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

fn visible(h: &Harness<'_, App>) -> usize {
    let a = h.state();
    a.store
        .data
        .projects
        .iter()
        .filter(|p| git_herder::ui::sidebar::visible(&a.sidebar, p, a.views.get(&p.id)))
        .count()
}

#[test]
fn save_apply_and_delete_a_view() {
    hermetic_env();
    git_herder::i18n::set_language("en");
    let mut clean = TestRepo::new();
    clean.commit_file("a.txt", "a\n", "init");
    let mut dirty = TestRepo::new();
    dirty.commit_file("a.txt", "a\n", "init");
    dirty.write("a.txt", "changed\n");
    let dir = tempfile::tempdir().expect("tempdir").keep();
    let mut h = Harness::builder()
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
        });
    for r in [&clean, &dirty] {
        send(&mut h, Cmd::AddPath(r.path().to_path_buf()));
    }
    settle(&mut h);
    assert_eq!(visible(&h), 2);

    // "Everything dirty": toggle the filter, save it by name through the prompt.
    h.state_mut().sidebar.dirty_only = true;
    assert_eq!(visible(&h), 1);
    send(&mut h, Cmd::SaveViewPrompt);
    h.run_steps(2);
    assert!(h.state().prompt.is_some(), "name prompt open");
    // The prompt opens with its field focused: type like a user.
    h.input_mut()
        .events
        .push(egui::Event::Text("Everything dirty".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().store.data.saved_views.len(), 1);
    assert!(h.state().store.data.saved_views[0].dirty_only);
    assert_eq!(h.state().sidebar.active_view.as_deref(), Some("Everything dirty"));

    // Clear, then apply it from the command palette by its name.
    send(&mut h, Cmd::ClearSidebarFilter);
    assert_eq!(h.state().sidebar.active_view, None);
    assert_eq!(visible(&h), 2);
    h.key_press_modifiers(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::P);
    h.run_steps(2);
    h.get_by_label_contains("View: Everything dirty").click();
    h.run_steps(3);
    assert_eq!(visible(&h), 1, "the view is applied");
    assert_eq!(h.state().sidebar.active_view.as_deref(), Some("Everything dirty"));

    send(&mut h, Cmd::DeleteView(0));
    assert_eq!(h.state().sidebar.active_view, None);
    assert!(h.state().store.data.saved_views.is_empty());
    h.state_mut().shutdown();
}
