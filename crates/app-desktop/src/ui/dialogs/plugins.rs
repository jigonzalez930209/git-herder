//! Plugin windows: *Plugins* (list, consent, errors, output), an operation a plugin
//! proposes, and a long command result. Text from plugins is always shown next to the
//! plugin's name and as plain text.
use crisol::egui::{self, RichText};
use plugin_host::perm_str;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

pub(crate) fn plugin_windows(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    settings(app, ctx, cmds);
    if let Some((id, plugin, op)) = &app.plugins.proposed {
        let repo = app.store.project(*id).map(|p| p.name.clone()).unwrap_or_default();
        let message = tf("plugins.propose_body", &[plugin, &op.label(), &repo]);
        let prompt = crisol::ConfirmPrompt {
            title: t("plugins.propose_title"),
            message: &message,
            confirm: t("plugins.propose_continue"),
            cancel: t("common.cancel"),
            danger: op.is_destructive(),
        };
        match crisol::show_confirm_prompt(ctx, &prompt) {
            Some(crisol::PromptAction::Submit) => cmds.push(Cmd::PluginOp(true)),
            Some(crisol::PromptAction::Cancel) => cmds.push(Cmd::PluginOp(false)),
            _ => {}
        }
    }
    if let Some((title, text)) = &app.plugins.message {
        let mut open = true;
        egui::Window::new(title.as_str())
            .id(egui::Id::unique("plugin-message"))
            .collapsible(false)
            .default_width(560.0)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    ui.label(RichText::new(text).monospace());
                });
                if ui.button(t("graph.copy")).clicked() {
                    cmds.push(Cmd::CopyText(text.clone()));
                }
            });
        if !open {
            cmds.push(Cmd::ClosePluginMessage);
        }
    }
}

fn settings(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    if !app.plugins.settings_open {
        return;
    }
    let list = app.plugins.host.list();
    let broken = app.plugins.host.broken();
    let log: Vec<String> = app
        .plugins
        .bridge
        .log
        .lock()
        .iter()
        .rev()
        .take(80)
        .cloned()
        .collect();
    let dir = app.plugins.host.dir().display().to_string();
    let mut open = true;
    egui::Window::new(t("plugins.title"))
        .id(egui::Id::unique("plugins-window"))
        .collapsible(false)
        .default_width(600.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(crate::ui::muted(ui, t("plugins.intro")));
            ui.label(crate::ui::muted(ui, tf("plugins.folder", &[&dir])));
            ui.horizontal(|ui| {
                if ui.button(t("plugins.open_folder")).clicked() {
                    cmds.push(Cmd::OpenPluginsFolder);
                }
                if ui.button(t("plugins.reload")).clicked() {
                    cmds.push(Cmd::PluginsReload);
                }
            });
            ui.separator();
            if list.is_empty() && broken.is_empty() {
                ui.label(t("plugins.none"));
            }
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                for p in &list {
                    ui.horizontal(|ui| {
                        let mut on = p.enabled;
                        if ui.checkbox(&mut on, RichText::new(&p.name).strong()).changed() {
                            cmds.push(Cmd::PluginToggle(p.id.clone(), on));
                        }
                        ui.label(crate::ui::muted(ui, format!("{} · {}", p.id, p.version)));
                        if p.running {
                            ui.label(crate::ui::muted(ui, t("plugins.running")));
                        }
                    });
                    ui.indent(("plugin", &p.id), |ui| {
                        if !p.description.is_empty() {
                            ui.label(&p.description);
                        }
                        ui.label(tf("plugins.command", &[&p.command.join(" ")]));
                        let perms: Vec<&str> = p.permissions.iter().map(|x| perm_str(*x)).collect();
                        let perms = if perms.is_empty() {
                            t("plugins.no_permissions").to_owned()
                        } else {
                            perms.join(", ")
                        };
                        ui.label(tf("plugins.permissions", &[&perms]));
                        if p.needs_reconsent {
                            ui.colored_label(ui.visuals().warn_fg_color, t("plugins.changed"));
                        }
                        if p.suspended || p.last_error.is_some() {
                            let e = p.last_error.clone().unwrap_or_default();
                            ui.colored_label(ui.visuals().error_fg_color, e);
                        }
                    });
                    ui.add_space(6.0);
                }
                for b in &broken {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        tf("plugins.broken", &[&b.dir.display(), &b.error]),
                    );
                }
                if !log.is_empty() {
                    ui.separator();
                    ui.collapsing(t("plugins.output"), |ui| {
                        for l in &log {
                            ui.label(RichText::new(l).monospace().small());
                        }
                    });
                }
            });
            ui.separator();
            ui.label(crate::ui::muted(ui, t("plugins.warning")));
        });
    if !open {
        app.plugins.settings_open = false;
    }
}
