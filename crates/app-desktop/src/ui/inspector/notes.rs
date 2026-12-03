//! Git notes (Commit view) and range diff (Tools view).
use super::*;
use git_core::repo::{CommitDetails, RangeDiffEntry, RangeDiffKind};

/// The note of the commit: shown, edited, saved or removed (`git notes`).
pub(crate) fn note_section(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    d: &CommitDetails,
    cmds: &mut Vec<Cmd>,
) {
    let editing = v.note_edit.as_ref().is_some_and(|(oid, _)| *oid == d.oid);
    if editing {
        ui.label(RichText::new(t("note.title")).strong());
        let mut save = None;
        let mut cancel = false;
        if let Some((_, text)) = v.note_edit.as_mut() {
            let edit = ui.add(
                egui::TextEdit::multiline(text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .font(egui::TextStyle::Monospace),
            );
            crate::ui::style::a11y_name(ui.ctx(), edit.id, t("note.title"));
            ui.horizontal(|ui| {
                let empty = text.trim().is_empty();
                if crisol::primary_button(ui, t("note.save"), empty).clicked() && !empty {
                    save = Some(text.clone());
                }
                if ui.button(t("common.cancel")).clicked() {
                    cancel = true;
                }
            });
        }
        if let Some(text) = save {
            cmds.push(Cmd::Git(
                id,
                GitOp::SetNote {
                    rev: d.oid.clone(),
                    text,
                },
            ));
        }
        if cancel {
            v.note_edit = None;
        }
        ui.separator();
        return;
    }
    match &d.note {
        Some(note) => {
            ui.horizontal(|ui| {
                ui.label(RichText::new(t("note.title")).strong());
                if ui.small_button(t("note.edit")).clicked() {
                    v.note_edit = Some((d.oid.clone(), note.clone()));
                }
                if crate::ui::read_only::git_small_button(ui, t("note.remove")).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::RemoveNote(d.oid.clone())));
                }
            });
            ui.label(RichText::new(note).monospace());
            ui.separator();
        }
        None => {
            if ui
                .small_button(t("note.add"))
                .on_hover_text(t("note.add_hint"))
                .clicked()
            {
                v.note_edit = Some((d.oid.clone(), String::new()));
            }
        }
    }
}

fn kind_label(ui: &Ui, k: RangeDiffKind) -> RichText {
    // Words and a symbol, not only colour.
    let (sym, key, color) = match k {
        RangeDiffKind::Same => ("=", "rangediff.same", ui.visuals().weak_text_color()),
        RangeDiffKind::Changed => ("!", "rangediff.changed", ui.visuals().warn_fg_color),
        RangeDiffKind::Added => (">", "rangediff.added", ADD),
        RangeDiffKind::Removed => ("<", "rangediff.removed", DEL),
    };
    RichText::new(format!("{sym} {}", t(key)))
        .color(color)
        .monospace()
}

fn side_text(s: &Option<(usize, String)>) -> String {
    match s {
        Some((n, oid)) => format!("{n:>2}: {oid}"),
        None => " -: -------".to_owned(),
    }
}

fn entry_row(ui: &mut Ui, e: &RangeDiffEntry, i: usize, id: ProjectId) {
    let head = |ui: &mut Ui| {
        ui.label(RichText::new(side_text(&e.old)).monospace().small());
        ui.label(kind_label(ui, e.kind));
        ui.label(RichText::new(side_text(&e.new)).monospace().small());
        ui.label(&e.subject);
    };
    if e.diff.is_empty() {
        ui.horizontal_wrapped(head);
        return;
    }
    egui::CollapsingHeader::new(RichText::new(format!(
        "{}  {}  {}",
        side_text(&e.old),
        match e.kind {
            RangeDiffKind::Changed => "!",
            _ => "·",
        },
        e.subject
    )))
    .id_salt(("range-diff-entry", id, i))
    .show(ui, |ui| {
        ui.horizontal_wrapped(head);
        for l in &e.diff {
            let c = if l.starts_with('-') {
                DEL
            } else if l.starts_with('+') {
                ADD
            } else {
                ui.visuals().text_color()
            };
            ui.label(RichText::new(l).monospace().color(c));
        }
    });
}

/// Range diff: two versions of a series of commits, side by side.
pub(crate) fn range_diff_section(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    egui::CollapsingHeader::new(RichText::new(t("rangediff.title")).strong())
        .id_salt(("range-diff", id))
        .show(ui, |ui| {
            ui.label(crate::ui::muted(ui, t("rangediff.hint")));
            let (old, new) = &mut v.range_inputs;
            egui::Grid::new(("range-inputs", id))
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label(t("rangediff.old"));
                    let r = ui.add(egui::TextEdit::singleline(old).hint_text("main..topic@{1}"));
                    crate::ui::style::a11y_name(ui.ctx(), r.id, t("rangediff.old"));
                    ui.end_row();
                    ui.label(t("rangediff.new"));
                    let r = ui.add(egui::TextEdit::singleline(new).hint_text("main..topic"));
                    crate::ui::style::a11y_name(ui.ctx(), r.id, t("rangediff.new"));
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                let ranges: Vec<String> = [old.trim(), new.trim()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                if ui
                    .add_enabled(!ranges.is_empty(), egui::Button::new(t("rangediff.compare")))
                    .clicked()
                {
                    cmds.push(Cmd::LoadRangeDiff(id, ranges));
                }
                if ui
                    .button(t("rangediff.upstream"))
                    .on_hover_text(t("rangediff.upstream_hint"))
                    .clicked()
                {
                    *old = "@{u}...HEAD".to_owned();
                    new.clear();
                    cmds.push(Cmd::LoadRangeDiff(id, vec!["@{u}...HEAD".to_owned()]));
                }
                if v.range_diff_loading {
                    ui.spinner();
                }
            });
            match &v.range_diff {
                None => {}
                Some(Err(e)) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                Some(Ok(entries)) if entries.is_empty() => {
                    ui.label(crate::ui::muted(ui, t("rangediff.empty")));
                }
                Some(Ok(entries)) => {
                    let n = |k| entries.iter().filter(|e| e.kind == k).count();
                    ui.label(tf(
                        "rangediff.summary",
                        &[
                            &n(RangeDiffKind::Same),
                            &n(RangeDiffKind::Changed),
                            &n(RangeDiffKind::Added),
                            &n(RangeDiffKind::Removed),
                        ],
                    ));
                    egui::ScrollArea::vertical()
                        .id_salt(("range-diff-list", id))
                        .max_height(360.0)
                        .show(ui, |ui| {
                            for (i, e) in entries.iter().enumerate() {
                                entry_row(ui, e, i, id);
                            }
                        });
                }
            }
        });
}
