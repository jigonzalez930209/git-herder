//! Bulk action report: one row per repository with its outcome, retry of the failed ones,
//! and the bulk actions menu shared by the dashboard and the sidebar groups.
use crisol::egui::{self, Color32, RichText, Ui};

use crate::app::{App, BulkOp, BulkScope, BulkState, BulkStatus, Cmd};
use crate::i18n::{t, tf};

/// Menu entries of the bulk actions for `scope` (inside a menu or context menu).
pub fn bulk_menu(ui: &mut Ui, scope: BulkScope, has_report: bool, cmds: &mut Vec<Cmd>) {
    for (op, hint) in [
        (BulkOp::Fetch, "bulk.hint.fetch"),
        (BulkOp::FetchPrune, "bulk.hint.fetch_prune"),
        (BulkOp::PullFf, "bulk.hint.pull"),
        (BulkOp::Push, "bulk.hint.push"),
        (BulkOp::Stash, "bulk.hint.stash"),
    ] {
        if crate::ui::read_only::git_button(ui, op.name())
            .on_hover_text(t(hint))
            .clicked()
        {
            cmds.push(Cmd::Bulk(op, scope));
            ui.close();
        }
    }
    if crate::ui::read_only::git_button(ui, t("bulk.op.checkout_prompt"))
        .on_hover_text(t("bulk.hint.checkout"))
        .clicked()
    {
        cmds.push(Cmd::BulkCheckoutPrompt(scope));
        ui.close();
    }
    if has_report {
        ui.separator();
        if ui.button(t("bulk.last_report")).clicked() {
            cmds.push(Cmd::ShowBulkReport(true));
            ui.close();
        }
    }
}

fn status_cell(ui: &mut Ui, s: &BulkStatus) {
    let (icon, color, text) = match s {
        BulkStatus::Pending => (
            "…",
            ui.visuals().weak_text_color(),
            t("bulk.status.pending").to_owned(),
        ),
        BulkStatus::Ok(_) => (
            "✔",
            Color32::from_rgb(46, 160, 67),
            t("bulk.status.ok").to_owned(),
        ),
        BulkStatus::Skipped(why) => (
            "–",
            ui.visuals().weak_text_color(),
            tf("bulk.status.skipped", &[why]),
        ),
        BulkStatus::Failed(kind, _) => {
            let why = match kind {
                Some(git_core::FailureKind::AuthRequired) => t("bulk.why.auth"),
                Some(git_core::FailureKind::Conflict) => t("bulk.why.conflict"),
                Some(git_core::FailureKind::NonFastForward) => t("bulk.why.nonff"),
                Some(git_core::FailureKind::IndexLocked) => t("bulk.why.locked"),
                _ => t("bulk.why.error"),
            };
            ("✖", ui.visuals().error_fg_color, why.to_owned())
        }
        BulkStatus::Cancelled => ("■", ui.visuals().warn_fg_color, t("status.cancelled").to_owned()),
    };
    // Icon + words: colour is never the only signal.
    ui.label(RichText::new(format!("{icon} {text}")).color(color));
}

fn table(ui: &mut Ui, b: &BulkState, cmds: &mut Vec<Cmd>) {
    egui::ScrollArea::vertical()
        .id_salt("bulk-report")
        .max_height(360.0)
        .show(ui, |ui| {
            egui::Grid::new("bulk-grid")
                .striped(true)
                .num_columns(3)
                .spacing([16.0, 4.0])
                .show(ui, |ui| {
                    for k in ["bulk.col.repo", "bulk.col.result", "bulk.col.detail"] {
                        ui.label(RichText::new(t(k)).strong());
                    }
                    ui.end_row();
                    for r in &b.rows {
                        if ui.link(&r.name).clicked() {
                            cmds.push(Cmd::OpenTab(r.id));
                        }
                        status_cell(ui, &r.status);
                        let detail = match &r.status {
                            BulkStatus::Ok(m) | BulkStatus::Failed(_, m) => m.as_str(),
                            _ => "",
                        };
                        let lbl = ui.add(egui::Label::new(crate::ui::muted(ui, detail)).truncate());
                        if !detail.is_empty() {
                            lbl.on_hover_text(detail);
                        }
                        ui.end_row();
                    }
                });
        });
}

/// Confirmation of a bulk push that reaches protected branches.
pub(crate) fn bulk_confirm(app: &App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some(p) = &app.bulk_confirm else { return };
    let message = tf(
        "bulk.confirm_protected",
        &[&p.protected.len(), &p.protected.join(", ")],
    );
    let prompt = crisol::ConfirmPrompt {
        title: t("bulk.confirm_title"),
        message: &message,
        confirm: t("common.confirm"),
        cancel: t("common.cancel"),
        danger: false,
    };
    match crisol::show_confirm_prompt(ctx, &prompt) {
        Some(crisol::PromptAction::Submit) => cmds.push(Cmd::BulkConfirm(true)),
        Some(crisol::PromptAction::Cancel) => cmds.push(Cmd::BulkConfirm(false)),
        _ => {}
    }
}

/// The report of the last bulk action (opened automatically when something failed).
pub(crate) fn bulk_report(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    if !app.bulk_report_open {
        return;
    }
    let Some(b) = app.bulk_report.clone() else {
        app.bulk_report_open = false;
        return;
    };
    let mut open = true;
    egui::Window::new(t("bulk.report_title"))
        .id(egui::Id::unique("bulk-report-window"))
        .collapsible(false)
        .default_width(560.0)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(RichText::new(&b.label).strong());
            let ok = b.count(|s| matches!(s, BulkStatus::Ok(_)));
            let skipped = b.count(|s| matches!(s, BulkStatus::Skipped(_)));
            let failed = b.failed();
            ui.label(tf("bulk.summary", &[&ok, &skipped, &failed]));
            ui.separator();
            table(ui, &b, cmds);
            ui.separator();
            ui.horizontal(|ui| {
                if failed > 0 && crate::ui::read_only::git_button(ui, tf("bulk.retry", &[&failed])).clicked()
                {
                    cmds.push(Cmd::BulkRetry);
                }
                if ui.button(t("common.close")).clicked() {
                    cmds.push(Cmd::ShowBulkReport(false));
                }
            });
        });
    if !open {
        app.bulk_report_open = false;
    }
}
