//! Dashboard sections for the workspace as one system: dependencies between
//! repositories, snapshots (take / restore / compare), the workspace N days ago, change
//! sets, the release train and "undo the last multi-repository action".
use crisol::egui::{self, RichText, Ui};
use repo_store::{ChangeSet, ProjectId};

use crate::app::{App, Cmd, CsStep};
use crate::i18n::{t, tf};

fn name(app: &App, id: ProjectId) -> String {
    app.store
        .project(id)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| "?".into())
}

fn card(ui: &mut Ui, f: impl FnOnce(&mut Ui)) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        f(ui);
    });
    ui.add_space(6.0);
}

pub fn show(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    if let Some((label, res)) = &app.ws.last {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(tf("ws.last", &[label]));
                for (id, r) in res {
                    let (mark, txt) = match r {
                        Ok(_) => ("✔", String::new()),
                        Err(e) => ("✖", format!(" ({e})")),
                    };
                    ui.label(format!("{mark} {}{txt}", name(app, *id)));
                }
                if crate::ui::read_only::git_button(ui, t("ws.undo_last"))
                    .on_hover_text(t("ws.undo_last_hint"))
                    .clicked()
                {
                    cmds.push(Cmd::WsUndoLast);
                }
            });
        });
        ui.add_space(6.0);
    }
    if ui.available_width() >= 760.0 {
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| deps(app, ui, cmds));
            card(&mut cols[0], |ui| snapshots(app, ui, cmds));
            card(&mut cols[0], |ui| time_machine(app, ui, cmds));
            card(&mut cols[1], |ui| change_sets(app, ui, cmds));
            card(&mut cols[1], |ui| release(app, ui, cmds));
        });
    } else {
        card(ui, |ui| deps(app, ui, cmds));
        card(ui, |ui| snapshots(app, ui, cmds));
        card(ui, |ui| time_machine(app, ui, cmds));
        card(ui, |ui| change_sets(app, ui, cmds));
        card(ui, |ui| release(app, ui, cmds));
    }
}

fn deps(app: &App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("ws.deps")).strong());
        if crate::ui::style::small_button(ui, t("ws.deps_read")).clicked() {
            cmds.push(Cmd::WsDeps);
        }
    });
    if !app.ws.deps_loaded {
        return;
    }
    if app.ws.edges.is_empty() {
        ui.label(crate::ui::muted(ui, t("ws.deps_none")));
    }
    for e in &app.ws.edges {
        let ripple = crate::workspace::deps::ripple(e.to, &app.ws.edges);
        let names: Vec<String> = ripple.iter().map(|i| name(app, *i)).collect();
        ui.label(tf("ws.edge", &[&name(app, e.from), &name(app, e.to), &e.via]))
            .on_hover_text(tf("ws.ripple", &[&name(app, e.to), &names.join(", ")]));
    }
}

fn snapshots(app: &App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("ws.snapshots")).strong());
        if crate::ui::read_only::git_small_button(ui, t("ws.snapshot_take")).clicked() {
            cmds.push(Cmd::WsSnapshotPrompt);
        }
    });
    let now = crate::app::now_secs();
    let list = &app.store.data.snapshots;
    for (i, s) in list.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(RichText::new(&s.name).strong());
            ui.label(crate::ui::muted(
                ui,
                format!(
                    "{} · {}",
                    crate::ui::relative_time(s.time, now),
                    tf("ws.repos", &[&s.repos.len()])
                ),
            ));
            if crate::ui::read_only::git_small_button(ui, t("ws.restore"))
                .on_hover_text(t("ws.restore_hint"))
                .clicked()
            {
                cmds.push(Cmd::WsRestore(i));
            }
            if crate::ui::style::small_button(ui, t("ws.compare_now")).clicked() {
                cmds.push(Cmd::WsDiff(i, None));
            }
            if i + 1 < list.len() && crate::ui::style::small_button(ui, t("ws.compare_next")).clicked() {
                cmds.push(Cmd::WsDiff(i, Some(i + 1)));
            }
            if crate::ui::style::icon_button(ui, "x", t("ws.delete")) {
                cmds.push(Cmd::WsDeleteSnapshot(i));
            }
        });
    }
    if let Some((a, b, d)) = &app.ws.diff {
        ui.label(RichText::new(tf("ws.diff_title", &[a, b])).strong());
        if d.is_empty() {
            ui.label(crate::ui::muted(ui, t("ws.diff_same")));
        }
        for r in d {
            let branch = |s: &Option<repo_store::RepoState>| {
                s.as_ref().map_or("—".to_owned(), |s| {
                    s.branch
                        .clone()
                        .unwrap_or_else(|| s.head.chars().take(7).collect())
                })
            };
            ui.label(tf(
                "ws.diff_row",
                &[
                    &name(app, r.project),
                    &branch(&r.from),
                    &branch(&r.to),
                    &r.behind,
                    &r.ahead,
                ],
            ));
        }
    }
}

fn time_machine(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.label(RichText::new(t("ws.time")).strong());
    let mut days = app.ws.days_ago;
    let r = ui.add(egui::Slider::new(&mut days, 0..=365).text(t("ws.days_ago")));
    crate::ui::style::a11y_name(ui.ctx(), r.id, t("ws.days_ago"));
    app.ws.days_ago = days;
    if r.drag_stopped() || (r.changed() && !r.dragged()) {
        cmds.push(Cmd::WsAt(days));
    }
    if let Some((date, rows)) = &app.ws.at {
        ui.label(crate::ui::muted(ui, tf("ws.at_date", &[&crate::ui::date(*date)])));
        for (id, hit) in rows {
            match hit {
                Some((oid, summary, _)) => ui.label(format!(
                    "{}  {}  {summary}",
                    name(app, *id),
                    &oid[..oid.len().min(7)]
                )),
                None => ui.label(crate::ui::muted(ui, tf("ws.not_yet", &[&name(app, *id)]))),
            };
        }
    }
}

fn change_sets(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("ws.change_sets")).strong());
        if app.ws.draft.is_none() && crate::ui::style::small_button(ui, t("ws.cs_new")).clicked() {
            app.ws.draft = Some(ChangeSet::default());
        }
        if app.ws.running {
            ui.spinner();
        }
    });
    let projects: Vec<(ProjectId, String)> = app
        .store
        .data
        .projects
        .iter()
        .map(|p| (p.id, p.name.clone()))
        .collect();
    if let Some(d) = &mut app.ws.draft {
        egui::Grid::new("cs-draft").num_columns(2).show(ui, |ui| {
            ui.label(t("ws.cs_name"));
            ui.text_edit_singleline(&mut d.name);
            ui.end_row();
            ui.label(t("ws.cs_branch_name"));
            ui.text_edit_singleline(&mut d.branch);
            ui.end_row();
            ui.label(t("ws.cs_message"));
            ui.text_edit_multiline(&mut d.message);
            ui.end_row();
        });
        ui.horizontal_wrapped(|ui| {
            for (id, n) in &projects {
                let mut on = d.repos.contains(id);
                if ui.checkbox(&mut on, n).changed() {
                    if on {
                        d.repos.push(*id);
                    } else {
                        d.repos.retain(|x| x != id);
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            if ui.button(t("ws.cs_save")).clicked() {
                cmds.push(Cmd::WsSaveChangeSet);
            }
            if ui.button(t("common.cancel")).clicked() {
                app.ws.draft = None;
            }
        });
    }
    for (i, cs) in app.store.data.change_sets.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&cs.name).strong());
            ui.label(RichText::new(&cs.branch).monospace());
            for (step, key) in [
                (CsStep::Branch, "ws.cs_branch"),
                (CsStep::Commit, "ws.cs_commit"),
                (CsStep::Push, "ws.cs_push"),
                (CsStep::PullRequests, "ws.cs_prs"),
            ] {
                if crate::ui::read_only::git_small_button(ui, t(key)).clicked() {
                    cmds.push(Cmd::WsChangeSet(i, step));
                }
            }
            if crate::ui::style::icon_button(ui, "x", t("ws.delete")) {
                cmds.push(Cmd::WsDeleteChangeSet(i));
            }
        });
        // Status as one unit: per repository, on the branch? commits to push? PR?
        for id in &cs.repos {
            let v = app.views.get(id);
            let st = v.and_then(|v| v.status.as_ref());
            let on = st.and_then(|s| s.branch.as_deref()) == Some(cs.branch.as_str());
            let mut parts = vec![if on {
                t("ws.cs_on").to_owned()
            } else {
                t("ws.cs_off").to_owned()
            }];
            if let Some(s) = st.filter(|_| on) {
                if s.is_dirty() {
                    parts.push(t("ws.cs_dirty").to_owned());
                }
                if s.ahead > 0 {
                    parts.push(tf("ws.cs_ahead", &[&s.ahead]));
                }
            }
            if let Some(p) = v
                .and_then(|v| v.forge.as_ref())
                .and_then(|f| f.pr_for(&cs.branch))
            {
                parts.push(format!("#{}", p.number));
            }
            ui.label(format!("    {}: {}", name(app, *id), parts.join(" · ")));
        }
    }
}

fn release(app: &mut App, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
    ui.label(RichText::new(t("ws.release")).strong());
    ui.horizontal(|ui| {
        ui.label(t("ws.release_tag"));
        ui.add(egui::TextEdit::singleline(&mut app.ws.release_tag).desired_width(120.0));
        if crate::ui::style::small_button(ui, t("ws.release_plan"))
            .on_hover_text(t("ws.release_plan_hint"))
            .clicked()
        {
            cmds.push(Cmd::WsReleasePlan);
        }
    });
    let projects: Vec<(ProjectId, String)> = app
        .store
        .data
        .projects
        .iter()
        .map(|p| (p.id, p.name.clone()))
        .collect();
    ui.horizontal_wrapped(|ui| {
        for (id, n) in projects {
            let mut on = app.ws.release_pick.contains(&id);
            if ui.checkbox(&mut on, n).changed() {
                if on {
                    app.ws.release_pick.insert(id);
                } else {
                    app.ws.release_pick.remove(&id);
                }
            }
        }
    });
    if let Some((tag, plan)) = &app.ws.release_plan {
        ui.label(tf("ws.release_order", &[tag]));
        for (i, (id, last, notes)) in plan.iter().enumerate() {
            let since = last.clone().unwrap_or_else(|| t("ws.release_first").to_owned());
            ui.collapsing(format!("{}. {} ({since})", i + 1, name(app, *id)), |ui| {
                ui.label(RichText::new(notes).monospace().small());
            });
        }
        if crate::ui::read_only::git_button(ui, tf("ws.release_run", &[tag])).clicked() {
            cmds.push(Cmd::WsRelease);
        }
    }
}
