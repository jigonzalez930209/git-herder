//! Name prompt and clone dialog.
use super::*;

pub(crate) fn name_prompt(app: &mut App, ctx: &egui::Context) {
    let Some(p) = &mut app.prompt else { return };
    let (title, label) = match &p.kind {
        PromptKind::NewBranch(..) => (t("prompt.new_branch"), t("prompt.branch_name")),
        PromptKind::RenameBranch(..) => (t("prompt.rename_branch"), t("prompt.branch_name")),
        PromptKind::NewTag(..) => (t("prompt.new_tag"), t("prompt.tag_name")),
        PromptKind::NewGroup => (t("prompt.new_group"), t("prompt.group_name")),
        PromptKind::RenameGroup(_) => (t("prompt.rename_group"), t("prompt.group_name")),
        PromptKind::CreatePr(..) => (t("forge.create_title"), t("forge.pr_title")),
        PromptKind::LfsLock(_) => (t("lfs.lock_title"), t("prompt.new_path")),
        PromptKind::Snapshot => (t("ws.snapshot_title"), t("views.name")),
        PromptKind::SaveView => (t("views.save_title"), t("views.name")),
        PromptKind::BulkCheckout(_) => (t("prompt.bulk_checkout"), t("prompt.branch_name")),
        PromptKind::RenameProject(_) => (t("prompt.rename_project"), t("prompt.project_name")),
        PromptKind::RenameFile(..) => (t("prompt.rename_file"), t("prompt.new_path")),
        PromptKind::AddRemote(_) => (t("prompt.add_remote"), t("prompt.remote_name")),
        PromptKind::Worktree(..) => (t("prompt.add_worktree"), t("prompt.worktree_path")),
    };
    // Secondary field (tag message, remote URL, worktree new branch).
    let second = match &p.kind {
        PromptKind::NewTag(..) => Some(t("prompt.tag_message")),
        PromptKind::AddRemote(_) => Some(t("prompt.remote_url")),
        PromptKind::Worktree(..) => Some(t("prompt.worktree_branch")),
        _ => None,
    };
    if let Some(label2) = second {
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        let focus_id = egui::Id::unique(("prompt-multi-focus", title));
        let first_frame = ctx.data(|d| !d.get_temp::<bool>(focus_id).unwrap_or(false));
        egui::Window::new(title)
            .id(egui::Id::unique("prompt-multi"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                egui::Grid::new("prompt-multi-grid")
                    .num_columns(2)
                    .spacing([8.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(label);
                        let r1 = crisol::text_field(ui, &mut p.value, "", 320.0);
                        crate::ui::style::a11y_name(ui.ctx(), r1.id, label);
                        if first_frame {
                            r1.request_focus();
                            ctx.data_mut(|d| d.insert_temp(focus_id, true));
                        }
                        ui.end_row();
                        ui.label(label2);
                        let r2 = crisol::text_field(ui, &mut p.second, "", 320.0);
                        crate::ui::style::a11y_name(ui.ctx(), r2.id, label2);
                        ui.end_row();
                    });
                if let Some(err) = &p.error {
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if crisol::primary_button(ui, t("common.ok"), false).clicked()
                        || ctx.input(|i| i.key_pressed(Key::Enter))
                    {
                        submit = true;
                    }
                    if ui.button(t("common.cancel")).clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                        cancel = true;
                    }
                });
            });
        if submit {
            ctx.data_mut(|d| d.remove_temp::<bool>(focus_id));
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(SUBMIT_ID), true));
        } else if cancel || !open {
            ctx.data_mut(|d| d.remove_temp::<bool>(focus_id));
            app.prompt = None;
        }
        return;
    }
    let error = p.error.clone();
    let mut np = NamePrompt {
        title,
        description: "",
        label,
        value: &mut p.value,
        confirm: t("common.ok"),
        cancel: t("common.cancel"),
        error: error.as_deref(),
    };
    match show_name_prompt(ctx, &mut np) {
        Some(PromptAction::Submit) => {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique(SUBMIT_ID), true));
        }
        Some(PromptAction::Cancel) => app.prompt = None,
        _ => {}
    }
}

pub(crate) fn clone_dialog(app: &mut App, ctx: &egui::Context, cmds: &mut Vec<Cmd>) {
    let Some(c) = &mut app.clone else { return };
    let mut open = true;
    let mut submit = false;
    let mut cancel = false;
    egui::Window::new(t("clone.title"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .open(&mut open)
        .show(ctx, |ui| {
            egui::Grid::new("clone-grid")
                .num_columns(2)
                .spacing([8.0, 8.0])
                .show(ui, |ui| {
                    ui.label(t("clone.url"));
                    let r = crisol::text_field(ui, &mut c.url, "git@github.com:org/repo.git", 360.0);
                    crate::ui::style::a11y_name(ui.ctx(), r.id, t("clone.url"));
                    ui.end_row();
                    ui.label(t("clone.dest"));
                    ui.horizontal(|ui| {
                        let r = crisol::text_field(ui, &mut c.dest, "", 280.0);
                        crate::ui::style::a11y_name(ui.ctx(), r.id, t("clone.dest"));
                        if ui.button(t("common.browse")).clicked() {
                            app.picker.request(ui.ctx(), crate::app::PickFor::CloneDest);
                        }
                    });
                    ui.end_row();
                    ui.label(t("clone.group"));
                    let group = egui::ComboBox::from_id_salt("clone-group")
                        .selected_text(
                            c.group
                                .and_then(|g| app.store.data.groups.iter().find(|x| x.id == g))
                                .map(|g| g.name.clone())
                                .unwrap_or_else(|| t("sidebar.ungrouped").to_owned()),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut c.group, None, t("sidebar.ungrouped"));
                            for g in &app.store.data.groups {
                                ui.selectable_value(&mut c.group, Some(g.id), &g.name);
                            }
                        });
                    crate::ui::style::a11y_name(ui.ctx(), group.response.id, t("clone.group"));
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                ui.checkbox(&mut c.shallow, t("clone.shallow"));
                if c.shallow {
                    ui.add(
                        egui::DragValue::new(&mut c.depth)
                            .range(1..=10_000)
                            .prefix(t("clone.depth")),
                    );
                }
                ui.checkbox(&mut c.blobless, t("clone.blobless"));
            });
            if let Some(e) = &c.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(
                    !c.running && !c.url.trim().is_empty() && !c.dest.trim().is_empty(),
                    |ui| {
                        if crisol::primary_button(ui, t("clone.start"), false).clicked() {
                            submit = true;
                        }
                    },
                );
                if ui.button(t("common.cancel")).clicked() || ctx.input(|i| i.key_pressed(Key::Escape)) {
                    cancel = true;
                }
                if c.running {
                    ui.spinner();
                    ui.label(t("clone.running"));
                }
            });
        });
    if submit {
        c.running = true;
        c.error = None;
        let depth = c.shallow.then_some(c.depth.max(1));
        let dest = std::path::PathBuf::from(c.dest.trim());
        let dest = if dest.is_dir() {
            dest.join(repo_name_from_url(&c.url))
        } else {
            dest
        };
        c.task = app
            .engine
            .clone_repo(c.url.trim().to_owned(), dest, depth, c.blobless);
        if c.task.is_none() {
            c.running = false;
            c.error = Some(t("error.git_missing").to_owned());
        }
    }
    if (!open || cancel)
        && let Some(task) = app.clone.take().filter(|c| c.running).and_then(|c| c.task)
    {
        app.engine.sched.cancel(task);
    }
    let _ = cmds;
}

/// `https://host/org/repo.git` -> `repo`.
pub fn repo_name_from_url(url: &str) -> String {
    let tail = url
        .trim()
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("repo");
    let name = tail.strip_suffix(".git").unwrap_or(tail);
    if name.is_empty() {
        "repo".into()
    } else {
        name.into()
    }
}
