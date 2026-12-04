//! Cross-repository workspace dashboard: one row per repository (sync / dirty /
//! in-progress state, size, last activity), bulk actions and global commit search.
use crisol::egui::{self, RichText, Ui};
use git_core::Commit;
use repo_store::ProjectId;

use crate::app::{App, Cmd, DashboardTab};
use crate::i18n::{t, tf};

#[derive(Default)]
pub struct SearchState {
    pub query: String,
    /// Search the changes' content (pickaxe) instead of messages / authors / hashes.
    pub content: bool,
    pub path: String,
    pub running: bool,
    pub last_query: String,
    pub results: Vec<(ProjectId, Commit)>,
}

pub fn show(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    crate::ui::style::panel(ui, |ui| show_inner(app, ui))
}

fn show_inner(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let now = crate::app::now_secs();
    ui.horizontal(|ui| {
        ui.heading(t("dashboard.title"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui::read_only::git_button(ui, t("cmd.pull-all"))
                .on_hover_text(t("dashboard.pull_all_hint"))
                .clicked()
            {
                cmds.push(Cmd::PullAllFf);
            }
            if crate::ui::read_only::git_button(ui, t("cmd.fetch-all")).clicked() {
                cmds.push(Cmd::FetchAll);
            }
            if ui.button(t("cmd.refresh-all")).clicked() {
                cmds.push(Cmd::RefreshAll);
            }
            let has_report = app.bulk_report.is_some();
            ui.menu_button(t("bulk.menu_all"), |ui| {
                crate::ui::dialogs::bulk_menu(ui, crate::app::BulkScope::All, has_report, &mut cmds);
            });
        });
    });

    ui.horizontal(|ui| {
        for (tab, key) in [
            (DashboardTab::Overview, "dashboard.tab.overview"),
            (DashboardTab::SearchActivity, "dashboard.tab.search"),
            (DashboardTab::Workspace, "dashboard.tab.workspace"),
        ] {
            ui.selectable_value(&mut app.dashboard_tab, tab, t(key));
        }
    });
    ui.separator();

    egui::ScrollArea::vertical()
        .id_salt("dash-body")
        .auto_shrink(false)
        .show(ui, |ui| match app.dashboard_tab {
            DashboardTab::Overview => show_overview(app, ui, now, &mut cmds),
            DashboardTab::SearchActivity => show_search_activity(app, ui, now, &mut cmds),
            DashboardTab::Workspace => crate::ui::workspace_panel::show(app, ui, &mut cmds),
        });
    cmds
}

fn show_overview(app: &mut App, ui: &mut Ui, now: i64, cmds: &mut Vec<Cmd>) {
    // KPI row.
    let views = &app.views;
    let projects = &app.store.data.projects;
    let dirty = projects
        .iter()
        .filter(|p| {
            views
                .get(&p.id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.is_dirty())
        })
        .count();
    let ahead = projects
        .iter()
        .filter(|p| {
            views
                .get(&p.id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.ahead > 0)
        })
        .count();
    let behind = projects
        .iter()
        .filter(|p| {
            views
                .get(&p.id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.behind > 0)
        })
        .count();
    let busy = projects
        .iter()
        .filter(|p| {
            views
                .get(&p.id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.operation.is_some())
        })
        .count();
    ui.horizontal(|ui| {
        for (k, n) in [
            ("dashboard.repos", projects.len()),
            ("dashboard.dirty", dirty),
            ("dashboard.ahead", ahead),
            ("dashboard.behind", behind),
            ("dashboard.in_progress", busy),
        ] {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(n.to_string()).size(20.0).strong());
                    ui.label(crate::ui::muted(ui, t(k)));
                });
            });
        }
    });
    ui.add_space(6.0);
    crate::ui::attention::section(app, ui, cmds);
    ui.add_space(6.0);

    let views = &app.views;
    let projects = &app.store.data.projects;
    // Repository table.
    egui::Grid::new("dash-grid")
        .striped(true)
        .num_columns(7)
        .spacing([14.0, 6.0])
        .show(ui, |ui| {
            for k in [
                "dashboard.col_repo",
                "dashboard.col_branch",
                "dashboard.col_changes",
                "dashboard.col_sync",
                "dashboard.col_size",
                "dashboard.col_last",
                "",
            ] {
                ui.label(RichText::new(if k.is_empty() { "" } else { t(k) }).strong());
            }
            ui.end_row();
            for p in projects {
                let v = views.get(&p.id);
                let st = v.and_then(|v| v.status.as_ref());
                ui.horizontal(|ui| {
                    crate::ui::pill(ui, " ", crate::ui::rgb(p.color));
                    if ui.link(&p.name).clicked() {
                        cmds.push(Cmd::OpenTab(p.id));
                    }
                });
                match st {
                    Some(s) => {
                        let branch = s
                            .branch
                            .clone()
                            .unwrap_or_else(|| t("status.detached").to_owned());
                        ui.label(RichText::new(branch).monospace());
                        if s.is_dirty() {
                            ui.label(tf(
                                "dashboard.changes",
                                &[&s.staged(), &(s.entries.len() - s.staged())],
                            ));
                        } else {
                            ui.label(crate::ui::muted(ui, t("sidebar.clean")));
                        }
                        let mut sync = String::new();
                        if s.ahead > 0 {
                            sync += &format!("⬆{} ", s.ahead);
                        }
                        if s.behind > 0 {
                            sync += &format!("⬇{}", s.behind);
                        }
                        if let Some(op) = s.operation {
                            sync += &format!(" {op:?}");
                        }
                        ui.label(if sync.is_empty() { "✔".into() } else { sync });
                    }
                    None => {
                        let txt = if v.is_some_and(|v| v.missing) {
                            t("sidebar.missing")
                        } else {
                            "…"
                        };
                        ui.label(txt);
                        ui.label("");
                        ui.label("");
                    }
                }
                let size = v
                    .and_then(|v| v.analytics.as_ref())
                    .and_then(|a| a.disk.as_ref())
                    .map(|d| crate::ui::bytes(d.total));
                ui.label(size.unwrap_or_else(|| "—".into()));
                let last = v
                    .and_then(|v| v.commits.first())
                    .map(|c| crate::ui::relative_time(c.committer_time, now));
                ui.label(last.unwrap_or_else(|| "—".into()));
                ui.horizontal(|ui| {
                    if crate::ui::style::icon_button(ui, "refresh-cw", t("cmd.refresh")) {
                        cmds.push(Cmd::Refresh(p.id));
                    }
                    if crate::ui::read_only::git_scope(ui, |ui| {
                        crate::ui::style::icon_button(ui, "download", t("cmd.fetch"))
                    }) {
                        cmds.push(Cmd::Git(
                            p.id,
                            crate::ops::GitOp::Fetch {
                                remote: None,
                                prune: false,
                            },
                        ));
                    }
                });
                ui.end_row();
            }
        });
}

fn show_search_activity(app: &mut App, ui: &mut Ui, now: i64, cmds: &mut Vec<Cmd>) {
    crate::ui::timeline::section(app, ui, cmds);
    ui.add_space(6.0);

    // Ask the history (AI): the answer fills the search fields below, to check and run.
    if app.store.data.settings.ai.enabled {
        let q = &mut app.ai.question;
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(q)
                    .hint_text(t("ai.ask_hint"))
                    .desired_width(420.0),
            );
            let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button(t("ai.ask")).clicked() || go) && !q.trim().is_empty() {
                cmds.push(Cmd::Ai(
                    crate::app::DASHBOARD,
                    crate::ai::AiTask::AskHistory(q.trim().to_owned()),
                ));
            }
            if app.ai.running {
                ui.spinner();
            }
        });
    }
    // Global search.
    let s = &mut app.global_search;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut s.query)
                .hint_text(t("dashboard.search_hint"))
                .desired_width(320.0),
        );
        let go = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.checkbox(&mut s.content, t("dashboard.search_content"))
            .on_hover_text(t("dashboard.search_content_hint"));
        ui.add(
            egui::TextEdit::singleline(&mut s.path)
                .hint_text(t("dashboard.search_path"))
                .desired_width(140.0),
        );
        if (ui.button(t("dashboard.search")).clicked() || go) && !s.query.trim().is_empty() && !s.running {
            let path = s.path.trim();
            cmds.push(Cmd::GlobalSearch(crate::engine::SearchSpec {
                text: s.query.trim().to_owned(),
                content: s.content,
                path: (!path.is_empty()).then(|| path.to_owned()),
            }));
        }
        if s.running {
            ui.spinner();
        }
    });
    if !s.last_query.is_empty() {
        ui.label(crate::ui::muted(
            ui,
            crate::i18n::tn(
                "dashboard.results",
                s.results.len(),
                &[&s.results.len(), &s.last_query],
            ),
        ));
        let projects = &app.store.data.projects;
        egui::ScrollArea::vertical()
            .id_salt("gsearch")
            .max_height(260.0)
            .show(ui, |ui| {
                for (pid, c) in &s.results {
                    let name = projects
                        .iter()
                        .find(|p| p.id == *pid)
                        .map(|p| p.name.as_str())
                        .unwrap_or("?");
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).strong());
                        ui.label(RichText::new(c.short()).monospace());
                        if ui.link(&c.summary).clicked() {
                            cmds.push(Cmd::OpenTab(*pid));
                            cmds.push(Cmd::GoToCommit(*pid, c.oid.clone()));
                        }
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
            });
    }
}
