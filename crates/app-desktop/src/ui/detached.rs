//! Repository tabs detached into their own native windows.
//! Each window draws the same workspace as a tab (graph, metrics, inspector) on the same
//! `RepoView`, so both stay in sync; dialogs and the console stay in the main window.
use std::sync::{Arc, Mutex};

use crisol::egui;
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::t;

/// The viewport of a detached repository.
pub fn viewport_id(id: ProjectId) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("git-herder-repo", id))
}

fn window_builder(name: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(format!("{name} — Git Herder"))
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([800.0, 500.0])
        .with_decorations(true)
}

fn render_window(app: &mut App, ui: &mut egui::Ui, id: ProjectId, name: &str) -> Vec<Cmd> {
    let mut out = Vec::new();
    let ctx = ui.ctx();
    let keys = crate::app::keys::KeyContext {
        typing: ctx.memory(|m| m.focused().is_some()) && ctx.egui_wants_keyboard_input(),
        repo_tab: true,
        command_modifier: ctx.input(|i| i.modifiers.command),
    };
    if let Some(cmd) = app.keymap.command_cloned(ctx)
        && crate::app::keys::allowed(&cmd, &keys)
    {
        let mapped = match cmd {
            Cmd::ShowView(_, tab) => Cmd::ShowView(id, tab),
            other => other,
        };
        out.push(mapped);
    }
    // Closing the window puts the repository back as a tab.
    if ui.ctx().input(|i| i.viewport().close_requested()) {
        out.push(Cmd::AttachTab(id));
    }
    egui::CentralPanel::default().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(name).strong());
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
}

/// Draws every detached window as an immediate viewport; returns the commands they produced.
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
        cmds.extend(
            ctx.show_viewport_immediate(vid, window_builder(&name), |ui, _class| {
                render_window(app, ui, id, &name)
            }),
        );
    }
    cmds
}

fn dismiss_detached(ctx: &egui::Context, vid: egui::ViewportId) {
    // Hide (X11/Windows/macOS) and minimize (Wayland: `set_visible` is a no-op,
    // `set_minimized` uses `xdg_toplevel.set_minimized`) so the window vanishes
    // immediately and un-occludes ROOT, letting Wayland deliver a frame callback
    // so ROOT runs `App::ui()` and destroys the viewport cleanly.
    ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Visible(false));
    ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Minimized(true));
    ctx.send_viewport_cmd_to(
        egui::ViewportId::ROOT,
        egui::ViewportCommand::RequestPaintWhileHidden,
    );
    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
    ctx.request_repaint_of(egui::ViewportId::ROOT);
}

/// Draws every detached window as an independent deferred viewport so native windows
/// remain interactive even when the main window is occluded (e.g. on Wayland).
pub fn show_deferred(shared: &Arc<Mutex<App>>, ctx: &egui::Context, windows: Vec<(ProjectId, String, bool)>) {
    for (id, name, focus) in windows {
        let vid = viewport_id(id);
        if focus {
            ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
        }
        let shared_cb = Arc::clone(shared);
        let name_cb = name.clone();
        ctx.show_viewport_deferred(vid, window_builder(&name), move |ui, _class| {
            let Ok(mut app) = shared_cb.lock() else {
                return;
            };
            if !app.detached.contains(&id) {
                dismiss_detached(ui.ctx(), vid);
                return;
            }
            let ctx = ui.ctx().clone();
            let cmds = render_window(&mut app, ui, id, &name_cb);
            let had_cmds = !cmds.is_empty();
            let attach_back = cmds.iter().any(|c| matches!(c, Cmd::AttachTab(t) if *t == id));
            for cmd in cmds {
                app.handle(&ctx, cmd);
            }
            if attach_back {
                dismiss_detached(&ctx, vid);
            } else if had_cmds {
                ctx.request_repaint_of(vid);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                if app.confirm.is_some()
                    || app.prompt.is_some()
                    || app.simulation.is_some()
                    || app.findings.is_some()
                    || app.repo_settings.is_some()
                {
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
            }
        });
    }
}
