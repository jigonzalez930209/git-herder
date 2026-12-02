//! Repository tabs detached into their own native windows (egui immediate viewports).
//! Each window draws the same workspace as a tab (graph, metrics, inspector) on the same
//! `RepoView`, so both stay in sync; dialogs and the console stay in the main window.
use crisol::egui;

use crate::app::{App, Cmd};
use crate::i18n::t;

/// The viewport of a detached repository.
pub fn viewport_id(id: repo_store::ProjectId) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("git-herder-repo", id))
}

/// Draws every detached window; returns the commands they produced.
pub fn show(app: &mut App, ctx: &egui::Context) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    for id in app.detached.clone() {
        let Some(name) = app.store.project(id).map(|p| p.name.clone()) else {
            // Removed from the sidebar while detached.
            cmds.push(Cmd::AttachTab(id));
            continue;
        };
        let vid = viewport_id(id);
        if app.focus_detached == Some(id) {
            app.focus_detached = None;
            ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
        }
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("{name} — Git Herder"))
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([800.0, 500.0]);
        cmds.extend(ctx.show_viewport_immediate(vid, builder, |ui, _class| {
            let mut out = Vec::new();
            // Closing the window puts the repository back as a tab.
            if ui.ctx().input(|i| i.viewport().close_requested()) {
                out.push(Cmd::AttachTab(id));
            }
            egui::Frame::central_panel(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(&name).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::ui::style::icon_button(ui, "app-window", t("window.attach")) {
                            out.push(Cmd::AttachTab(id));
                        }
                    });
                });
                ui.separator();
                out.extend(super::chrome::repo_workspace(app, ui, id));
            });
            out
        }));
    }
    cmds
}
