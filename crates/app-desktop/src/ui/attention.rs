//! Dashboard section "Needs attention": one line per finding, most urgent first, each
//! with the button that resolves it (see `app::attention`).
use crisol::egui::{self, RichText, Ui};

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

pub fn section(app: &App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    let board = app.attention_board();
    let n: usize = board.iter().map(|(_, a)| a.len()).sum();
    let title = if n == 0 {
        t("attention.none").to_owned()
    } else {
        tf("attention.title", &[&n, &board.len()])
    };
    egui::CollapsingHeader::new(RichText::new(title).strong())
        .id_salt("attention")
        .default_open(n > 0)
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("attention-list")
                .max_height(220.0)
                .show(ui, |ui| {
                    for (id, items) in &board {
                        let Some(p) = app.store.project(*id) else { continue };
                        for a in items {
                            ui.horizontal(|ui| {
                                crate::ui::pill(ui, " ", crate::ui::rgb(p.color));
                                ui.label(RichText::new(&p.name).strong());
                                let text = RichText::new(a.text());
                                // Urgent: warning colour and a "!" (colour is never the only signal).
                                if a.urgent() {
                                    ui.label(text.color(ui.visuals().warn_fg_color).strong())
                                        .on_hover_text(t("attention.urgent"));
                                } else {
                                    ui.label(text);
                                }
                                let (label, fix) = a.fix(*id);
                                if crate::ui::style::small_button(ui, label).clicked() {
                                    cmds.extend(fix);
                                }
                            });
                        }
                    }
                });
        });
}
