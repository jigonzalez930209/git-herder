//! Conflict Radar view: which branches the current branch would conflict with (who,
//! which files, which lines), the files many branches edit at once, the suggested
//! integration order, and a rebase rehearsal.
use super::*;

pub(crate) fn radar_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    if v.radar.is_none() && !v.radar_loading && !v.radar_tried {
        v.radar_tried = true;
        cmds.push(Cmd::LoadRadar(id));
    }
    ui.horizontal(|ui| {
        crate::ui::style::section(ui, t("radar.title"));
        if crate::ui::style::icon_button(ui, "refresh-cw", t("radar.refresh")) {
            cmds.push(Cmd::LoadRadar(id));
        }
        if v.radar_loading {
            ui.spinner();
        }
    });
    ui.label(crate::ui::muted(ui, t("radar.hint")));
    let r = match &v.radar {
        None => return,
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        Some(Ok(r)) => r.clone(),
    };
    if r.unsupported {
        ui.colored_label(ui.visuals().warn_fg_color, t("radar.unsupported"));
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt(("radar", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            if r.hits.is_empty() {
                ui.label(RichText::new(tf("radar.all_clear", &[&r.checked])).color(ADD));
            }
            for h in &r.hits {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tf("radar.conflict_with", &[&h.target]))
                            .color(DEL)
                            .strong(),
                    );
                    if !h.author.is_empty() {
                        ui.label(crate::ui::muted(ui, tf("radar.by", &[&h.author])));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("radar.rehearse"))
                        .on_hover_text(t("radar.rehearse_hint"))
                        .clicked()
                    {
                        cmds.push(Cmd::Rehearse(id, h.target.clone()));
                    }
                });
                for f in &h.conflicts {
                    let lines: Vec<String> = f.ranges.iter().map(|(a, b)| format!("{a}–{b}")).collect();
                    let where_ = if lines.is_empty() {
                        t("radar.whole_file").to_owned()
                    } else {
                        tf("radar.lines", &[&lines.join(", ")])
                    };
                    ui.label(RichText::new(format!("    {}  {where_}", f.path)).monospace());
                }
            }
            if !r.clean.is_empty() {
                ui.separator();
                ui.label(RichText::new(t("radar.order")).strong());
                for (i, b) in r.clean.iter().chain(r.hits.iter().map(|h| &h.target)).enumerate() {
                    ui.label(format!("{}. {b}", i + 1));
                }
            }
            if !r.hot.is_empty() {
                ui.separator();
                ui.label(RichText::new(t("radar.hot")).strong());
                let max = r.hot.first().map_or(1, |h| h.1).max(1);
                for (path, n) in &r.hot {
                    ui.horizontal(|ui| {
                        // Bar + number: the count is never shown by colour alone.
                        let w = 80.0 * *n as f32 / max as f32;
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(80.0, 10.0), Sense::hover());
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(rect.min, egui::vec2(w, rect.height())),
                            2.0,
                            ui.visuals().warn_fg_color,
                        );
                        ui.label(RichText::new(path).monospace());
                        ui.label(crate::ui::muted(ui, tf("radar.branches", &[n])));
                    });
                }
            }
            if let Some((onto, res)) = &v.rehearsal {
                ui.separator();
                ui.label(RichText::new(tf("radar.rehearsal_title", &[onto])).strong());
                match res {
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                    Ok((total, None)) => {
                        ui.label(RichText::new(tf("radar.rehearsal_ok", &[total])).color(ADD));
                    }
                    Ok((_, Some(s))) => {
                        ui.label(
                            RichText::new(tf(
                                "radar.rehearsal_stop",
                                &[&s.step, &s.total, &&s.commit[..s.commit.len().min(7)], &s.summary],
                            ))
                            .color(DEL),
                        );
                        for f in &s.conflicts {
                            ui.label(RichText::new(format!("    {}", f.path)).monospace());
                        }
                    }
                }
            }
        });
}
