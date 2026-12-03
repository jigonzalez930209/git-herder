//! What plugins add to menus and to the Commit view (read from the egui context, where
//! the app publishes them every frame).
use crisol::egui::{self, RichText, Ui};

use super::muted;

/// Key of the enabled plugins' commands in the egui context (set every frame).
pub const PLUGIN_COMMANDS: &str = "git-herder-plugin-commands";

/// A *Plugins* submenu with the commands for `when` (nothing when there are none).
pub fn plugin_menu(
    ui: &mut Ui,
    id: repo_store::ProjectId,
    when: plugin_host::When,
    ctx: &plugin_host::Context,
    cmds: &mut Vec<crate::app::Cmd>,
) {
    let all: Option<std::sync::Arc<Vec<plugin_host::OfferedCommand>>> =
        ui.ctx().data(|d| d.get_temp(egui::Id::unique(PLUGIN_COMMANDS)));
    let items: Vec<plugin_host::OfferedCommand> = all
        .map(|a| a.iter().filter(|c| c.when == when).cloned().collect())
        .unwrap_or_default();
    if items.is_empty() {
        return;
    }
    ui.separator();
    ui.menu_button(crate::i18n::t("plugins.menu"), |ui| {
        for c in items {
            if crate::ui::read_only::git_button(ui, format!("{}: {}", c.plugin_name, c.title)).clicked() {
                cmds.push(crate::app::Cmd::PluginRun(id, c.plugin, c.id, ctx.clone()));
                ui.close();
            }
        }
    });
}

/// Key of the selected commit's plugin lines in the egui context (set every frame).
pub const PLUGIN_LINES: &str = "git-herder-plugin-lines";

/// Lines plugins add under the selected commit's message, each with its plugin's name.
pub fn plugin_lines(ui: &mut Ui, cmds: &mut Vec<crate::app::Cmd>) {
    let lines: Option<std::sync::Arc<Vec<plugin_host::Decoration>>> =
        ui.ctx().data(|d| d.get_temp(egui::Id::unique(PLUGIN_LINES)));
    let Some(lines) = lines.filter(|l| !l.is_empty()) else {
        return;
    };
    for d in lines.iter() {
        ui.horizontal_wrapped(|ui| {
            ui.label(muted(ui, format!("{}:", d.plugin_name)));
            let color = crate::ui::graph::plugin_tone_color(d.badge.tone);
            let r = match &d.badge.url {
                Some(u) => {
                    let r = ui.link(RichText::new(&d.badge.text).color(color));
                    if r.clicked() {
                        cmds.push(crate::app::Cmd::OpenUrl(u.clone()));
                    }
                    r
                }
                None => ui.label(RichText::new(&d.badge.text).color(color)),
            };
            if !d.badge.tooltip.is_empty() {
                r.on_hover_text(&d.badge.tooltip);
            }
        });
    }
    ui.separator();
}
