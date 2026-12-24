//! Tools tab: interactive rebase plan, bisect assistant, risky config.
use super::*;

pub(crate) fn tools_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    egui::ScrollArea::vertical()
        .id_salt(("tools", id))
        .auto_shrink(false)
        .show(ui, |ui| tools_body(ui, v, id, cmds));
}

fn action_key(a: RebaseAction) -> &'static str {
    match a {
        RebaseAction::Pick => "rebase.do_pick",
        RebaseAction::Reword => "rebase.do_reword",
        RebaseAction::Edit => "rebase.do_edit",
        RebaseAction::Squash => "rebase.do_squash",
        RebaseAction::Fixup => "rebase.do_fixup",
        RebaseAction::Drop => "rebase.do_drop",
    }
}

fn tools_body(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    // Interactive rebase plan editor.
    if let Some((base, plan)) = &mut v.rebase_plan {
        ui.label(RichText::new(tf("rebase.title", &[&&base[..base.len().min(7)]])).strong());
        let mut swap: Option<(usize, usize)> = None;
        let n = plan.len();
        for (i, item) in plan.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let action = egui::ComboBox::from_id_salt(("rb", i))
                    .selected_text(t(action_key(item.action)))
                    .width(110.0)
                    .show_ui(ui, |ui| {
                        for a in [
                            RebaseAction::Pick,
                            RebaseAction::Reword,
                            RebaseAction::Edit,
                            RebaseAction::Squash,
                            RebaseAction::Fixup,
                            RebaseAction::Drop,
                        ] {
                            ui.selectable_value(&mut item.action, a, t(action_key(a)));
                        }
                    });
                let name = tf("rebase.action_for", &[&item.summary]);
                crate::ui::style::a11y_name(ui.ctx(), action.response.id, &name);
                let up = ui.add_enabled(i > 0, crate::ui::style::SmallButton(egui::Button::new("⬆")));
                crate::ui::style::a11y_name(ui.ctx(), up.id, t("rebase.move_up"));
                if up.on_hover_text(t("rebase.move_up")).clicked() {
                    swap = Some((i, i - 1));
                }
                let down = ui.add_enabled(i + 1 < n, crate::ui::style::SmallButton(egui::Button::new("⬇")));
                crate::ui::style::a11y_name(ui.ctx(), down.id, t("rebase.move_down"));
                if down.on_hover_text(t("rebase.move_down")).clicked() {
                    swap = Some((i, i + 1));
                }
                ui.label(RichText::new(&item.oid[..item.oid.len().min(7)]).monospace());
                let mut s = RichText::new(&item.summary);
                if item.action == RebaseAction::Drop {
                    s = s.strikethrough();
                }
                ui.add(egui::Label::new(s).truncate())
                    .on_hover_text(&item.summary);
            });
            if item.action == RebaseAction::Reword {
                let message = item.message.get_or_insert_with(|| item.summary.clone());
                let r = ui.add(
                    egui::TextEdit::multiline(message)
                        .desired_rows(2)
                        .desired_width(ui.available_width() - 10.0)
                        .font(egui::TextStyle::Monospace),
                );
                crate::ui::style::a11y_name(ui.ctx(), r.id, t("rebase.new_message"));
            }
        }
        if let Some((a, b)) = swap {
            plan.swap(a, b);
        }
        let mut close = false;
        ui.horizontal(|ui| {
            if crate::ui::read_only::git_scope(ui, |ui| crisol::primary_button(ui, t("rebase.start"), false))
                .clicked()
            {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::RebaseInteractive {
                        base: base.clone(),
                        todo: plan.clone(),
                    },
                ));
                close = true;
            }
            if ui.button(t("common.cancel")).clicked() {
                close = true;
            }
        });
        if close {
            v.rebase_plan = None;
        }
        ui.separator();
    }
    // Bisect assistant.
    crate::ui::style::section(ui, t("bisect.title"));
    let bisecting = v.status.as_ref().and_then(|s| s.operation) == Some(git_core::InProgressOp::Bisect);
    if bisecting {
        if let Some(info) = &v.info {
            for (k, val) in &info.bisect_refs {
                ui.label(
                    RichText::new(format!("{k}: {}", &val[..val.len().min(7)]))
                        .monospace()
                        .small(),
                );
            }
        }
        crate::ui::style::button_row(ui, |ui| {
            for (k, m) in [
                ("bisect.good", BisectMark::Good),
                ("bisect.bad", BisectMark::Bad),
                ("bisect.skip", BisectMark::Skip),
            ] {
                if crate::ui::read_only::git_button(ui, t(k)).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::BisectMark(m)));
                }
            }
            if crate::ui::read_only::git_button(ui, t("bisect.reset")).clicked() {
                cmds.push(Cmd::Git(id, GitOp::BisectReset));
            }
        });
    } else {
        crate::ui::style::button_row(ui, |ui| {
            ui.label(t("bisect.bad_rev"));
            ui.add(
                egui::TextEdit::singleline(&mut v.bisect_bad)
                    .hint_text("HEAD")
                    .desired_width(90.0),
            );
            ui.label(t("bisect.good_rev"));
            ui.add(egui::TextEdit::singleline(&mut v.bisect_good).desired_width(90.0));
            if ui
                .add_enabled(
                    !v.bisect_good.trim().is_empty() && !crate::ui::read_only::active(),
                    egui::Button::new(t("bisect.start")),
                )
                .clicked()
            {
                let bad = if v.bisect_bad.trim().is_empty() {
                    "HEAD".to_owned()
                } else {
                    v.bisect_bad.trim().to_owned()
                };
                cmds.push(Cmd::Git(
                    id,
                    GitOp::BisectStart {
                        bad,
                        good: v.bisect_good.trim().to_owned(),
                    },
                ));
            }
        });
        if let Some(sel) = v.selected.clone().filter(|s| s != WORKTREE_ROW) {
            crate::ui::style::button_row(ui, |ui| {
                if crate::ui::style::small_button(ui, t("bisect.use_selected_good")).clicked() {
                    v.bisect_good = sel.clone();
                }
                if crate::ui::style::small_button(ui, t("bisect.use_selected_bad")).clicked() {
                    v.bisect_bad = sel;
                }
            });
        }
    }
    // Risky configuration of untrusted repositories.
    if let Some(info) = &v.info
        && !info.risky_config.is_empty()
    {
        ui.separator();
        ui.label(
            RichText::new(t("tools.risky_config"))
                .strong()
                .color(ui.visuals().warn_fg_color),
        );
        for (k, val) in &info.risky_config {
            ui.label(RichText::new(format!("{k} = {val}")).monospace().small());
        }
    }
}
