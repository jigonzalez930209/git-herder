//! File lists of the Changes view (staged, unstaged, untracked, conflicts).
use super::*;

// ------------------------------------------------------------------ changes tab

pub(crate) fn status_letter(e: &FileEntry, staged: bool) -> char {
    if e.kind == git_core::EntryKind::Untracked {
        '?'
    } else if staged {
        e.index
    } else {
        e.worktree
    }
}

/// Which section of the Changes view a file list shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListKind {
    Staged,
    Unstaged,
    Untracked,
}

pub(crate) struct ListCtx<'a> {
    pub(crate) id: ProjectId,
    pub(crate) root: &'a std::path::Path,
    pub(crate) cmds: &'a mut Vec<Cmd>,
}

pub(crate) fn file_list(
    ui: &mut Ui,
    v: &mut RepoView,
    ctx: &mut ListCtx<'_>,
    title: &str,
    entries: &[FileEntry],
    kind: ListKind,
) {
    let (id, root) = (ctx.id, ctx.root);
    let cmds = &mut *ctx.cmds;
    if entries.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{title} ({})", entries.len())).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let paths: Vec<String> = entries.iter().map(|e| e.path.clone()).collect();
            match kind {
                ListKind::Staged => {
                    if ui.small_button(t("changes.unstage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::UnstageAll));
                    }
                }
                ListKind::Unstaged => {
                    if ui.small_button(t("changes.discard_all")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::Discard {
                                tracked: paths.clone(),
                                untracked: Vec::new(),
                            },
                        ));
                    }
                    if ui.small_button(t("changes.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::Stage(paths)));
                    }
                }
                ListKind::Untracked => {
                    if ui.small_button(t("changes.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::Stage(paths)));
                    }
                }
            }
        });
    });
    let mut last_dir = String::new();
    for e in entries {
        if v.tree_view {
            let dir = e.path.rsplit_once('/').map(|x| x.0).unwrap_or("").to_owned();
            if dir != last_dir {
                ui.label(crate::ui::muted(
                    ui,
                    if dir.is_empty() {
                        "./".to_owned()
                    } else {
                        format!("{dir}/")
                    },
                ));
                last_dir = dir;
            }
        }
        let key = match kind {
            ListKind::Staged => DiffKey::Staged(e.path.clone()),
            ListKind::Unstaged => DiffKey::Unstaged(e.path.clone()),
            ListKind::Untracked => DiffKey::Untracked(e.path.clone()),
        };
        let selected = v
            .selected_file
            .as_ref()
            .is_some_and(|(k, p)| *k == key && *p == e.path);
        ui.horizontal(|ui| {
            let letter = status_letter(e, kind == ListKind::Staged);
            let color = match letter {
                'A' | '?' => ADD,
                'D' => DEL,
                'U' => ui.visuals().warn_fg_color,
                _ => ui.visuals().hyperlink_color,
            };
            ui.label(
                RichText::new(letter.to_string())
                    .monospace()
                    .strong()
                    .color(color),
            );
            crate::ui::style::icon(
                ui,
                crate::ui::style::file_icon(&e.path),
                ui.visuals().weak_text_color(),
            );
            let name = if v.tree_view {
                e.path.rsplit('/').next().unwrap_or(&e.path).to_owned()
            } else {
                e.path.clone()
            };
            let r = ui.selectable_label(selected, RichText::new(name).monospace());
            if r.clicked() {
                v.selected_file = Some((key.clone(), e.path.clone()));
                cmds.push(Cmd::LoadDiff(id, key.clone()));
            }
            r.context_menu(|ui| {
                let p = vec![e.path.clone()];
                let mut it = |ui: &mut Ui, k: &str, c: Cmd| {
                    if ui.button(t(k)).clicked() {
                        cmds.push(c);
                        ui.close();
                    }
                };
                match kind {
                    ListKind::Staged => it(ui, "changes.unstage", Cmd::Git(id, GitOp::Unstage(p.clone()))),
                    ListKind::Unstaged => {
                        it(ui, "changes.stage", Cmd::Git(id, GitOp::Stage(p.clone())));
                        it(
                            ui,
                            "changes.discard",
                            Cmd::Git(
                                id,
                                GitOp::Discard {
                                    tracked: p.clone(),
                                    untracked: Vec::new(),
                                },
                            ),
                        );
                    }
                    ListKind::Untracked => {
                        it(ui, "changes.stage", Cmd::Git(id, GitOp::Stage(p.clone())));
                        it(
                            ui,
                            "changes.delete_untracked",
                            Cmd::Git(
                                id,
                                GitOp::Discard {
                                    tracked: Vec::new(),
                                    untracked: p.clone(),
                                },
                            ),
                        );
                        it(
                            ui,
                            "changes.ignore",
                            Cmd::Git(
                                id,
                                GitOp::Ignore {
                                    pattern: format!("/{}", e.path),
                                    local: false,
                                },
                            ),
                        );
                    }
                }
                if e.index == 'U' || e.worktree == 'U' {
                    it(ui, "changes.resolve", Cmd::LoadConflict(id, e.path.clone()));
                    it(
                        ui,
                        "changes.mark_resolved",
                        Cmd::Git(id, GitOp::MarkResolved(e.path.clone())),
                    );
                }
                it(
                    ui,
                    "changes.stash_file",
                    Cmd::Git(
                        id,
                        GitOp::StashPush {
                            message: None,
                            include_untracked: kind == ListKind::Untracked,
                            paths: p.clone(),
                        },
                    ),
                );
                ui.separator();
                it(ui, "changes.history", Cmd::LoadHistory(id, e.path.clone()));
                it(ui, "changes.blame", Cmd::LoadBlame(id, e.path.clone()));
                it(ui, "changes.open", Cmd::OpenInEditor(root.join(&e.path)));
                it(ui, "changes.reveal", Cmd::Reveal(root.join(&e.path)));
                it(ui, "changes.copy_path", Cmd::CopyText(e.path.clone()));
            });
            if kind != ListKind::Staged && crate::ui::style::icon_button(ui, "plus", t("changes.stage")) {
                cmds.push(Cmd::Git(id, GitOp::Stage(vec![e.path.clone()])));
            }
            if kind == ListKind::Staged && crate::ui::style::icon_button(ui, "minus", t("changes.unstage")) {
                cmds.push(Cmd::Git(id, GitOp::Unstage(vec![e.path.clone()])));
            }
        });
    }
    ui.add_space(4.0);
}
