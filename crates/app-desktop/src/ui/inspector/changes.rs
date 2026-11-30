//! Changes tab: sync bar, commit box and working-tree diff.
use super::*;

pub(crate) fn commit_box(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    conventional: bool,
    signoff_default: bool,
    cmds: &mut Vec<Cmd>,
) {
    let staged = v.status.as_ref().map(|s| s.staged()).unwrap_or(0);
    let template = v.info.as_ref().and_then(|i| i.template.clone());
    let cb = &mut v.commit_box;
    if !cb.prefilled_template && cb.message.is_empty() {
        if let Some(tpl) = template {
            cb.message = tpl;
        }
        cb.prefilled_template = true;
        cb.signoff = signoff_default;
    }
    ui.separator();
    ui.add(
        egui::TextEdit::multiline(&mut cb.message)
            .hint_text(t("commit.message_hint"))
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace),
    );
    let (subj, body) = message_metrics(&cb.message);
    ui.horizontal_wrapped(|ui| {
        let sc = if subj > 72 {
            DEL
        } else if subj > 50 {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().weak_text_color()
        };
        ui.label(RichText::new(format!("{subj}/50")).small().color(sc));
        if body > 72 {
            ui.label(
                RichText::new(tf("commit.body_long", &[&body]))
                    .small()
                    .color(ui.visuals().warn_fg_color),
            );
        }
        if conventional
            && let Some(first) = cb.message.lines().next()
            && let Some(err) = crate::ops::lint_conventional(first)
        {
            ui.label(RichText::new(err).small().color(ui.visuals().warn_fg_color));
        }
        if let Some(info) = &v.info
            && info.signing.enabled
        {
            ui.label(RichText::new(tf("commit.signing", &[&info.signing.format])).small());
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.checkbox(&mut cb.amend, t("commit.amend"));
        ui.checkbox(&mut cb.signoff, t("commit.signoff"));
        ui.checkbox(&mut cb.no_verify, t("commit.no_verify"));
    });
    ui.add(
        egui::TextEdit::singleline(&mut cb.coauthor)
            .hint_text(t("commit.coauthors_hint"))
            .desired_width(f32::INFINITY),
    );
    for w in &cb.warnings {
        ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {}", w.text()));
    }
    let can = (staged > 0 || cb.amend) && !cb.message.trim().is_empty();
    ui.horizontal(|ui| {
        ui.add_enabled_ui(can, |ui| {
            let label = if cb.amend {
                t("commit.amend_button")
            } else {
                t("commit.button")
            };
            if crisol::primary_button(ui, &tf(label, &[&staged]), false).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Commit {
                        message: with_coauthors(&cb.message, &cb.coauthor),
                        amend: cb.amend,
                        signoff: cb.signoff,
                        no_verify: cb.no_verify,
                    },
                ));
            }
        });
    });
}

pub(crate) fn sync_bar(ui: &mut Ui, v: &RepoView, id: ProjectId, pull: PullStrategy, cmds: &mut Vec<Cmd>) {
    let Some(s) = &v.status else { return };
    ui.horizontal_wrapped(|ui| {
        if crate::ui::style::icon_text_button(ui, "download", t("cmd.fetch")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::Fetch {
                    remote: None,
                    prune: true,
                },
            ));
        }
        if crate::ui::style::icon_text_button(ui, "arrow-down-to-line", &tf("sync.pull", &[&s.behind]))
            .clicked()
        {
            cmds.push(Cmd::Git(id, GitOp::Pull(pull)));
        }
        let publish = s.upstream.is_none() && s.branch.is_some();
        let label = if publish {
            t("sync.publish")
        } else {
            &tf("sync.push", &[&s.ahead])
        };
        if crate::ui::style::icon_text_button(
            ui,
            if publish {
                "cloud-upload"
            } else {
                "arrow-up-from-line"
            },
            label,
        )
        .clicked()
        {
            cmds.push(Cmd::Git(
                id,
                GitOp::Push {
                    remote: None,
                    branch: s.branch.clone(),
                    set_upstream: publish,
                    force_with_lease: false,
                    tags: false,
                },
            ));
        }
        crate::ui::style::icon_menu(ui, "ellipsis", t("sync.more"), |ui| {
            if ui.button(t("sync.force_with_lease")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Push {
                        remote: None,
                        branch: s.branch.clone(),
                        set_upstream: false,
                        force_with_lease: true,
                        tags: false,
                    },
                ));
                ui.close();
            }
            if ui.button(t("sync.push_tags")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Push {
                        remote: None,
                        branch: None,
                        set_upstream: false,
                        force_with_lease: false,
                        tags: true,
                    },
                ));
                ui.close();
            }
            for (k, st) in [
                ("pull.ff_only", PullStrategy::FastForwardOnly),
                ("pull.merge", PullStrategy::Merge),
                ("pull.rebase", PullStrategy::Rebase),
            ] {
                if ui.button(format!("{} ({})", t("cmd.pull"), t(k))).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::Pull(st)));
                    ui.close();
                }
            }
            if ui.button(t("cmd.stash")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::StashPush {
                        message: None,
                        include_untracked: true,
                        paths: Vec::new(),
                    },
                ));
                ui.close();
            }
            if ui.button(t("cmd.undo")).clicked() {
                cmds.push(Cmd::UndoLast(id));
                ui.close();
            }
        });
    });
}

pub(crate) fn changes_tab(app: &mut App, ui: &mut Ui, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let conventional = app.store.data.settings.conventional_commits;
    let signoff = app.store.data.settings.signoff;
    let pull = app.pull_strategy(id);
    let root = app.store.project(id).map(|p| p.path.clone()).unwrap_or_default();
    let v = app.view(id);
    sync_bar(ui, v, id, pull, cmds);
    let Some(s) = v.status.clone() else {
        ui.spinner();
        return;
    };
    if let Some(op) = s.operation {
        crisol::banner(
            ui,
            ui.visuals().warn_fg_color,
            &tf("changes.in_progress", &[&format!("{op:?}")]),
            |ui| {
                for (k, a) in [
                    ("seq.continue", SequencerAction::Continue),
                    ("seq.skip", SequencerAction::Skip),
                    ("seq.abort", SequencerAction::Abort),
                ] {
                    if ui.button(t(k)).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::Sequencer { op, action: a }));
                    }
                }
            },
        );
    }
    if !s.is_dirty() {
        ui.label(crate::ui::muted(ui, t("changes.clean")));
    }
    ui.horizontal(|ui| {
        ui.toggle_value(&mut v.tree_view, t("changes.tree"));
    });
    let half = ui.available_height() * 0.45;
    egui::ScrollArea::vertical()
        .id_salt(("changes", id))
        .max_height(half)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let conflicted: Vec<FileEntry> = s
                .entries
                .iter()
                .filter(|e| e.index == 'U' || e.worktree == 'U')
                .cloned()
                .collect();
            let staged: Vec<FileEntry> = s
                .entries
                .iter()
                .filter(|e| e.is_staged() && !conflicted.contains(e))
                .cloned()
                .collect();
            let unstaged: Vec<FileEntry> = s
                .entries
                .iter()
                .filter(|e| e.is_unstaged() && !conflicted.contains(e))
                .cloned()
                .collect();
            let untracked: Vec<FileEntry> = s
                .entries
                .iter()
                .filter(|e| e.kind == git_core::EntryKind::Untracked)
                .cloned()
                .collect();
            let mut lc = ListCtx {
                id,
                root: &root,
                cmds,
            };
            file_list(
                ui,
                v,
                &mut lc,
                t("changes.conflicts"),
                &conflicted,
                ListKind::Unstaged,
            );
            file_list(ui, v, &mut lc, t("changes.staged"), &staged, ListKind::Staged);
            file_list(
                ui,
                v,
                &mut lc,
                t("changes.unstaged"),
                &unstaged,
                ListKind::Unstaged,
            );
            file_list(
                ui,
                v,
                &mut lc,
                t("changes.untracked"),
                &untracked,
                ListKind::Untracked,
            );
        });
    commit_box(ui, v, id, conventional, signoff, cmds);
    ui.separator();
    egui::ScrollArea::both()
        .id_salt(("wt-diff", id))
        .auto_shrink(false)
        .show(ui, |ui| diff_panel(ui, v, id, cmds));
}
