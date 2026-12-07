//! Settings → Privacy → AI assistant.
use crisol::egui::{self, Ui};
use crisol::{settings_row, settings_section, settings_switch};
use repo_store::{AiProvider, AiSettings};

use crate::ai::transport::defaults;
use crate::i18n::t;

pub fn ai_settings(ui: &mut Ui, a: &mut AiSettings) {
    settings_section(ui, t("ai.title"), t("ai.settings_hint"));
    settings_switch(ui, t("ai.enable"), t("ai.enable_hint"), &mut a.enabled);
    if !a.enabled {
        return;
    }
    settings_row(ui, t("ai.provider"), "", |ui| {
        let name = |p: AiProvider| match p {
            AiProvider::Ollama => "Ollama (local)",
            AiProvider::OpenAiCompatible => "OpenAI-compatible server",
            AiProvider::Claude => "Claude API",
            AiProvider::Fake => "Fake",
        };
        let r = egui::ComboBox::from_id_salt("ai-provider")
            .selected_text(name(a.provider))
            .show_ui(ui, |ui| {
                for p in [
                    AiProvider::Ollama,
                    AiProvider::OpenAiCompatible,
                    AiProvider::Claude,
                ] {
                    ui.selectable_value(&mut a.provider, p, name(p));
                }
            });
        crate::ui::style::a11y_name(ui.ctx(), r.response.id, t("ai.provider"));
    });
    let (url, model) = defaults(a.provider);
    settings_row(ui, t("ai.base_url"), "", |ui| {
        let r = crisol::text_field(ui, &mut a.base_url, url, 240.0);
        crate::ui::style::a11y_name(ui.ctx(), r.id, t("ai.base_url"));
    });
    settings_row(ui, t("ai.model"), "", |ui| {
        let r = crisol::text_field(ui, &mut a.model, model, 240.0);
        crate::ui::style::a11y_name(ui.ctx(), r.id, t("ai.model"));
    });
    if a.provider != AiProvider::Ollama {
        settings_row(ui, t("ai.key_env"), t("ai.key_env_hint"), |ui| {
            let r = crisol::text_field(ui, &mut a.api_key_env, "ANTHROPIC_API_KEY", 240.0);
            crate::ui::style::a11y_name(ui.ctx(), r.id, t("ai.key_env"));
        });
    }
}
