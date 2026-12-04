//! The sidebar's "Views" menu: saved filters (apply / delete), save the current one,
//! clear the filter.
use crisol::egui::{self, RichText, Ui};
use repo_store::SavedView;

use crate::app::Cmd;
use crate::i18n::t;

pub fn menu(ui: &mut Ui, views: &[SavedView], cmds: &mut Vec<Cmd>) {
    ui.menu_button(t("views.menu"), |ui| {
        for (i, v) in views.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button(&v.name).clicked() {
                    cmds.push(Cmd::ApplyView(i));
                    ui.close();
                }
                if crate::ui::style::icon_button(ui, "x", t("views.delete")) {
                    cmds.push(Cmd::DeleteView(i));
                }
            });
        }
        if !views.is_empty() {
            ui.separator();
        }
        if ui.button(t("views.save")).clicked() {
            cmds.push(Cmd::SaveViewPrompt);
            ui.close();
        }
        if ui.button(t("views.clear")).clicked() {
            cmds.push(Cmd::ClearSidebarFilter);
            ui.close();
        }
    });
}

/// Dismissible chip showing the currently applied saved view.
pub fn active_chip(ui: &mut Ui, active: Option<&str>, cmds: &mut Vec<Cmd>) {
    let Some(name) = active else { return };
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add(egui::Label::new(RichText::new(name).small()).truncate());
                if crate::ui::style::icon_button(ui, "x", t("views.clear")) {
                    cmds.push(Cmd::ClearSidebarFilter);
                }
            });
        });
}
