//! Hooks section (Tools view): the repository's hooks, enable / disable them, run one
//! in the integrated console, run the pre-commit framework. Trusted repositories only:
//! for others Git Herder never runs repository hooks.
use super::*;

/// Shell-quoted path for the console.
fn quote(p: &std::path::Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}

pub(crate) fn hooks_section(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    trusted: bool,
    cmds: &mut Vec<Cmd>,
) {
    egui::CollapsingHeader::new(RichText::new(t("hooks.title")).strong())
        .id_salt(("hooks", id))
        .show(ui, |ui| {
            if !trusted {
                ui.label(crate::ui::muted(ui, t("hooks.untrusted")));
                if ui.button(t("forge.trust")).clicked() {
                    cmds.push(Cmd::TrustRepo(id));
                }
                return;
            }
            if ui.button(t("hooks.load")).clicked() {
                cmds.push(Cmd::LoadHooks(id));
            }
            let Some(r) = &v.hooks else { return };
            let (dir, hooks, pre_commit) = match r {
                Ok(x) => x,
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                    return;
                }
            };
            ui.label(crate::ui::muted(ui, tf("hooks.folder", &[&dir.display()])));
            if *pre_commit {
                ui.horizontal(|ui| {
                    ui.label(t("hooks.pre_commit"));
                    if crate::ui::read_only::git_small_button(ui, t("hooks.run_pre_commit")).clicked() {
                        cmds.push(Cmd::RunInTerminal(id, "pre-commit run --all-files".into()));
                    }
                });
            }
            if hooks.is_empty() {
                ui.label(crate::ui::muted(ui, t("hooks.none")));
            }
            for h in hooks {
                ui.horizontal(|ui| {
                    let mut on = h.enabled;
                    if ui.checkbox(&mut on, RichText::new(&h.name).monospace()).changed() {
                        cmds.push(Cmd::ToggleHook(id, h.clone(), on));
                    }
                    if !git_core::repo::KNOWN_HOOKS.contains(&h.name.as_str()) {
                        ui.label(crate::ui::muted(ui, t("hooks.unknown")));
                    }
                    if h.enabled
                        && ui
                            .small_button(t("hooks.run"))
                            .on_hover_text(t("hooks.run_hint"))
                            .clicked()
                    {
                        cmds.push(Cmd::RunInTerminal(id, quote(&h.path)));
                    }
                });
            }
        });
}
