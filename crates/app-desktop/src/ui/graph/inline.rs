//! Details unfolded under the selected commit (as in Git Graph): metadata and message on
//! the left, changed files on the right. The inspector shows the same commit in full.
use super::*;
use git_core::diff::LineKind;

pub(super) fn panel(
    ui: &mut Ui,
    rect: egui::Rect,
    v: &mut RepoView,
    id: ProjectId,
    oid: &str,
    now: i64,
    cmds: &mut Vec<Cmd>,
) {
    let fill = ui.visuals().faint_bg_color;
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter()
        .rect(rect, 4.0, fill, stroke, egui::StrokeKind::Inside);
    let inner = rect.shrink(8.0);
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        let Some(d) = v.details.clone().filter(|d| d.oid == oid) else {
            ui.spinner();
            return;
        };
        let close = egui::Rect::from_min_size(
            egui::pos2(inner.right() - 18.0, inner.top()),
            egui::vec2(18.0, 18.0),
        );
        if ui
            .put(close, egui::Button::new("×").frame(false))
            .on_hover_text(t("common.close"))
            .clicked()
        {
            v.inline_open = false;
        }
        let w = inner.width() - 24.0;
        let (left_w, right_w) = if w > 400.0 {
            (w * 0.55, w * 0.45 - 12.0)
        } else {
            (w, 0.0)
        };
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, inner.height()),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(left_w);
                    egui::ScrollArea::vertical()
                        .id_salt(("inline-meta", id))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&d.oid[..d.oid.len().min(10)]).monospace().strong());
                                if crate::ui::style::icon_button(ui, "copy", t("graph.copy_hash")) {
                                    cmds.push(Cmd::CopyText(d.oid.clone()));
                                }
                                ui.label(crate::ui::muted(ui, "·"));
                                for p in &d.parents {
                                    if ui.link(RichText::new(&p[..p.len().min(7)]).monospace()).clicked() {
                                        cmds.push(Cmd::SelectCommit(id, p.clone()));
                                        v.scroll_to_row = v.row_of(p);
                                    }
                                }
                            });
                            ui.label(format!(
                                "{} <{}> · {} ({})",
                                d.author_name,
                                d.author_email,
                                crate::ui::date(d.author_time),
                                crate::ui::relative_time(d.author_time, now)
                            ));
                            if !d.contained_in.is_empty() {
                                ui.label(crate::ui::muted(ui, d.contained_in.join(", ")));
                            }
                            ui.separator();
                            ui.label(RichText::new(d.message.trim_end()).monospace());
                        });
                },
            );
            if right_w > 0.0 {
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, inner.height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(right_w);
                        files(ui, v, id)
                    },
                );
            }
        });
    });
}

fn files(ui: &mut Ui, v: &mut RepoView, id: ProjectId) {
    use crate::ui::inspector::{ADD, DEL};
    let files = v.details_files.clone();
    ui.label(RichText::new(crate::i18n::tn("commit.files", files.len(), &[&files.len()])).strong());
    egui::ScrollArea::vertical()
        .id_salt(("inline-files", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
                    let on = v.selected_file.as_ref().is_some_and(|(_, p)| p == f.path());
                    // Opens the file's diff in the inspector.
                    if ui
                        .selectable_label(on, RichText::new(f.path()).monospace())
                        .clicked()
                        && let Some((k, _)) = &v.diff
                    {
                        v.selected_file = Some((k.clone(), f.path().to_owned()));
                    }
                    ui.label(RichText::new(format!("+{add}")).small().color(ADD));
                    ui.label(RichText::new(format!("−{del}")).small().color(DEL));
                });
                // Preview of the selected file's changes, right here.
                if v.selected_file.as_ref().is_some_and(|(_, p)| p == f.path()) {
                    preview(ui, f);
                }
            }
        });
}

/// First changed lines of a file (the full diff is in the inspector).
fn preview(ui: &mut Ui, f: &git_core::diff::FileDiff) {
    use crate::ui::inspector::{ADD, DEL};
    const MAX: usize = 12;
    let lines: Vec<_> = f
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter(|l| matches!(l.kind, LineKind::Added | LineKind::Removed))
        .collect();
    let r = egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(6, 2))
        .fill(ui.visuals().extreme_bg_color)
        .show(ui, |ui| {
            for l in lines.iter().take(MAX) {
                let (sign, color) = match l.kind {
                    LineKind::Added => ("+", ADD),
                    _ => ("−", DEL),
                };
                let text = format!("{sign} {}", l.content.trim_end());
                ui.add(egui::Label::new(RichText::new(text).monospace().small().color(color)).truncate());
            }
            if lines.len() > MAX {
                ui.label(crate::ui::muted(
                    ui,
                    crate::i18n::tf("graph.preview_more", &[&(lines.len() - MAX)]),
                ));
            }
        });
    crate::ui::probe::record(ui.ctx(), "inline-preview", f.path(), r.response.rect);
}
