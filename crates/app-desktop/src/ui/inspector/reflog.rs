//! Reflog (Tools view): where HEAD has been, newest first. Entries no branch, tag or
//! remote reaches any more are marked "lost" — the commits a reset, rebase or deleted
//! branch left behind — and can be brought back as a branch, checked out or browsed.
use super::*;

pub(crate) fn reflog_section(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let now = crate::app::now_secs();
    let lost = v
        .reflog
        .as_ref()
        .map(|r| r.iter().filter(|e| e.lost).count())
        .unwrap_or(0);
    let title = match &v.reflog {
        Some(r) => tf("reflog.title_n", &[&r.len(), &lost]),
        None => t("reflog.title").to_owned(),
    };
    ui.label(RichText::new(title).strong());
    if v.reflog.is_none() && !v.reflog_loading && !v.reflog_tried {
        v.reflog_tried = true;
        cmds.push(Cmd::LoadReflog(id));
    }
    ui.horizontal(|ui| {
        if ui.button(t("reflog.load")).clicked() {
            cmds.push(Cmd::LoadReflog(id));
        }
        if v.reflog_loading {
            ui.spinner();
        }
    });
    ui.label(crate::ui::muted(ui, t("reflog.hint")));
    let Some(entries) = &v.reflog else { return };
    egui::ScrollArea::vertical()
        .id_salt(("reflog-list", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            for (i, e) in entries.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("HEAD@{{{i}}}")).monospace().small());
                    ui.label(RichText::new(&e.oid[..e.oid.len().min(7)]).monospace());
                    if e.lost {
                        // Words, not only colour.
                        ui.label(
                            RichText::new(t("reflog.lost"))
                                .color(ui.visuals().warn_fg_color)
                                .strong(),
                        )
                        .on_hover_text(t("reflog.lost_hint"));
                    }
                    ui.label(&e.message);
                    ui.label(crate::ui::muted(ui, crate::ui::relative_time(e.time, now)));
                });
                crate::ui::style::button_row(ui, |ui| {
                    if crate::ui::read_only::git_small_button(ui, t("reflog.branch_here")).clicked() {
                        cmds.push(Cmd::BranchPrompt(id, Some(e.oid.clone())));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("graph.checkout_detached")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::CheckoutDetached(e.oid.clone())));
                    }
                    if crate::ui::style::small_button(ui, t("tree.browse")).clicked() {
                        cmds.push(Cmd::ShowView(id, InspectorTab::Commit));
                        cmds.push(Cmd::SelectCommit(id, e.oid.clone()));
                        cmds.push(Cmd::BrowseTree(id, e.oid.clone(), String::new()));
                    }
                });
            }
        });
}
