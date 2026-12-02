//! AI assistant windows: the per-repository consent question and an explanation.
use crisol::egui::{self, RichText};

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

pub(crate) fn ai_windows(app: &App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    if let Some((id, _)) = &app.ai.pending_consent {
        let name = app.store.project(*id).map(|p| p.name.clone()).unwrap_or_default();
        let provider = format!("{:?}", app.store.data.settings.ai.provider);
        let prompt = crisol::ConfirmPrompt {
            title: t("ai.consent_title"),
            message: &tf("ai.consent", &[&name, &provider]),
            confirm: t("ai.consent_allow"),
            cancel: t("common.cancel"),
            danger: false,
        };
        match crisol::show_confirm_prompt(ctx, &prompt) {
            Some(crisol::PromptAction::Submit) => cmds.push(Cmd::AiConsent(true)),
            Some(crisol::PromptAction::Cancel) => cmds.push(Cmd::AiConsent(false)),
            _ => {}
        }
    }
    if let Some((title, text)) = &app.ai.explanation {
        let mut open = true;
        egui::Window::new(title.as_str())
            .id(egui::Id::unique("ai-explanation"))
            .collapsible(false)
            .default_width(520.0)
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label(crate::ui::muted(ui, t("ai.generated")));
                egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                    ui.label(RichText::new(text));
                });
                if ui.button(t("graph.copy")).clicked() {
                    cmds.push(Cmd::CopyText(text.clone()));
                }
            });
        if !open {
            cmds.push(Cmd::CloseExplanation);
        }
    }
}
