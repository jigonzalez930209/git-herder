//! Per-repository settings: auto-fetch, analytics, pull strategy, trust, and the rules
//! for its protected branches. Changes apply at once.
use crisol::egui::{self, RichText};
use repo_store::PullPreference;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

pub(crate) fn repo_settings(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some(id) = app.repo_settings else { return };
    let protected = app.store.data.settings.protected_branches.join(", ");
    let Some(p) = app.store.project_mut(id) else {
        app.repo_settings = None;
        return;
    };
    let before = p.overrides.clone();
    let mut open = true;
    super::centered(ctx, tf("repo_settings.title", &[&p.name]))
        .id(egui::Id::unique("repo-settings"))
        .collapsible(false)
        .default_width(460.0)
        .open(&mut open)
        .show(ctx, |ui| {
            let o = &mut p.overrides;
            let mut auto = o.auto_fetch.unwrap_or(true);
            if ui.checkbox(&mut auto, t("repo_settings.auto_fetch")).changed() {
                o.auto_fetch = Some(auto);
            }
            ui.checkbox(&mut o.analytics_excluded, t("repo_settings.no_analytics"));
            ui.horizontal(|ui| {
                ui.label(t("settings.default_pull"));
                let label = |x: Option<PullPreference>| match x {
                    None => t("repo_settings.inherit").to_owned(),
                    Some(PullPreference::Configured) => t("pull.configured").to_owned(),
                    Some(PullPreference::Merge) => t("pull.merge").to_owned(),
                    Some(PullPreference::Rebase) => t("pull.rebase").to_owned(),
                    Some(PullPreference::FastForwardOnly) => t("pull.ff_only").to_owned(),
                };
                let combo = egui::ComboBox::from_id_salt("repo-pull")
                    .selected_text(label(o.pull))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut o.pull, None, label(None));
                        for v in [
                            PullPreference::Configured,
                            PullPreference::Merge,
                            PullPreference::Rebase,
                            PullPreference::FastForwardOnly,
                        ] {
                            ui.selectable_value(&mut o.pull, Some(v), label(Some(v)));
                        }
                    });
                crate::ui::style::a11y_name(ui.ctx(), combo.response.id, t("settings.default_pull"));
            });
            if !o.trusted
                && ui
                    .button(t("forge.trust"))
                    .on_hover_text(t("repo_settings.trust_hint"))
                    .clicked()
            {
                cmds.push(Cmd::TrustRepo(id));
            }
            ui.separator();
            ui.label(RichText::new(tf("repo_settings.policy", &[&protected])).strong());
            ui.checkbox(&mut o.policy.no_force_push, t("repo_settings.no_force_push"));
            ui.checkbox(&mut o.policy.require_signed, t("repo_settings.require_signed"));
            ui.checkbox(
                &mut o.policy.require_conventional,
                t("repo_settings.require_conventional"),
            );
        });
    if p.overrides != before {
        app.store.mark_dirty();
    }
    if !open {
        app.repo_settings = None;
    }
}
