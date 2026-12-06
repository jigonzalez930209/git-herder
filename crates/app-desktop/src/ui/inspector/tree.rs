//! Browsing the files of a commit (Commit view): folders, files, open a read-only copy
//! or save one, as it was at that commit.
use super::*;
use git_core::repo::TreeKind;

/// Returns `true` when the tree is shown (it replaces the changed-files list).
pub(crate) fn tree_panel(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) -> bool {
    let Some(tb) = v.tree.clone() else { return false };
    if v.selected.as_deref() != Some(tb.rev.as_str()) {
        return false;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(t("tree.title")).strong());
        // Breadcrumb: root / a / b.
        if ui
            .link(RichText::new(&tb.rev[..tb.rev.len().min(7)]).monospace())
            .clicked()
        {
            cmds.push(Cmd::BrowseTree(id, tb.rev.clone(), String::new()));
        }
        let mut acc = String::new();
        for part in tb.dir.split('/').filter(|p| !p.is_empty()) {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(part);
            ui.label("/");
            if ui.link(part).clicked() {
                cmds.push(Cmd::BrowseTree(id, tb.rev.clone(), acc.clone()));
            }
        }
        if crate::ui::style::small_button(ui, t("tree.close")).clicked() {
            cmds.push(Cmd::CloseTree(id));
        }
    });
    if tb.loading {
        ui.spinner();
    }
    if let Some(e) = &tb.error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    for e in &tb.entries {
        ui.horizontal(|ui| match e.kind {
            TreeKind::Dir => {
                crate::ui::style::paint_icon(
                    ui,
                    "folder",
                    ui.cursor().left_center() + egui::vec2(7.0, 0.0),
                    14.0,
                    ui.visuals().text_color(),
                );
                ui.add_space(16.0);
                if ui.link(format!("{}/", e.name)).clicked() {
                    cmds.push(Cmd::BrowseTree(id, tb.rev.clone(), e.path.clone()));
                }
            }
            TreeKind::Submodule => {
                ui.add_space(16.0);
                ui.label(format!("{} ({})", e.name, t("tree.submodule")));
            }
            TreeKind::File => {
                ui.add_space(16.0);
                ui.label(RichText::new(&e.name).monospace());
                if let Some(s) = e.size {
                    ui.label(crate::ui::muted(ui, crate::ui::bytes(s)));
                }
                if crate::ui::style::small_button(ui, t("tree.open"))
                    .on_hover_text(t("tree.open_hint"))
                    .clicked()
                {
                    cmds.push(Cmd::OpenFileAt(id, tb.rev.clone(), e.path.clone()));
                }
                if crate::ui::style::small_button(ui, t("tree.save")).clicked() {
                    cmds.push(Cmd::SaveFileAt(id, tb.rev.clone(), e.path.clone()));
                }
            }
        });
    }
    true
}
