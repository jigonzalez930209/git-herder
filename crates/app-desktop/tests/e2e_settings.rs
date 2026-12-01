//! End-to-end: settings apply while the dialog is open; "Done" only closes it.
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use git_herder::app::{App, Options};
use test_fixtures::hermetic_env;

#[test]
fn settings_apply_live_and_done_only_closes() {
    hermetic_env();
    git_herder::i18n::set_language("en");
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
    h.run_steps(2);
    let s = h.state_mut();
    s.settings_draft = s.store.data.settings.clone();
    s.settings_open = true;
    h.run_steps(3);
    assert!(!h.state().store.data.settings.reduced_motion);
    // Flip a switch in the dialog: applied at once, the dialog stays open.
    // The row has a text label and the switch with the same name: click the switch.
    h.get_by(|n| n.label().as_deref() == Some("Reduce motion") && n.role() != egui::accesskit::Role::Label)
        .click();
    h.run_steps(3);
    assert!(h.state().settings_open, "the dialog stays open");
    assert!(
        h.state().store.data.settings.reduced_motion,
        "the change is applied without pressing Done"
    );
    // Done closes and keeps the value.
    h.get_by_label("Done").click();
    h.run_steps(3);
    assert!(!h.state().settings_open);
    assert!(h.state().store.data.settings.reduced_motion);
    h.state_mut().shutdown();
}
