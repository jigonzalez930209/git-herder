//! The secret scan stopped a commit or push: what was found (masked) and what to do —
//! unstage the file, ignore it, continue anyway or cancel.
use crisol::egui::{self, RichText};

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;

pub(crate) fn findings(app: &App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some((id, op, found)) = &app.findings else {
        return;
    };
    let commit = matches!(op, GitOp::Commit { .. });
    let mut open = true;
    egui::Window::new(t("secrets.title"))
        .id(egui::Id::unique("secret-findings"))
        .collapsible(false)
        .default_width(560.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tf("secrets.summary", &[&found.len(), &op.label()]),
            );
            ui.label(crate::ui::muted(ui, t("secrets.hint")));
            ui.separator();
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for f in found {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(f.rule).strong());
                        let place = if f.line > 0 {
                            format!("{}:{}", f.path, f.line)
                        } else {
                            f.path.clone()
                        };
                        ui.label(RichText::new(place).monospace());
                    });
                    if !f.excerpt.is_empty() {
                        ui.label(RichText::new(&f.excerpt).monospace().small());
                    }
                    if commit {
                        ui.horizontal(|ui| {
                            if crate::ui::read_only::git_small_button(ui, t("secrets.unstage")).clicked() {
                                cmds.push(Cmd::Git(*id, GitOp::Unstage(vec![f.path.clone()])));
                            }
                            if ui
                                .small_button(t("secrets.ignore"))
                                .on_hover_text(t("secrets.ignore_hint"))
                                .clicked()
                            {
                                cmds.push(Cmd::Git(*id, GitOp::Unstage(vec![f.path.clone()])));
                                cmds.push(Cmd::Git(
                                    *id,
                                    GitOp::Ignore {
                                        pattern: format!("/{}", f.path),
                                        local: false,
                                    },
                                ));
                            }
                        });
                    }
                    ui.add_space(4.0);
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(t("common.cancel")).clicked() {
                    cmds.push(Cmd::DismissFindings);
                }
                if crate::ui::read_only::git_button(
                    ui,
                    RichText::new(t("secrets.continue")).color(ui.visuals().error_fg_color),
                )
                .on_hover_text(t("secrets.continue_hint"))
                .clicked()
                {
                    cmds.push(Cmd::GitSkipScan(*id, op.clone()));
                }
            });
        });
    if !open {
        cmds.push(Cmd::DismissFindings);
    }
}
