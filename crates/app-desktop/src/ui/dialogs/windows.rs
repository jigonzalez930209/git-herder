//! Settings, shortcuts reference, about and maintenance preview windows.
use super::*;

pub(crate) fn settings(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    if !app.settings_open {
        return;
    }
    let tabs = [
        t("settings.general"),
        t("settings.git"),
        t("settings.terminal"),
        t("settings.ai"),
        t("plugins.title"),
        t("settings.privacy"),
        t("settings.keys"),
    ];
    if let Some(tab) = app.settings_tab.take() {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique(("workbench_settings_tab", t("settings.title"))),
                tab,
            )
        });
    }
    let note = format!("Git Herder {}", crate::app::app_version_label());
    let dialog = SettingsDialog {
        title: t("settings.title"),
        tabs: &tabs,
        note: &note,
        done: t("common.done"),
        close: t("common.close"),
    };
    let mut open = app.settings_open;
    let mut extra: Vec<Cmd> = Vec::new();
    let mut rolled_back = None;
    show_settings_dialog(ctx, &mut open, &dialog, |ui, tab| {
        if tab == 4 {
            crate::ui::dialogs::plugins::plugins_tab(app, ui, &mut extra);
            return;
        }
        let s = &mut app.settings_draft;
        match tab {
            0 => {
                settings_section(ui, t("settings.appearance"), "");
                settings_row(ui, t("settings.theme"), "", |ui| {
                    let r = egui::ComboBox::from_id_salt("theme")
                        .selected_text(ThemeId::from_setting(&s.theme).label())
                        .show_ui(ui, |ui| {
                            for id in ThemeId::ALL {
                                if ui
                                    .selectable_label(s.theme == id.as_setting(), id.label())
                                    .clicked()
                                {
                                    s.theme = id.as_setting().to_owned();
                                }
                            }
                        });
                    crate::ui::style::a11y_name(ui.ctx(), r.response.id, t("settings.theme"));
                });
                settings_switch(ui, t("settings.follow_system"), "", &mut s.follow_system_theme);
                settings_row(ui, t("settings.language"), "", |ui| {
                    for (code, name) in LANGUAGES {
                        ui.radio_value(&mut s.language, code.to_owned(), name);
                    }
                });
                settings_row(ui, t("settings.ui_scale"), "", |ui| {
                    let r = egui::ComboBox::from_id_salt("ui-scale")
                        .selected_text(format!("{:.0}%", s.ui_scale * 100.0))
                        .show_ui(ui, |ui| {
                            for v in [0.75_f32, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0] {
                                let label = format!("{:.0}%", v * 100.0);
                                if ui
                                    .selectable_label((s.ui_scale - v).abs() < 0.01, label)
                                    .clicked()
                                {
                                    s.ui_scale = v;
                                }
                            }
                        });
                    crate::ui::style::a11y_name(ui.ctx(), r.response.id, t("settings.ui_scale"));
                });
                settings_switch(ui, t("settings.reduced_motion"), "", &mut s.reduced_motion);
                settings_switch(ui, t("cmd.high_contrast"), "", &mut s.high_contrast);
                settings_switch(
                    ui,
                    t("settings.graph_follow_lanes"),
                    t("settings.graph_follow_lanes_hint"),
                    &mut s.graph_follow_lanes,
                );
                settings_row(ui, t("settings.editor"), t("settings.editor_hint"), |ui| {
                    let mut e = s.editor.clone().unwrap_or_default();
                    if crisol::text_field(ui, &mut e, "code", 200.0).changed() {
                        s.editor = (!e.trim().is_empty()).then_some(e);
                    }
                });
            }
            1 => {
                settings_section(ui, t("settings.scheduler"), t("settings.scheduler_hint"));
                settings_switch(
                    ui,
                    t("settings.builtin_reader"),
                    t("settings.builtin_reader_hint"),
                    &mut s.builtin_reader,
                );
                settings_row(
                    ui,
                    t("settings.max_in_flight"),
                    t("settings.max_in_flight_hint"),
                    |ui| {
                        ui.add(egui::DragValue::new(&mut s.max_in_flight).range(1..=4));
                    },
                );
                settings_row(ui, t("settings.timeout"), t("settings.timeout_hint"), |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.command_timeout_secs)
                            .range(5..=3600)
                            .suffix(" s"),
                    );
                });
                settings_row(ui, t("settings.debounce"), "", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.watcher_debounce_ms)
                            .range(50..=5000)
                            .suffix(" ms"),
                    );
                });
                settings_section(ui, t("settings.remotes"), "");
                settings_switch(
                    ui,
                    t("settings.fetch_on_start"),
                    t("settings.fetch_on_start_hint"),
                    &mut s.fetch_on_start,
                );
                settings_switch(
                    ui,
                    t("settings.auto_fetch"),
                    t("settings.auto_fetch_hint"),
                    &mut s.auto_fetch,
                );
                settings_row(ui, t("settings.auto_fetch_minutes"), "", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.auto_fetch_minutes)
                            .range(5..=1440)
                            .suffix(" min"),
                    );
                });
                settings_row(ui, t("settings.default_pull"), "", |ui| {
                    for (p, k) in [
                        (PullPreference::Configured, "pull.configured"),
                        (PullPreference::FastForwardOnly, "pull.ff_only"),
                        (PullPreference::Merge, "pull.merge"),
                        (PullPreference::Rebase, "pull.rebase"),
                    ] {
                        ui.radio_value(&mut s.default_pull, p, t(k));
                    }
                });
                settings_row(ui, t("settings.protected"), t("settings.protected_hint"), |ui| {
                    let mut text = s.protected_branches.join(", ");
                    if crisol::text_field(ui, &mut text, "main, master", 220.0).changed() {
                        s.protected_branches = text
                            .split(',')
                            .map(|x| x.trim().to_owned())
                            .filter(|x| !x.is_empty())
                            .collect();
                    }
                });
                settings_section(ui, t("settings.commits"), "");
                settings_switch(ui, t("settings.conventional"), "", &mut s.conventional_commits);
                settings_switch(ui, t("settings.signoff"), "", &mut s.signoff);
                settings_switch(
                    ui,
                    t("settings.preview_risky"),
                    t("settings.preview_risky_hint"),
                    &mut s.preview_risky,
                );
                settings_switch(
                    ui,
                    t("settings.secret_scan"),
                    t("settings.secret_scan_hint"),
                    &mut s.secret_scan,
                );
                settings_row(ui, t("settings.large_file"), "", |ui| {
                    ui.add(
                        egui::DragValue::new(&mut s.large_file_warning_mb)
                            .range(1..=4096)
                            .suffix(" MB"),
                    );
                });
                settings_section(ui, t("settings.analytics"), "");
                settings_switch(ui, t("settings.analytics_enabled"), "", &mut s.analytics_enabled);
            }
            2 => {
                settings_row(ui, t("settings.shell"), t("settings.shell_hint"), |ui| {
                    let mut sh = s.shell.clone().unwrap_or_default();
                    if crisol::text_field(ui, &mut sh, &term_pty::default_shell(), 220.0).changed() {
                        s.shell = (!sh.trim().is_empty()).then_some(sh);
                    }
                });
                settings_row(ui, t("settings.scrollback"), "", |ui| {
                    ui.add(egui::DragValue::new(&mut s.scrollback_lines).range(100..=200_000));
                });
            }
            3 => {
                crate::ui::dialogs::ai_settings(ui, &mut s.ai);
            }
            5 => {
                settings_section(ui, t("settings.privacy"), t("settings.privacy_hint"));
                settings_switch(
                    ui,
                    t("settings.update_check"),
                    t("settings.update_check_hint"),
                    &mut s.updates.enabled,
                );
                ui.add_enabled_ui(s.updates.enabled, |ui| {
                    settings_switch(
                        ui,
                        t("settings.update_auto"),
                        t("settings.update_auto_hint"),
                        &mut s.updates.auto,
                    );
                });
                if let Some(result) = crate::update::ui::rollback_button(ui) {
                    rolled_back = Some(result);
                }
                settings_switch(ui, t("settings.notifications"), "", &mut s.os_notifications);
                ui.horizontal(|ui| {
                    if ui.button(t("cmd.export_diag")).clicked() {
                        extra.push(Cmd::ExportDiagnostics);
                    }
                    if ui.button(t("cmd.export_settings")).clicked() {
                        extra.push(Cmd::ExportSettings);
                    }
                    if ui.button(t("cmd.import_settings")).clicked() {
                        extra.push(Cmd::ImportSettings);
                    }
                });
            }
            _ => {
                ui.label(crate::ui::muted(ui, t("settings.keys_hint")));
                egui::Grid::new("keys")
                    .striped(true)
                    .num_columns(3)
                    .show(ui, |ui| {
                        for (id, default) in DEFAULT_SHORTCUTS {
                            ui.label(t(&format!("cmd.{id}")));
                            let idx = s.keybindings.iter().position(|(c, _)| c == id);
                            let mut chord = idx
                                .map(|i| s.keybindings[i].1.clone())
                                .unwrap_or_else(|| (*default).to_owned());
                            let valid = parse_chord(&chord).is_some();
                            let r = ui.add_sized(
                                [150.0, ui.spacing().interact_size.y],
                                egui::TextEdit::singleline(&mut chord)
                                    .text_color_opt((!valid).then(|| ui.visuals().error_fg_color)),
                            );
                            crate::ui::style::a11y_name(ui.ctx(), r.id, t(&format!("cmd.{id}")));
                            if r.changed() {
                                match idx {
                                    Some(i) => s.keybindings[i].1 = chord,
                                    None => s.keybindings.push(((*id).to_owned(), chord)),
                                }
                            }
                            let when = match crate::app::keys::when_for(id) {
                                crate::app::keys::When::Always => t("keys.when_always"),
                                crate::app::keys::When::RepoTab => t("keys.when_repo"),
                                crate::app::keys::When::NotTyping => t("keys.when_not_typing"),
                            };
                            ui.label(crate::ui::muted(ui, when));
                            ui.end_row();
                        }
                    });
            }
        }
    });
    cmds.extend(extra);
    match rolled_back {
        Some(Ok(())) => {
            app.toasts.info(t("update.rolled_back"));
        }
        Some(Err(e)) => app.toast_err(e),
        None => {}
    }
    // Live: every change applies as it is made, "Done" only closes the dialog.
    if app.settings_draft != app.store.data.settings {
        let draft = app.settings_draft.clone();
        app.apply_settings(ctx, draft);
    }
    if !open {
        app.settings_open = false;
    }
}

pub(crate) fn about(app: &mut App, ctx: &egui::Context) {
    if !app.about_open {
        return;
    }
    let mut open = true;
    super::centered(ctx, t("about.title").to_owned())
        .collapsible(false)
        .resizable(false)
        .open(&mut open)
        .show(ctx, |ui| {
            ui.heading("Git Herder");
            ui.label(format!(
                "{} {}",
                t("about.version"),
                crate::app::app_version_label()
            ));
            let git = app
                .engine
                .git
                .as_ref()
                .map(crate::app::git_version_label)
                .unwrap_or_else(|| "-".into());
            ui.label(format!("git {git}"));
            ui.label(crate::ui::muted(ui, t("about.privacy")));
            ui.label(format!("{} {}", t("about.config"), app.config_dir.display()));
        });
    app.about_open = open;
}

/// Read-only previews (`git clean -n`, `gc` estimates) for a repository.
pub(crate) fn previews(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some(id) = app.active() else { return };
    let Some(v) = app.views.get_mut(&id) else { return };
    let Some((what, text)) = v.preview.clone() else {
        return;
    };
    let mut open = true;
    super::centered(ctx, tf("preview.title", &[&what]))
        .collapsible(false)
        .open(&mut open)
        .default_width(520.0)
        .show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                ui.label(
                    RichText::new(if text.trim().is_empty() {
                        t("preview.nothing")
                    } else {
                        &text
                    })
                    .monospace(),
                );
            });
            ui.separator();
            ui.horizontal(|ui| {
                let op = match what.as_str() {
                    "gc" => Some(GitOp::GcAuto),
                    "maintenance" => Some(GitOp::Maintenance),
                    "prune" => Some(GitOp::Prune),
                    "maintenance-start" => Some(GitOp::MaintenanceStart),
                    "maintenance-stop" => Some(GitOp::MaintenanceStop),
                    _ => None,
                };
                if let Some(op) = op
                    && crate::ui::read_only::git_scope(ui, |ui| {
                        crisol::primary_button(ui, t("preview.run"), false)
                    })
                    .clicked()
                {
                    cmds.push(Cmd::Git(id, op));
                    v.preview = None;
                }
                if what == "clean" && ui.button(t("preview.clean_in_terminal")).clicked() {
                    cmds.push(Cmd::RunInTerminal(id, "git clean -i".into()));
                    v.preview = None;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t("common.close")).clicked() {
                        v.preview = None;
                    }
                });
            });
        });
    if !open {
        v.preview = None;
    }
}
