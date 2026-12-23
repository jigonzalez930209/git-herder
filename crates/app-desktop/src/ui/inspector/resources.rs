//! Branches, stashes, tags, remotes and worktrees / submodules tabs.
use super::*;

// ------------------------------------------------------------------ resource tabs

pub(crate) fn branches_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(info) = v.info.clone() else {
        ui.spinner();
        return;
    };
    ui.horizontal(|ui| {
        if crate::ui::read_only::git_button(ui, t("cmd.new_branch")).clicked() {
            cmds.push(Cmd::BranchPrompt(id, None));
        }
    });
    let now = crate::app::now_secs();
    egui::ScrollArea::vertical()
        .id_salt(("branches", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            for remote in [false, true] {
                ui.label(
                    RichText::new(if remote {
                        t("branches.remote")
                    } else {
                        t("branches.local")
                    })
                    .strong(),
                );
                for b in info.branches.iter().filter(|b| b.is_remote == remote) {
                    ui.horizontal(|ui| {
                        let mut name = RichText::new(&b.name).monospace();
                        if b.is_head {
                            name = name.strong();
                        }
                        // Counters and age stay visible next to a long name.
                        let max = (ui.available_width() - 130.0).max(80.0);
                        let r = ui
                            .scope(|ui| {
                                ui.set_max_width(max);
                                ui.add(egui::Button::selectable(b.is_head, name).truncate())
                            })
                            .inner
                            .on_hover_text(&b.name);
                        if r.double_clicked() && !b.is_head {
                            let op = if remote {
                                GitOp::CheckoutRemote {
                                    remote_branch: b.name.clone(),
                                    local: b.name.split_once('/').map(|x| x.1).unwrap_or(&b.name).to_owned(),
                                }
                            } else {
                                GitOp::Checkout {
                                    target: b.name.clone(),
                                    auto_stash: false,
                                }
                            };
                            cmds.push(Cmd::Git(id, op));
                        }
                        if r.clicked() {
                            v.selected = Some(b.oid.clone());
                            v.scroll_to_row = v.layout.row_of(&b.oid);
                        }
                        if b.ahead > 0 {
                            ui.label(RichText::new(format!("⬆{}", b.ahead)).small());
                        }
                        if b.behind > 0 {
                            ui.label(RichText::new(format!("⬇{}", b.behind)).small());
                        }
                        if b.upstream_gone {
                            ui.label(
                                RichText::new(t("branches.gone"))
                                    .small()
                                    .color(ui.visuals().warn_fg_color),
                            );
                        }
                        ui.label(crate::ui::muted(
                            ui,
                            crate::ui::relative_time(b.committer_time, now),
                        ));
                        r.context_menu(|ui| {
                            let mut it = |ui: &mut Ui, k: &str, c: Cmd| {
                                if crate::ui::read_only::cmd_button(ui, t(k), &c).clicked() {
                                    cmds.push(c);
                                    ui.close();
                                }
                            };
                            if !remote {
                                it(
                                    ui,
                                    "graph.checkout",
                                    Cmd::Git(
                                        id,
                                        GitOp::Checkout {
                                            target: b.name.clone(),
                                            auto_stash: false,
                                        },
                                    ),
                                );
                                it(
                                    ui,
                                    "branches.checkout_stash",
                                    Cmd::Git(
                                        id,
                                        GitOp::Checkout {
                                            target: b.name.clone(),
                                            auto_stash: true,
                                        },
                                    ),
                                );
                                it(
                                    ui,
                                    "graph.rename_branch",
                                    Cmd::RenameBranchPrompt(id, b.name.clone()),
                                );
                                if let Some(rb) = info
                                    .branches
                                    .iter()
                                    .find(|x| x.is_remote && x.name.ends_with(&format!("/{}", b.name)))
                                {
                                    it(
                                        ui,
                                        "branches.set_upstream",
                                        Cmd::Git(
                                            id,
                                            GitOp::SetUpstream {
                                                branch: b.name.clone(),
                                                upstream: rb.name.clone(),
                                            },
                                        ),
                                    );
                                }
                                it(
                                    ui,
                                    "graph.delete_branch",
                                    Cmd::Git(
                                        id,
                                        GitOp::DeleteBranch {
                                            name: b.name.clone(),
                                            force: false,
                                        },
                                    ),
                                );
                                it(
                                    ui,
                                    "branches.force_delete",
                                    Cmd::Git(
                                        id,
                                        GitOp::DeleteBranch {
                                            name: b.name.clone(),
                                            force: true,
                                        },
                                    ),
                                );
                            }
                            it(
                                ui,
                                "graph.merge_into_current",
                                Cmd::Git(
                                    id,
                                    GitOp::Merge {
                                        rev: b.name.clone(),
                                        mode: git_core::MergeMode::Default,
                                    },
                                ),
                            );
                            it(
                                ui,
                                "graph.rebase_current_onto",
                                Cmd::Git(id, GitOp::Rebase { onto: b.name.clone() }),
                            );
                            ui.menu_button(t("sim.menu"), |ui| {
                                it(
                                    ui,
                                    "graph.merge_into_current",
                                    Cmd::Simulate(
                                        id,
                                        GitOp::Merge {
                                            rev: b.name.clone(),
                                            mode: git_core::MergeMode::Default,
                                        },
                                    ),
                                );
                                it(
                                    ui,
                                    "graph.rebase_current_onto",
                                    Cmd::Simulate(id, GitOp::Rebase { onto: b.name.clone() }),
                                );
                            });
                            it(
                                ui,
                                "graph.new_branch",
                                Cmd::BranchPrompt(id, Some(b.name.clone())),
                            );
                            it(
                                ui,
                                "branches.worktree",
                                Cmd::WorktreePrompt(id, Some(b.name.clone())),
                            );
                        });
                    });
                }
                ui.add_space(6.0);
            }
        });
}

pub(crate) fn stashes_tab(ui: &mut Ui, v: &RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(info) = &v.info else { return };
    let now = crate::app::now_secs();
    egui::ScrollArea::vertical()
        .id_salt(("stashes", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            if crate::ui::read_only::git_button(ui, t("cmd.stash")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::StashPush {
                        message: None,
                        include_untracked: true,
                        paths: Vec::new(),
                    },
                ));
            }
            if info.stashes.is_empty() {
                ui.label(crate::ui::muted(ui, t("stashes.empty")));
            }
            for s in &info.stashes {
                // The message on its own line: long ones must not push the buttons out.
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("stash@{{{}}}", s.index)).monospace());
                    ui.label(crate::ui::muted(ui, crate::ui::relative_time(s.time, now)));
                    ui.add(egui::Label::new(&s.message).truncate())
                        .on_hover_text(&s.message);
                });
                crate::ui::style::button_row(ui, |ui| {
                    ui.add_space(12.0);
                    if crate::ui::read_only::git_small_button(ui, t("stashes.apply")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::StashApply {
                                index: s.index,
                                pop: false,
                            },
                        ));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("stashes.pop")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::StashApply {
                                index: s.index,
                                pop: true,
                            },
                        ));
                    }
                    if crate::ui::style::small_button(ui, t("stashes.show")).clicked() {
                        cmds.push(Cmd::SelectCommit(id, s.oid.clone()));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("stashes.drop")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::StashDrop { index: s.index }));
                    }
                });
            }
        });
}

pub(crate) fn tags_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(info) = &v.info else { return };
    if info.tags.is_empty() {
        ui.label(crate::ui::muted(ui, t("tags.empty")));
    }
    egui::ScrollArea::vertical()
        .id_salt(("tags", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            for tg in &info.tags {
                crate::ui::style::button_row(ui, |ui| {
                    if ui.link(RichText::new(&tg.name).monospace()).clicked() {
                        cmds.push(Cmd::SelectCommit(id, tg.oid.clone()));
                        v.scroll_to_row = v.layout.row_of(&tg.oid);
                    }
                    if tg.annotated {
                        ui.label(crate::ui::muted(ui, &tg.subject));
                    }
                    if crate::ui::style::small_button(ui, t("tags.push")).clicked() {
                        cmds.push(Cmd::RunInTerminal(
                            id,
                            format!(
                                "git push origin {}",
                                crate::ops::shell_quote(&format!("refs/tags/{}", tg.name))
                            ),
                        ));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("tags.delete")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::DeleteTag(tg.name.clone())));
                    }
                });
            }
        });
}

pub(crate) fn remotes_tab(ui: &mut Ui, v: &RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(info) = &v.info else { return };
    egui::ScrollArea::vertical()
        .id_salt(("remotes", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            if crate::ui::read_only::git_button(ui, t("remotes.add")).clicked() {
                cmds.push(Cmd::RemotePrompt(id));
            }
            for r in &info.remotes {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    crate::ui::style::button_row(ui, |ui| {
                        ui.label(RichText::new(&r.name).strong());
                        if crate::ui::read_only::git_small_button(ui, t("cmd.fetch")).clicked() {
                            cmds.push(Cmd::Git(
                                id,
                                GitOp::Fetch {
                                    remote: Some(r.name.clone()),
                                    prune: false,
                                },
                            ));
                        }
                        if crate::ui::read_only::git_small_button(ui, t("remotes.prune")).clicked() {
                            cmds.push(Cmd::Git(id, GitOp::RemotePrune(r.name.clone())));
                        }
                        if crate::ui::read_only::git_small_button(ui, t("remotes.remove")).clicked() {
                            cmds.push(Cmd::Git(id, GitOp::RemoteRemove(r.name.clone())));
                        }
                    });
                    ui.label(RichText::new(&r.fetch_url).monospace().small());
                    if r.push_url != r.fetch_url {
                        ui.label(RichText::new(format!("push: {}", r.push_url)).monospace().small());
                    }
                });
            }
        });
}

pub(crate) fn worktrees_tab(ui: &mut Ui, v: &RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let Some(info) = &v.info else { return };
    egui::ScrollArea::vertical()
        .id_salt(("worktrees", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if crate::ui::read_only::git_button(ui, t("worktrees.add")).clicked() {
                    cmds.push(Cmd::WorktreePrompt(id, None));
                }
                if crate::ui::read_only::git_button(ui, t("worktrees.prune")).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::WorktreePrune));
                }
            });
            for w in &info.worktrees {
                let label = format!(
                    "{} — {}",
                    w.branch.as_deref().unwrap_or("(detached)"),
                    w.path.display()
                );
                ui.add(egui::Label::new(RichText::new(label).monospace()).truncate());
                crate::ui::style::button_row(ui, |ui| {
                    if w.is_main {
                        ui.label(crate::ui::muted(ui, t("worktrees.main")));
                    } else {
                        if w.prunable {
                            ui.label(
                                RichText::new(t("worktrees.prunable"))
                                    .small()
                                    .color(ui.visuals().warn_fg_color),
                            );
                        }
                        if crate::ui::style::small_button(ui, t("worktrees.open")).clicked() {
                            cmds.push(Cmd::OpenWorktree(w.path.clone()));
                        }
                        if crate::ui::read_only::git_small_button(ui, t("worktrees.remove")).clicked() {
                            cmds.push(Cmd::Git(
                                id,
                                GitOp::WorktreeRemove {
                                    path: w.path.clone(),
                                    force: false,
                                },
                            ));
                        }
                    }
                });
            }
            if !info.submodules.is_empty() {
                ui.separator();
                crate::ui::style::section(ui, t("submodules.title"));
                ui.horizontal(|ui| {
                    if crate::ui::read_only::git_small_button(ui, t("submodules.update")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::SubmoduleUpdate { init: true }));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("submodules.sync")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::SubmoduleSync));
                    }
                });
                for s in &info.submodules {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&s.path).monospace());
                        ui.label(crate::ui::muted(ui, format!("{:?}", s.state)));
                        if crate::ui::style::small_button(ui, t("submodules.open")).clicked() {
                            cmds.push(Cmd::OpenSubmodule(id, s.path.clone()));
                        }
                    });
                }
            }
            lfs_section(ui, v, id, cmds);
        });
}
