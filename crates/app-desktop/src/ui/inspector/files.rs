//! File lists of the Changes view (staged, unstaged, untracked, conflicts).
use super::*;

// ------------------------------------------------------------------ changes tab

pub(crate) fn status_letter(e: &FileEntry, staged: bool) -> char {
    if e.is_conflicted() {
        'U'
    } else if e.kind == git_core::EntryKind::Untracked {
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
    /// Files to resolve one by one: no bulk actions.
    Conflict,
}

impl ListKind {
    /// The list whose diff and row actions apply.
    pub(crate) fn diffed(self) -> Self {
        if self == Self::Conflict {
            Self::Unstaged
        } else {
            self
        }
    }
}

pub(crate) struct ListCtx<'a> {
    pub(crate) id: ProjectId,
    pub(crate) root: &'a std::path::Path,
    pub(crate) cmds: &'a mut Vec<Cmd>,
}

/// Section title with its bulk actions.
pub(crate) fn section_header(
    ui: &mut Ui,
    ctx: &mut ListCtx<'_>,
    title: &str,
    entries: &[FileEntry],
    kind: ListKind,
) {
    let id = ctx.id;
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
                    if crate::ui::read_only::git_small_button(ui, t("changes.unstage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::UnstageAll));
                    }
                }
                ListKind::Unstaged => {
                    if crate::ui::read_only::git_small_button(ui, t("changes.discard_all")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::Discard {
                                tracked: paths.clone(),
                                untracked: Vec::new(),
                            },
                        ));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("changes.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::Stage(paths)));
                    }
                }
                ListKind::Conflict => {}
                ListKind::Untracked => {
                    if crate::ui::read_only::git_small_button(ui, t("changes.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::Stage(paths)));
                    }
                }
            }
        });
    });
}

/// One file row of the Changes view.
pub(crate) fn file_row(ui: &mut Ui, v: &mut RepoView, ctx: &mut ListCtx<'_>, e: &FileEntry, kind: ListKind) {
    let (id, root) = (ctx.id, ctx.root);
    let cmds = &mut *ctx.cmds;
    let key = match kind {
        ListKind::Staged => DiffKey::Staged(e.path.clone()),
        ListKind::Unstaged | ListKind::Conflict => DiffKey::Unstaged(e.path.clone()),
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
        // Buttons at the right end of the row; the name starts next to its icon.
        let buttons = if kind == ListKind::Staged || e.is_conflicted() {
            1.0
        } else {
            2.0
        };
        let label_w = (ui.available_width() - buttons * 29.0).max(40.0);
        let size = egui::vec2(label_w, ui.spacing().interact_size.y);
        let label = (RichText::new(name).monospace(), egui::Atom::grow());
        let r = ui
            .allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_max_width(label_w);
                ui.add(
                    egui::Button::selectable(selected, label)
                        .truncate()
                        .min_size(size),
                )
            })
            .inner
            .on_hover_text(&e.path);
        if r.clicked() {
            v.selected_file = Some((key.clone(), e.path.clone()));
            if letter == 'U' {
                cmds.push(Cmd::LoadConflict(id, e.path.clone()));
            } else {
                cmds.push(Cmd::LoadDiff(id, key.clone()));
            }
        }
        r.context_menu(|ui| {
            let pctx = plugin_host::Context {
                path: Some(e.path.clone()),
                ..Default::default()
            };
            crate::ui::plugin_menu(ui, id, plugin_host::When::File, &pctx, cmds);
            let p = vec![e.path.clone()];
            let mut it = |ui: &mut Ui, k: &str, c: Cmd| {
                if crate::ui::read_only::cmd_button(ui, t(k), &c).clicked() {
                    cmds.push(c);
                    ui.close();
                }
            };
            match kind {
                ListKind::Staged => it(ui, "changes.unstage", Cmd::Git(id, GitOp::Unstage(p.clone()))),
                ListKind::Unstaged | ListKind::Conflict => {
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
                                pattern: crate::ops::ignore_pattern(&e.path),
                                local: false,
                            },
                        ),
                    );
                }
            }
            if e.is_conflicted() {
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
            if kind != ListKind::Untracked {
                it(ui, "changes.rename", Cmd::RenameFilePrompt(id, e.path.clone()));
            }
            it(ui, "changes.history", Cmd::LoadHistory(id, e.path.clone()));
            it(ui, "changes.blame", Cmd::LoadBlame(id, e.path.clone()));
            it(ui, "changes.open", Cmd::OpenInEditor(root.join(&e.path)));
            it(ui, "changes.reveal", Cmd::Reveal(root.join(&e.path)));
            it(ui, "changes.copy_path", Cmd::CopyText(e.path.clone()));
        });
        if kind != ListKind::Staged && !e.is_conflicted() {
            let (tip, op) = if kind == ListKind::Untracked {
                let untracked = vec![e.path.clone()];
                ("changes.delete_untracked", (Vec::new(), untracked))
            } else {
                ("changes.discard", (vec![e.path.clone()], Vec::new()))
            };
            if crate::ui::read_only::git_scope(ui, |ui| crate::ui::style::icon_button(ui, "undo-2", t(tip))) {
                let (tracked, untracked) = op;
                cmds.push(Cmd::Git(id, GitOp::Discard { tracked, untracked }));
            }
        }
        // Staging a conflicted file marks it as resolved: say so.
        let stage = if e.is_conflicted() {
            "changes.mark_resolved"
        } else {
            "changes.stage"
        };
        if kind != ListKind::Staged
            && crate::ui::read_only::git_scope(ui, |ui| crate::ui::style::icon_button(ui, "plus", t(stage)))
        {
            cmds.push(Cmd::Git(id, GitOp::Stage(vec![e.path.clone()])));
        }
        if kind == ListKind::Staged
            && crate::ui::read_only::git_scope(ui, |ui| {
                crate::ui::style::icon_button(ui, "minus", t("changes.unstage"))
            })
        {
            cmds.push(Cmd::Git(id, GitOp::Unstage(vec![e.path.clone()])));
        }
    });
}
