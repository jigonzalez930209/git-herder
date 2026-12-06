//! Git LFS section (Worktrees view): tracked files downloaded or still pointers, locks
//! (with owner) to unlock, lock a file, download the content.
use super::*;

pub(crate) fn lfs_section(ui: &mut Ui, v: &RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    if !v.info.as_ref().is_some_and(|i| i.lfs) {
        return;
    }
    ui.separator();
    ui.horizontal(|ui| {
        crate::ui::style::section(ui, t("lfs.title"));
        if crate::ui::style::small_button(ui, t("lfs.refresh")).clicked() {
            cmds.push(Cmd::LoadLfs(id));
        }
        if crate::ui::read_only::git_small_button(ui, t("lfs.pull"))
            .on_hover_text(t("lfs.pull_hint"))
            .clicked()
        {
            cmds.push(Cmd::Git(id, GitOp::LfsPull));
        }
        if crate::ui::read_only::git_small_button(ui, t("lfs.lock_prompt")).clicked() {
            cmds.push(Cmd::LfsLockPrompt(id));
        }
    });
    let Some(l) = &v.lfs else {
        ui.label(crate::ui::muted(ui, t("lfs.not_loaded")));
        return;
    };
    if let Some(e) = &l.error {
        ui.colored_label(ui.visuals().warn_fg_color, e);
    }
    let pointers: Vec<&String> = l.files.iter().filter(|(_, d)| !d).map(|(p, _)| p).collect();
    ui.label(tf("lfs.files", &[&l.files.len(), &pointers.len()]));
    for p in pointers.iter().take(20) {
        ui.label(
            RichText::new(format!("{p}  ({})", t("lfs.pointer")))
                .monospace()
                .small(),
        );
    }
    if !l.locks.is_empty() {
        ui.label(RichText::new(t("lfs.locks")).strong());
    }
    for k in &l.locks {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&k.path).monospace());
            ui.label(crate::ui::muted(ui, tf("lfs.locked_by", &[&k.owner])));
            if crate::ui::read_only::git_small_button(ui, t("lfs.unlock")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::LfsUnlock {
                        path: k.path.clone(),
                        force: false,
                    },
                ));
            }
            if crate::ui::read_only::git_small_button(ui, t("lfs.force_unlock"))
                .on_hover_text(t("lfs.force_unlock_hint"))
                .clicked()
            {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::LfsUnlock {
                        path: k.path.clone(),
                        force: true,
                    },
                ));
            }
        });
    }
}
