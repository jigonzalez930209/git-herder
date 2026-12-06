//! Pull requests view: the repository's open pull / merge requests from its forge CLI
//! (gh, glab or tea, with the user's own login), their CI and review state, checkout and
//! open in the browser, and "Create pull request" for the current branch.
use super::*;
use crate::forge::{CiState, PrState};

pub(crate) fn ci_color(ui: &Ui, s: CiState) -> Color32 {
    match s {
        CiState::Success => ADD,
        CiState::Failure => DEL,
        CiState::Running => ui.visuals().warn_fg_color,
    }
}

pub(crate) fn pulls_tab(ui: &mut Ui, v: &mut RepoView, id: ProjectId, ai: bool, cmds: &mut Vec<Cmd>) {
    let branch = v.status.as_ref().and_then(|s| s.branch.clone());
    let Some(f) = v.forge.clone() else {
        if v.forge_loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t("forge.loading"));
            });
        } else {
            ui.label(crate::ui::muted(ui, t("forge.no_forge")));
            ui.horizontal(|ui| {
                if ui.button(t("cmd.refresh")).clicked() {
                    cmds.push(Cmd::LoadForge(id));
                }
                // The forge CLIs run `git` in the repository: only for trusted ones.
                if ui
                    .button(t("forge.trust"))
                    .on_hover_text(t("forge.trust_hint"))
                    .clicked()
                {
                    cmds.push(Cmd::TrustRepo(id));
                }
            });
        }
        return;
    };
    let forge = f.forge.map(|x| x.name()).unwrap_or("?");
    ui.horizontal(|ui| {
        ui.label(RichText::new(tf("forge.header", &[&forge, &f.prs.len()])).strong());
        if crate::ui::style::icon_button(ui, "refresh-cw", t("cmd.refresh")) {
            cmds.push(Cmd::LoadForge(id));
        }
        if v.forge_loading {
            ui.spinner();
        }
    });
    if let Some(e) = &f.error {
        ui.colored_label(ui.visuals().warn_fg_color, tf("forge.error", &[e]));
        ui.label(crate::ui::muted(ui, t("forge.error_hint")));
    }
    if let Some(b) = &branch {
        match f.pr_for(b) {
            Some(p) => {
                ui.label(tf("forge.current_has", &[b, &p.number]));
            }
            None => {
                ui.horizontal(|ui| {
                    if crate::ui::read_only::git_button(ui, tf("forge.create_for", &[b])).clicked() {
                        cmds.push(Cmd::CreatePrPrompt(id, b.clone()));
                    }
                    if ai
                        && ui
                            .button(t("ai.draft_pr"))
                            .on_hover_text(t("ai.sends_hint"))
                            .clicked()
                    {
                        cmds.push(Cmd::Ai(id, crate::ai::AiTask::PrTitle));
                    }
                });
            }
        }
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt(("pulls", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            for p in &f.prs {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("#{}", p.number)).monospace().strong());
                    ui.label(&p.title);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&p.branch).monospace().small());
                    let state = match p.state {
                        PrState::Open => t("forge.state.open"),
                        PrState::Draft => t("forge.state.draft"),
                        PrState::Merged => t("forge.state.merged"),
                        PrState::Closed => t("forge.state.closed"),
                    };
                    ui.label(crate::ui::muted(ui, state));
                    if let Some(c) = p.checks {
                        let word = match c {
                            CiState::Success => t("forge.ci.success"),
                            CiState::Failure => t("forge.ci.failure"),
                            CiState::Running => t("forge.ci.running"),
                        };
                        ui.label(RichText::new(format!("{} {word}", c.symbol())).color(ci_color(ui, c)));
                    }
                    if let Some(r) = &p.review {
                        ui.label(crate::ui::muted(ui, r.to_lowercase().replace('_', " ")));
                    }
                    if crate::ui::read_only::git_small_button(ui, t("forge.checkout")).clicked() {
                        cmds.push(Cmd::CheckoutPr(id, p.number));
                    }
                    if !p.url.is_empty() && crate::ui::style::small_button(ui, t("forge.open")).clicked() {
                        cmds.push(Cmd::OpenUrl(p.url.clone()));
                    }
                });
                ui.add_space(4.0);
            }
        });
}
