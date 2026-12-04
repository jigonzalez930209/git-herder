//! Commit context menu of the graph (branches, remotes, rewrite, reset, compare, copy).
use super::*;

pub(crate) fn context_menu(
    ui: &mut Ui,
    id: ProjectId,
    v: &RepoView,
    c: &Commit,
    plugins: &[plugin_host::OfferedCommand],
    cmds: &mut Vec<Cmd>,
) {
    let oid = c.oid.clone();
    // Focus a branch at this commit: its history highlighted, the rest dimmed.
    for r in &c.refs {
        if let RefLabel::Local(b) | RefLabel::HeadBranch(b) | RefLabel::Remote(b) = r
            && ui.button(tf("graph.focus_branch", &[b])).clicked()
        {
            cmds.push(Cmd::FocusBranch(id, Some(b.clone())));
            ui.close();
        }
    }
    let mut item = |ui: &mut Ui, key: &str, cmd: Cmd| {
        if crate::ui::read_only::cmd_button(ui, t(key), &cmd).clicked() {
            cmds.push(cmd);
            ui.close();
        }
    };
    // Branches at this commit.
    let locals: Vec<&str> = c
        .refs
        .iter()
        .filter_map(|r| match r {
            RefLabel::Local(n) | RefLabel::HeadBranch(n) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let remotes: Vec<&str> = c
        .refs
        .iter()
        .filter_map(|r| {
            if let RefLabel::Remote(n) = r {
                Some(n.as_str())
            } else {
                None
            }
        })
        .collect();
    for b in &locals {
        ui.menu_button(b.to_string(), |ui| {
            item(
                ui,
                "graph.checkout",
                Cmd::Git(
                    id,
                    GitOp::Checkout {
                        target: (*b).into(),
                        auto_stash: false,
                    },
                ),
            );
            item(
                ui,
                "graph.merge_into_current",
                Cmd::Git(
                    id,
                    GitOp::Merge {
                        rev: (*b).into(),
                        mode: MergeMode::Default,
                    },
                ),
            );
            item(
                ui,
                "graph.rebase_current_onto",
                Cmd::Git(id, GitOp::Rebase { onto: (*b).into() }),
            );
            ui.menu_button(t("sim.menu"), |ui| {
                item(
                    ui,
                    "graph.merge_into_current",
                    Cmd::Simulate(
                        id,
                        GitOp::Merge {
                            rev: (*b).into(),
                            mode: MergeMode::Default,
                        },
                    ),
                );
                item(
                    ui,
                    "graph.rebase_current_onto",
                    Cmd::Simulate(id, GitOp::Rebase { onto: (*b).into() }),
                );
            });
            item(
                ui,
                "graph.rename_branch",
                Cmd::RenameBranchPrompt(id, (*b).into()),
            );
            item(
                ui,
                "graph.push_branch",
                Cmd::Git(
                    id,
                    GitOp::Push {
                        remote: None,
                        branch: Some((*b).into()),
                        set_upstream: true,
                        force_with_lease: false,
                        tags: false,
                    },
                ),
            );
            item(
                ui,
                "graph.delete_branch",
                Cmd::Git(
                    id,
                    GitOp::DeleteBranch {
                        name: (*b).into(),
                        force: false,
                    },
                ),
            );
        });
    }
    for r in &remotes {
        ui.menu_button(format!("☁ {r}"), |ui| {
            let local = r.split_once('/').map(|x| x.1).unwrap_or(r).to_owned();
            item(
                ui,
                "graph.checkout_remote",
                Cmd::Git(
                    id,
                    GitOp::CheckoutRemote {
                        remote_branch: (*r).into(),
                        local,
                    },
                ),
            );
            item(
                ui,
                "graph.merge_into_current",
                Cmd::Git(
                    id,
                    GitOp::Merge {
                        rev: (*r).into(),
                        mode: MergeMode::Default,
                    },
                ),
            );
            if let Some((remote, branch)) = r.split_once('/') {
                item(
                    ui,
                    "graph.delete_remote_branch",
                    Cmd::Git(
                        id,
                        GitOp::DeleteRemoteBranch {
                            remote: remote.into(),
                            branch: branch.into(),
                        },
                    ),
                );
            }
        });
    }
    if !locals.is_empty() || !remotes.is_empty() {
        ui.separator();
    }
    item(
        ui,
        "graph.checkout_detached",
        Cmd::Git(id, GitOp::CheckoutDetached(oid.clone())),
    );
    item(ui, "graph.new_branch", Cmd::BranchPrompt(id, Some(oid.clone())));
    item(ui, "graph.new_tag", Cmd::TagPrompt(id, oid.clone()));
    ui.separator();
    item(
        ui,
        "graph.cherry_pick",
        Cmd::Git(id, GitOp::CherryPick(oid.clone())),
    );
    item(ui, "graph.revert", Cmd::Git(id, GitOp::Revert(oid.clone())));
    item(
        ui,
        "graph.merge_commit",
        Cmd::Git(
            id,
            GitOp::Merge {
                rev: oid.clone(),
                mode: MergeMode::NoFastForward,
            },
        ),
    );
    item(
        ui,
        "graph.rebase_onto",
        Cmd::Git(id, GitOp::Rebase { onto: oid.clone() }),
    );
    item(
        ui,
        "graph.interactive_rebase",
        Cmd::StartRebasePlan(id, oid.clone()),
    );
    ui.menu_button(t("graph.reset"), |ui| {
        for (k, mode) in [
            ("graph.reset_soft", ResetMode::Soft),
            ("graph.reset_mixed", ResetMode::Mixed),
            ("graph.reset_hard", ResetMode::Hard),
        ] {
            item(
                ui,
                k,
                Cmd::Git(
                    id,
                    GitOp::Reset {
                        rev: oid.clone(),
                        mode,
                    },
                ),
            );
        }
    });
    ui.menu_button(t("sim.menu"), |ui| {
        item(
            ui,
            "graph.merge_commit",
            Cmd::Simulate(
                id,
                GitOp::Merge {
                    rev: oid.clone(),
                    mode: MergeMode::NoFastForward,
                },
            ),
        );
        item(
            ui,
            "graph.rebase_onto",
            Cmd::Simulate(id, GitOp::Rebase { onto: oid.clone() }),
        );
        item(
            ui,
            "graph.reset_hard",
            Cmd::Simulate(
                id,
                GitOp::Reset {
                    rev: oid.clone(),
                    mode: ResetMode::Hard,
                },
            ),
        );
    });
    ui.separator();
    if v.compare.as_deref() == Some(oid.as_str()) {
        item(ui, "graph.compare_clear", Cmd::SetCompare(id, None));
    } else {
        item(ui, "graph.compare_base", Cmd::SetCompare(id, Some(oid.clone())));
    }
    ui.menu_button(t("graph.copy"), |ui| {
        item(ui, "graph.copy_hash", Cmd::CopyText(oid.clone()));
        item(ui, "graph.copy_short", Cmd::CopyText(c.short().to_owned()));
        item(ui, "graph.copy_message", Cmd::CopyText(c.summary.clone()));
        item(
            ui,
            "graph.copy_command",
            Cmd::CopyText(format!("git show {}", c.short())),
        );
    });
    item(
        ui,
        "graph.export_patch",
        Cmd::RunInTerminal(id, format!("git format-patch -1 {}", c.short())),
    );
    plugin_items(ui, id, c, plugins, cmds);
}

/// Plugin commands: commit ones for this commit, branch ones for each local branch here.
fn plugin_items(
    ui: &mut Ui,
    id: ProjectId,
    c: &Commit,
    plugins: &[plugin_host::OfferedCommand],
    cmds: &mut Vec<Cmd>,
) {
    let branches: Vec<&str> = c
        .refs
        .iter()
        .filter_map(|r| match r {
            RefLabel::Local(n) | RefLabel::HeadBranch(n) => Some(n.as_str()),
            _ => None,
        })
        .collect();
    let mut items: Vec<(String, plugin_host::Context, &plugin_host::OfferedCommand)> = Vec::new();
    for p in plugins {
        match p.when {
            plugin_host::When::Commit => items.push((
                format!("{}: {}", p.plugin_name, p.title),
                plugin_host::Context {
                    commit: Some(c.oid.clone()),
                    ..Default::default()
                },
                p,
            )),
            plugin_host::When::Branch => {
                for b in &branches {
                    items.push((
                        format!("{}: {} ({b})", p.plugin_name, p.title),
                        plugin_host::Context {
                            commit: Some(c.oid.clone()),
                            branch: Some((*b).to_owned()),
                            ..Default::default()
                        },
                        p,
                    ));
                }
            }
            _ => {}
        }
    }
    if items.is_empty() {
        return;
    }
    ui.separator();
    ui.menu_button(t("plugins.menu"), |ui| {
        for (label, ctx, p) in items {
            if crate::ui::read_only::git_button(ui, label).clicked() {
                cmds.push(Cmd::PluginRun(id, p.plugin.clone(), p.id.clone(), ctx));
                ui.close();
            }
        }
    });
}
