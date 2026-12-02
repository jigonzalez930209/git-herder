//! The sidebar's "Views" menu: saved filters (apply / delete), save the current one,
//! clear the filter.
use crisol::egui::Ui;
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
