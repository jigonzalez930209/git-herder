//! Commit tab: metadata, signature, changed files and diff.
use super::*;

// ------------------------------------------------------------------ commit tab

pub(crate) fn commit_tab(app: &mut App, ui: &mut Ui, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let now = crate::app::now_secs();
    let ai = app.store.data.settings.ai.enabled;
    let v = app.view(id);
    if v.selected.as_deref().is_none_or(|s| s == WORKTREE_ROW) {
        ui.label(crate::ui::muted(ui, t("commit.select_hint")));
        return;
    }
    egui::ScrollArea::both()
        .id_salt(("commit", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            if let Some(cmp) = v.compare.clone() {
                ui.label(
                    RichText::new(tf(
                        "commit.comparing",
                        &[
                            &&cmp[..cmp.len().min(7)],
                            &v.selected.as_deref().map(|s| &s[..s.len().min(7)]).unwrap_or(""),
                        ],
                    ))
                    .strong(),
                );
            } else if let Some(d) = v.details.clone() {
                egui::Grid::new(("meta", id))
                    .num_columns(2)
                    .spacing([8.0, 2.0])
                    .show(ui, |ui| {
                        ui.label(crate::ui::muted(ui, t("commit.hash")));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&d.oid).monospace());
                            if crate::ui::style::icon_button(ui, "copy", t("graph.copy_hash")) {
                                cmds.push(Cmd::CopyText(d.oid.clone()));
                            }
                        });
                        ui.end_row();
                        ui.label(crate::ui::muted(ui, t("commit.author")));
                        ui.add(
                            egui::Label::new(format!(
                                "{} <{}> · {} ({})",
                                d.author_name,
                                d.author_email,
                                crate::ui::date(d.author_time),
                                crate::ui::relative_time(d.author_time, now)
                            ))
                            .wrap(),
                        );
                        ui.end_row();
                        if d.committer_email != d.author_email || d.committer_time != d.author_time {
                            ui.label(crate::ui::muted(ui, t("commit.committer")));
                            ui.add(
                                egui::Label::new(format!(
                                    "{} <{}> · {}",
                                    d.committer_name,
                                    d.committer_email,
                                    crate::ui::date(d.committer_time)
                                ))
                                .wrap(),
                            );
                            ui.end_row();
                        }
                        ui.label(crate::ui::muted(ui, t("commit.parents")));
                        ui.horizontal(|ui| {
                            for p in &d.parents {
                                if ui.link(RichText::new(&p[..p.len().min(7)]).monospace()).clicked() {
                                    cmds.push(Cmd::SelectCommit(id, p.clone()));
                                    v.scroll_to_row = v.row_of(p);
                                }
                            }
                        });
                        ui.end_row();
                        ui.label(crate::ui::muted(ui, t("commit.signature")));
                        let (txt, c) = match d.signature {
                            SignatureStatus::None => {
                                (t("sig.none").to_owned(), ui.visuals().weak_text_color())
                            }
                            SignatureStatus::Good => {
                                (tf("sig.good", &[&d.signer.clone().unwrap_or_default()]), ADD)
                            }
                            SignatureStatus::Bad => (t("sig.bad").to_owned(), DEL),
                            other => (format!("{other:?}"), ui.visuals().warn_fg_color),
                        };
                        ui.colored_label(c, txt);
                        ui.end_row();
                        if !d.contained_in.is_empty() {
                            ui.label(crate::ui::muted(ui, t("commit.branches")));
                            ui.label(d.contained_in.join(", "));
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.label(RichText::new(&d.message).monospace());
                ui.separator();
                note_section(ui, v, id, &d, cmds);
                crate::ui::plugin_lines(ui, cmds);
                semantic_summary(ui, v);
            } else {
                ui.spinner();
            }
            if tree_panel(ui, v, id, cmds) {
                return;
            }
            if ai
                && let Some(sel) = v.selected.clone()
                && ui
                    .button(t("ai.explain_commit"))
                    .on_hover_text(t("ai.sends_hint"))
                    .clicked()
            {
                cmds.push(Cmd::Ai(id, crate::ai::AiTask::ExplainCommit(sel)));
            }
            if let Some(sel) = v.selected.clone()
                && ui
                    .button(t("tree.browse"))
                    .on_hover_text(t("tree.browse_hint"))
                    .clicked()
            {
                cmds.push(Cmd::BrowseTree(id, sel, String::new()));
            }
            let files = v.details_files.clone();
            ui.label(RichText::new(crate::i18n::tn("commit.files", files.len(), &[&files.len()])).strong());
            for f in &files {
                let (add, del) =
                    f.hunks
                        .iter()
                        .flat_map(|h| &h.lines)
                        .fold((0, 0), |(a, d), l| match l.kind {
                            LineKind::Added => (a + 1, d),
                            LineKind::Removed => (a, d + 1),
                            _ => (a, d),
                        });
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(
                            format!("{:?}", f.status)
                                .chars()
                                .next()
                                .unwrap_or('M')
                                .to_string(),
                        )
                        .monospace(),
                    );
                    let r = ui.selectable_label(
                        v.selected_file.as_ref().is_some_and(|(_, p)| p == f.path()),
                        RichText::new(f.path()).monospace(),
                    );
                    if r.clicked()
                        && let Some((k, _)) = &v.diff
                    {
                        v.selected_file = Some((k.clone(), f.path().to_owned()));
                    }
                    r.context_menu(|ui| {
                        if ui.button(t("changes.history")).clicked() {
                            cmds.push(Cmd::LoadHistory(id, f.path().to_owned()));
                            ui.close();
                        }
                        if ui.button(t("changes.blame")).clicked() {
                            cmds.push(Cmd::LoadBlame(id, f.path().to_owned()));
                            ui.close();
                        }
                    });
                    ui.label(RichText::new(format!("+{add}")).small().color(ADD));
                    ui.label(RichText::new(format!("−{del}")).small().color(DEL));
                });
            }
            if v.selected_file.is_some()
                && crate::ui::style::small_button(ui, t("commit.all_files")).clicked()
            {
                v.selected_file = None;
            }
            ui.separator();
            diff_panel(ui, v, id, cmds);
        });
}
