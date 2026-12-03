//! Changes tab: sync bar, commit box and working-tree diff.
use super::*;

pub(crate) fn commit_box(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    conventional: bool,
    signoff_default: bool,
    ai: bool,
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
    // Ctrl/Cmd+Enter in the message commits (taken before the editor turns it into a newline).
    let msg_id = ui.make_persistent_id(("commit-message", id));
    let submit_key = ui.memory(|m| m.has_focus(msg_id))
        && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
    ui.add(
        egui::TextEdit::multiline(&mut cb.message)
            .id(msg_id)
            .hint_text(t("commit.message_hint"))
            .desired_rows(3)
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace),
    );
    if ai
        && staged > 0
        && ui
            .small_button(t("ai.draft_commit"))
            .on_hover_text(t("ai.draft_commit_hint"))
            .clicked()
    {
        cmds.push(Cmd::Ai(id, crate::ai::AiTask::CommitMessage));
    }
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
        // Co-authors live behind a disclosure arrow: rarely used, and the space goes to
        // the diff. A filled-in value is flagged so it is never sent unnoticed.
        let open = cb.show_coauthor;
        let icon = if open { "chevron-down" } else { "chevron-right" };
        let label = if !open && !cb.coauthor.trim().is_empty() {
            format!("{} •", t("commit.coauthors"))
        } else {
            t("commit.coauthors").to_owned()
        };
        let r =
            crate::ui::style::icon_text_button(ui, icon, &label).on_hover_text(t("commit.coauthors_hint"));
        if r.clicked() {
            cb.show_coauthor = !open;
        }
    });
    if cb.show_coauthor {
        ui.add(
            egui::TextEdit::singleline(&mut cb.coauthor)
                .hint_text(t("commit.coauthors_hint"))
                .desired_width(f32::INFINITY),
        );
    }
    for w in &cb.warnings {
        ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {}", w.text()));
    }
    // Nothing staged but there are changes: commit them all in one step (stage + commit).
    let pending = v.status.as_ref().map_or(0, |s| s.unstaged() + s.untracked());
    let all = staged == 0 && !cb.amend && pending > 0;
    let can = (staged > 0 || cb.amend || all) && !cb.message.trim().is_empty();
    ui.horizontal(|ui| {
        ui.add_enabled_ui(can, |ui| {
            let label = match (cb.amend, all, staged) {
                (true, ..) => tf("commit.amend_button", &[&staged]),
                (false, true, _) if pending == 1 => t("commit.button_all_one").to_owned(),
                (false, true, _) => tf("commit.button_all", &[&pending]),
                (false, false, 1) => t("commit.button_one").to_owned(),
                (false, false, n) => tf("commit.button", &[&n]),
            };
            let r = crisol::primary_button(ui, &label, false);
            let r = if all {
                r.on_hover_text(format!(
                    "{}\n{}",
                    t("commit.button_all_hint"),
                    t("commit.shortcut_hint")
                ))
            } else {
                r.on_hover_text(t("commit.shortcut_hint"))
            };
            if r.clicked() || (submit_key && can) {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Commit {
                        message: with_coauthors(&cb.message, &cb.coauthor),
                        amend: cb.amend,
                        signoff: cb.signoff,
                        no_verify: cb.no_verify,
                        all,
                    },
                ));
            }
        });
        if !can && cb.message.trim().is_empty() && (staged > 0 || pending > 0) {
            ui.label(crate::ui::muted(ui, t("commit.need_message")));
        }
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
            if crate::ui::read_only::git_button(ui, t("sync.force_with_lease")).clicked() {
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
            if crate::ui::read_only::git_button(ui, t("sync.push_tags")).clicked() {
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
                if crate::ui::read_only::git_button(ui, format!("{} ({})", t("cmd.pull"), t(k))).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::Pull(st)));
                    ui.close();
                }
            }
            if crate::ui::read_only::git_button(ui, t("cmd.stash")).clicked() {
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
            if crate::ui::read_only::git_button(ui, t("cmd.undo")).clicked() {
                cmds.push(Cmd::UndoLast(id));
                ui.close();
            }
        });
    });
}

pub(crate) fn changes_tab(app: &mut App, ui: &mut Ui, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let conventional = app.store.data.settings.conventional_commits;
    let signoff = app.store.data.settings.signoff;
    let ai = app.store.data.settings.ai.enabled;
    let pull = app.pull_strategy(id);
    let root = app.store.project(id).map(|p| p.path.clone()).unwrap_or_default();
    let v = app.view(id);
    crate::ui::read_only::git_scope(ui, |ui| sync_bar(ui, v, id, pull, cmds));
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
                    if crate::ui::read_only::git_button(ui, t(k)).clicked() {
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
    // Flatten the four sections into fixed-height rows and draw only the visible ones:
    // a working tree with thousands of changed files stays at frame budget.
    enum Row<'a> {
        Header(&'static str, &'a [FileEntry], ListKind),
        Dir(String),
        File(&'a FileEntry, ListKind),
    }
    let pick = |f: &dyn Fn(&FileEntry) -> bool| -> Vec<FileEntry> {
        s.entries.iter().filter(|e| f(e)).cloned().collect()
    };
    let is_conflict = |e: &FileEntry| e.index == 'U' || e.worktree == 'U';
    let conflicted = pick(&|e| is_conflict(e));
    let staged = pick(&|e| e.is_staged() && !is_conflict(e));
    let unstaged = pick(&|e| e.is_unstaged() && !is_conflict(e));
    let untracked = pick(&|e| e.kind == git_core::EntryKind::Untracked);
    let mut rows: Vec<Row> = Vec::new();
    for (title, list, kind) in [
        ("changes.conflicts", &conflicted, ListKind::Unstaged),
        ("changes.staged", &staged, ListKind::Staged),
        ("changes.unstaged", &unstaged, ListKind::Unstaged),
        ("changes.untracked", &untracked, ListKind::Untracked),
    ] {
        if list.is_empty() {
            continue;
        }
        rows.push(Row::Header(title, list, kind));
        let mut last_dir = None;
        for e in list.iter() {
            if v.tree_view {
                let dir = e.path.rsplit_once('/').map(|x| x.0).unwrap_or("").to_owned();
                if last_dir.as_ref() != Some(&dir) {
                    rows.push(Row::Dir(dir.clone()));
                    last_dir = Some(dir);
                }
            }
            rows.push(Row::File(e, kind));
        }
    }
    let row_h = ui.spacing().interact_size.y;
    // Resizable split: file list + commit box on top, the diff below. The ratio is the
    // session's right-column split (persisted when dragged).
    // Commit box height from the previous frame, so the list takes the rest and the top
    // pane never gets so short that the commit box is cut off.
    let box_id = egui::Id::NULL.with(("commit-box-h", id));
    let box_h: f32 = ui.data(|d| d.get_temp(box_id)).unwrap_or(150.0);
    let avail_h = ui.available_height().max(1.0);
    let min_top = ((box_h + row_h * 3.0 + 8.0) / avail_h).min(0.85);
    let stored = app.store.data.session.right_top_ratio;
    let mut ratio = stored.max(min_top);
    let before = ratio;
    let v = app.view(id);
    let cell = std::cell::RefCell::new((v, cmds));
    crate::ui::vsplit(
        ui,
        "changes-split",
        &mut ratio,
        |ui| {
            let (v, cmds) = &mut *cell.borrow_mut();
            let list_h = (ui.available_height() - box_h).max(row_h * 2.0);
            let mut lc = ListCtx {
                id,
                root: &root,
                cmds,
            };
            egui::ScrollArea::vertical()
                .id_salt(("changes", id))
                .max_height(list_h)
                .auto_shrink([false, true])
                .show_rows(ui, row_h, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        let size = egui::vec2(ui.available_width(), row_h);
                        ui.allocate_ui_with_layout(
                            size,
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_min_height(row_h);
                                match row {
                                    Row::Header(title, list, kind) => {
                                        section_header(ui, &mut lc, t(title), list, *kind)
                                    }
                                    Row::Dir(dir) => {
                                        let d = if dir.is_empty() {
                                            "./".to_owned()
                                        } else {
                                            format!("{dir}/")
                                        };
                                        ui.label(crate::ui::muted(ui, d));
                                    }
                                    Row::File(e, kind) => file_row(ui, v, &mut lc, e, *kind),
                                }
                            },
                        );
                    }
                });
            let top = ui.cursor().top();
            crate::ui::read_only::git_scope(ui, |ui| commit_box(ui, v, id, conventional, signoff, ai, cmds));
            let h = ui.cursor().top() - top;
            ui.data_mut(|d| d.insert_temp(box_id, h));
        },
        |ui| {
            let (v, cmds) = &mut *cell.borrow_mut();
            egui::ScrollArea::both()
                .id_salt(("wt-diff", id))
                .auto_shrink(false)
                .show(ui, |ui| diff_panel(ui, v, id, cmds));
        },
    );
    if (ratio - before).abs() > 0.001 {
        app.store.data.session.right_top_ratio = ratio.max(min_top);
        app.store.mark_dirty();
    }
}
