//! The preview of a risky operation: its exact result, simulated in a throw-away copy —
//! a plain-language summary, the branch before and after (kept / rewritten / dropped /
//! new), the files that would conflict, and the equivalent Git command.
use crisol::egui::{self, Color32, RichText, Ui};

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::sandbox::{Mark, SimCommit, SimReport};

fn mark_text(m: Mark) -> (&'static str, Color32) {
    match m {
        Mark::Kept => (t("sim.kept"), Color32::GRAY),
        Mark::Rewritten => (t("sim.rewritten"), Color32::from_rgb(191, 135, 0)),
        Mark::Dropped => (t("sim.dropped"), Color32::from_rgb(207, 34, 46)),
        Mark::New => (t("sim.new"), Color32::from_rgb(46, 160, 67)),
    }
}

fn column(ui: &mut Ui, title: &str, rows: &[(SimCommit, Mark)]) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).strong());
        for (c, m) in rows.iter().take(25) {
            let (word, color) = mark_text(*m);
            ui.horizontal(|ui| {
                // Word + colour: never colour alone.
                ui.label(RichText::new(word).small().color(color));
                ui.label(RichText::new(&c.oid[..c.oid.len().min(7)]).monospace().small());
                ui.label(RichText::new(&c.summary).small());
            });
        }
    });
}

/// The summary sentence of a report.
pub fn summary(r: &SimReport) -> String {
    let mut parts = Vec::new();
    for (m, key) in [
        (Mark::Rewritten, "sim.n_rewritten"),
        (Mark::Dropped, "sim.n_dropped"),
        (Mark::New, "sim.n_new"),
    ] {
        let n = r.count(m);
        if n > 0 {
            parts.push(tf(key, &[&n]));
        }
    }
    if r.pushed_affected > 0 {
        parts.push(tf("sim.n_pushed", &[&r.pushed_affected]));
    }
    if !r.conflicts.is_empty() {
        parts.push(tf("sim.n_conflicts", &[&r.conflicts.len()]));
    }
    if parts.is_empty() {
        t("sim.nothing").to_owned()
    } else {
        parts.join(", ")
    }
}

pub(crate) fn simulation(app: &App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some((_, op, r)) = &app.simulation else { return };
    let mut open = true;
    super::centered(ctx, tf("sim.title", &[&crate::ops::label_text(&op.label())]))
        .id(egui::Id::unique("simulation"))
        .collapsible(false)
        .default_width(760.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(RichText::new(summary(r)).strong());
            if r.pushed_affected > 0 {
                ui.colored_label(ui.visuals().warn_fg_color, t("sim.pushed_hint"));
            }
            if let Some(e) = &r.error {
                ui.colored_label(ui.visuals().error_fg_color, tf("sim.would_fail", &[e]));
            }
            if !r.conflicts.is_empty() {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tf("sim.conflicts", &[&r.conflicts.join(", ")]),
                );
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                ui.columns(2, |cols| {
                    column(&mut cols[0], t("sim.before"), &r.before);
                    column(&mut cols[1], t("sim.after"), &r.after);
                });
            });
            ui.separator();
            // Learning mode: what Git Herder will run.
            if let Some(mut command) = crate::ops::equivalent_command(op) {
                if r.mainline {
                    command.push_str(" -m 1");
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::ui::muted(ui, t("sim.command")));
                    ui.label(RichText::new(command).monospace());
                });
            }
            ui.label(crate::ui::muted(ui, t("sim.safe")));
            ui.horizontal(|ui| {
                if crate::ui::read_only::git_scope(ui, |ui| crisol::primary_button(ui, t("sim.run"), false))
                    .clicked()
                {
                    cmds.push(Cmd::RunPreviewed);
                }
                if ui.button(t("common.cancel")).clicked() {
                    cmds.push(Cmd::DismissPreview);
                }
            });
        });
    if !open {
        cmds.push(Cmd::DismissPreview);
    }
}
