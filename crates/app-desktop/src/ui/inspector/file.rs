//! History, blame and symbols of one file.
use super::*;

pub(crate) fn file_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    let now = crate::app::now_secs();
    crate::ui::style::button_row(ui, |ui| {
        ui.add(
            egui::TextEdit::singleline(&mut v.file_query)
                .hint_text(t("file.path_hint"))
                .desired_width(240.0),
        );
        let q = v.file_query.trim().to_owned();
        if ui.button(t("changes.history")).clicked() && !q.is_empty() {
            cmds.push(Cmd::LoadHistory(id, q.clone()));
        }
        if ui.button(t("changes.blame")).clicked() && !q.is_empty() {
            cmds.push(Cmd::LoadBlame(id, q.clone()));
        }
        if git_semantic::Lang::from_path(&q).is_some()
            && ui
                .button(t("sem.symbols"))
                .on_hover_text(t("sem.symbols_hint"))
                .clicked()
        {
            cmds.push(Cmd::LoadSymbols(id, q));
        }
    });
    egui::ScrollArea::both()
        .id_salt(("file", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            symbols_panel(ui, v, id, cmds);
            if let Some((f, h)) = &v.history {
                ui.label(RichText::new(tf("file.history_of", &[f])).strong());
                for c in h {
                    ui.horizontal(|ui| {
                        if ui.link(RichText::new(c.short()).monospace()).clicked() {
                            cmds.push(Cmd::SelectCommit(id, c.oid.clone()));
                        }
                        ui.label(&c.summary);
                        ui.label(crate::ui::muted(
                            ui,
                            format!(
                                "{} · {}",
                                c.author_name,
                                crate::ui::relative_time(c.author_time, now)
                            ),
                        ));
                    });
                }
                ui.separator();
            }
            if let Some((f, lines)) = &v.blame {
                ui.label(RichText::new(tf("file.blame_of", &[f])).strong());
                let mut prev = "";
                for l in lines {
                    ui.horizontal(|ui| {
                        let meta = if l.oid != prev {
                            format!("{} {:<12.12}", &l.oid[..l.oid.len().min(7)], l.author)
                        } else {
                            " ".repeat(20)
                        };
                        let r = ui.add(
                            egui::Label::new(RichText::new(meta).monospace().small().weak())
                                .sense(Sense::click()),
                        );
                        if r.clicked() {
                            cmds.push(Cmd::SelectCommit(id, l.oid.clone()));
                        }
                        r.on_hover_text(format!("{}\n{}", l.summary, crate::ui::date(l.author_time)));
                        ui.label(RichText::new(format!("{:>5} {}", l.line_no, l.content)).monospace());
                    });
                    prev = &l.oid;
                }
            }
        });
}
