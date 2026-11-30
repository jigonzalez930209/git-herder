//! Title bar with menus, document tabs, central tab layout and status bar.
use crisol::components::prelude::*;
use crisol::egui::{self, RichText, Ui};
use crisol::{
    StatusItem, TabEvent, TabIcon, TabItem, ThemeId, TitleBar, apply_window_action, is_maximized,
    show_tab_strip, show_title_bar, title_menu,
};
use git_core::PullStrategy;

use crate::app::{App, Cmd, DASHBOARD};
use crate::i18n::{t, tf};
use crate::ops::GitOp;

pub fn title_bar(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let mut bar = TitleBar::new("Git Herder");
    bar.maximized = is_maximized(ui.ctx());
    let active = app.active().filter(|a| *a != DASHBOARD);
    let sidebar = app.store.data.session.sidebar_visible;
    let console = app.store.data.session.bottom_panel_open;
    let theme = app.theme.requested();
    let lang = crate::i18n::language();
    let hc = app.high_contrast;
    let output = show_title_bar(
        ui,
        &mut app.icons,
        &bar,
        |ui, _| {
            title_menu(ui, t("menu.file"), 240.0, |ui| {
                let mut item = |label: &str, c: Cmd| {
                    if MenuButton::new(label).show(ui) {
                        cmds.push(c);
                    }
                };
                item(t("cmd.add_repo"), Cmd::AddRepository);
                item(t("cmd.scan"), Cmd::ScanFolder);
                item(t("cmd.clone"), Cmd::CloneDialog);
                item(t("cmd.new_group"), Cmd::NewGroup);
                item(t("cmd.settings"), Cmd::OpenSettings);
                item(t("cmd.export_diag"), Cmd::ExportDiagnostics);
                item(t("cmd.quit"), Cmd::Quit);
            });
            title_menu(ui, t("menu.repo"), 260.0, |ui| {
                if let Some(id) = active {
                    let mut item = |label: &str, c: Cmd| {
                        if MenuButton::new(label).show(ui) {
                            cmds.push(c);
                        }
                    };
                    item(
                        t("cmd.fetch"),
                        Cmd::Git(
                            id,
                            GitOp::Fetch {
                                remote: None,
                                prune: true,
                            },
                        ),
                    );
                    item(t("cmd.pull"), Cmd::Git(id, GitOp::Pull(PullStrategy::Configured)));
                    item(
                        t("cmd.push"),
                        Cmd::Git(
                            id,
                            GitOp::Push {
                                remote: None,
                                branch: None,
                                set_upstream: false,
                                force_with_lease: false,
                                tags: false,
                            },
                        ),
                    );
                    item(t("cmd.new_branch"), Cmd::BranchPrompt(id, None));
                    item(
                        t("cmd.stash"),
                        Cmd::Git(
                            id,
                            GitOp::StashPush {
                                message: None,
                                include_untracked: true,
                                paths: vec![],
                            },
                        ),
                    );
                    item(t("cmd.undo"), Cmd::UndoLast(id));
                    item(t("cmd.refresh"), Cmd::Refresh(id));
                }
                let mut item = |label: &str, c: Cmd| {
                    if MenuButton::new(label).show(ui) {
                        cmds.push(c);
                    }
                };
                item(t("cmd.fetch_all"), Cmd::FetchAll);
                item(t("cmd.pull_all"), Cmd::PullAllFf);
                item(t("cmd.dashboard"), Cmd::OpenDashboard);
            });
            title_menu(ui, t("menu.view"), 240.0, |ui| {
                if MenuToggle::new(t("cmd.toggle_sidebar"), sidebar).show(ui) {
                    cmds.push(Cmd::ToggleSidebar);
                }
                if MenuToggle::new(t("cmd.toggle_console"), console).show(ui) {
                    cmds.push(Cmd::ToggleConsole);
                }
                if MenuToggle::new(t("cmd.high_contrast"), hc).show(ui) {
                    cmds.push(Cmd::ToggleHighContrast);
                }
                ui.separator();
                for id in ThemeId::ALL {
                    if MenuToggle::new(id.label(), id == theme).show(ui) {
                        cmds.push(Cmd::SetTheme(id));
                    }
                }
                ui.separator();
                for (code, name) in crate::i18n::LANGUAGES {
                    if MenuToggle::new(name, lang == code).show(ui) {
                        cmds.push(Cmd::SetLanguage(code.to_owned()));
                    }
                }
                ui.separator();
                for (l, c) in [
                    (t("cmd.zoom_in"), Cmd::ZoomIn),
                    (t("cmd.zoom_out"), Cmd::ZoomOut),
                    (t("cmd.zoom_reset"), Cmd::ZoomReset),
                ] {
                    if MenuButton::new(l).show(ui) {
                        cmds.push(c);
                    }
                }
            });
            title_menu(ui, t("menu.terminal"), 220.0, |ui| {
                if let Some(id) = active {
                    if MenuButton::new(t("cmd.new_terminal")).show(ui) {
                        cmds.push(Cmd::NewTerminal(id));
                    }
                    if MenuButton::new(t("cmd.split_terminal")).show(ui) {
                        cmds.push(Cmd::SplitTerminal(id));
                    }
                    if MenuButton::new(t("cmd.restart_terminal")).show(ui) {
                        cmds.push(Cmd::RestartTerminal(id));
                    }
                }
                if MenuButton::new(t("cmd.toggle_console")).show(ui) {
                    cmds.push(Cmd::ToggleConsole);
                }
            });
            title_menu(ui, t("menu.help"), 220.0, |ui| {
                for (l, c) in [
                    (t("cmd.palette"), Cmd::OpenPalette),
                    (t("cmd.shortcuts"), Cmd::ShowShortcuts),
                    (t("cmd.check_updates"), Cmd::CheckUpdates),
                    (t("cmd.about"), Cmd::About),
                ] {
                    if MenuButton::new(l).show(ui) {
                        cmds.push(c);
                    }
                }
            });
        },
        |_, _| {},
    );
    if let Some(a) = output.window {
        apply_window_action(ui.ctx(), a);
    }
    cmds
}

pub fn tab_strip(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let tabs: Vec<u64> = app.store.data.session.open_tabs.clone();
    let labels: Vec<String> = tabs
        .iter()
        .map(|id| {
            if *id == DASHBOARD {
                return t("tab.dashboard").to_owned();
            }
            let p = app.store.project(*id);
            let name = p.map(|p| p.name.clone()).unwrap_or_default();
            let dirty = app
                .views
                .get(id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.is_dirty());
            if dirty { format!("• {name}") } else { name }
        })
        .collect();
    let items: Vec<TabItem> = tabs
        .iter()
        .zip(&labels)
        .map(|(id, l)| {
            let mut it = TabItem::new(
                l,
                TabIcon::Glyph(if *id == DASHBOARD {
                    "layout-dashboard"
                } else {
                    "git-branch"
                }),
            );
            it.missing = app.views.get(id).is_some_and(|v| v.missing);
            it.warning = app
                .views
                .get(id)
                .and_then(|v| v.status.as_ref())
                .is_some_and(|s| s.operation.is_some() || s.conflicted() > 0);
            it
        })
        .collect();
    let active = app
        .active()
        .and_then(|a| tabs.iter().position(|t| *t == a))
        .unwrap_or(0);
    let colors: Vec<Option<[u8; 3]>> = tabs
        .iter()
        .map(|id| app.store.project(*id).map(|p| p.color))
        .collect();
    let rect = ui.max_rect();
    if let Some(ev) = show_tab_strip(
        ui,
        &mut app.icons,
        &items,
        active,
        t("action.close"),
        72.0,
        |ui, _| {
            if crate::ui::style::icon_button(ui, "layout-dashboard", t("cmd.dashboard")) {
                cmds.push(Cmd::OpenDashboard);
            }
            if crate::ui::style::icon_button(ui, "plus", t("cmd.add_repo")) {
                cmds.push(Cmd::AddRepository);
            }
        },
    ) {
        match ev {
            TabEvent::Select(i) => cmds.push(Cmd::OpenTab(tabs[i])),
            TabEvent::Close(i) => cmds.push(Cmd::CloseTab(tabs[i])),
            _ => {}
        }
    }
    // Project color stripe under the active tab.
    if let Some(Some(c)) = colors.get(active) {
        let y = rect.bottom() - 2.0;
        ui.painter().hline(
            rect.left()..=rect.left() + 4.0 + 160.0 * 0.0 + 4.0,
            y,
            egui::Stroke::new(2.0, super::rgb(*c)),
        );
    }
    cmds
}

pub fn central(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    // Global banners (recovery, crash, git missing, bulk failures).
    let mut dismiss = None;
    for (i, b) in app.banners.iter().enumerate() {
        let color = if b.warn {
            ui.visuals().warn_fg_color
        } else {
            ui.visuals().hyperlink_color
        };
        crisol::banner(ui, color, &b.text, |ui| {
            if ui.button(t("action.dismiss")).clicked() {
                dismiss = Some(i);
            }
        });
    }
    if let Some(i) = dismiss {
        cmds.push(Cmd::DismissBanner(i));
    }
    if let Some(b) = &app.bulk {
        ui.horizontal(|ui| {
            ui.add(
                egui::ProgressBar::new(b.done as f32 / b.total.max(1) as f32)
                    .text(format!("{} {}/{}", b.label, b.done, b.total))
                    .desired_width(320.0),
            );
            if ui.button(t("action.cancel")).clicked() {
                cmds.push(Cmd::CancelBulk);
            }
        });
    }
    let Some(id) = app.active() else {
        if app.store.data.projects.is_empty() {
            if crisol::show_empty_state(
                ui,
                t("empty.title"),
                t("empty.subtitle"),
                t("cmd.add_repo"),
                t("empty.hint"),
            ) {
                cmds.push(Cmd::AddRepository);
            }
        } else {
            ui.centered_and_justified(|ui| ui.label(super::muted(ui, t("empty.pick"))));
        }
        return cmds;
    };
    if id == DASHBOARD {
        cmds.extend(super::dashboard::show(app, ui));
        return cmds;
    }
    if app.store.project(id).is_none() {
        return cmds;
    }
    cmds.extend(repo_banners(app, ui, id));
    let mut left_ratio = 1.0 - app.store.data.session.left_ratio;
    let mut right_top = app.store.data.session.right_top_ratio;
    let mut c1 = Vec::new();
    let mut c2 = Vec::new();
    let mut c3 = Vec::new();
    // The panes are drawn one after another; a RefCell lets both closures reach `app`.
    let cell = std::cell::RefCell::new(&mut *app);
    let moved = crisol::split_panes(
        ui,
        &mut left_ratio,
        |ui| c1 = super::graph::show(&mut cell.borrow_mut(), ui, id),
        |ui| {
            super::vsplit(
                ui,
                "right-split",
                &mut right_top,
                |ui| c2 = super::metrics::show(&mut cell.borrow_mut(), ui, id),
                |ui| c3 = super::inspector::show(&mut cell.borrow_mut(), ui, id),
            );
        },
    );
    if moved || (right_top - app.store.data.session.right_top_ratio).abs() > 0.001 {
        app.store.data.session.left_ratio = 1.0 - left_ratio;
        app.store.data.session.right_top_ratio = right_top;
        app.store.mark_dirty();
    }
    cmds.extend(c1);
    cmds.extend(c2);
    cmds.extend(c3);
    cmds
}

/// Missing repo, dubious ownership, in-progress operations, auth required, untrusted config.
fn repo_banners(app: &mut App, ui: &mut Ui, id: u64) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let warn = ui.visuals().warn_fg_color;
    let err = ui.visuals().error_fg_color;
    let trusted = app.store.project(id).is_some_and(|p| p.overrides.trusted);
    let path = app.store.project(id).map(|p| p.path.clone()).unwrap_or_default();
    let v = app.view(id);
    if v.missing {
        crisol::banner(ui, err, &tf("banner.missing", &[&path.display()]), |ui| {
            if ui.button(t("action.locate")).clicked() {
                cmds.push(Cmd::LocateProject(id));
            }
            if ui.button(t("action.remove")).clicked() {
                cmds.push(Cmd::RemoveProject(id));
            }
        });
        return cmds;
    }
    if v.failure == Some(git_core::FailureKind::DubiousOwnership) {
        let cmd = format!("git config --global --add safe.directory '{}'", path.display());
        crisol::banner(ui, warn, t("banner.dubious"), |ui| {
            if ui.button(t("action.copy_fix")).clicked() {
                cmds.push(Cmd::CopyText(cmd.clone()));
            }
            if ui.button(t("action.run_in_terminal")).clicked() {
                cmds.push(Cmd::RunInTerminal(id, cmd.clone()));
            }
        });
    } else if let Some(e) = &v.status_error {
        crisol::banner(ui, err, e.lines().next().unwrap_or(""), |_| {});
    }
    if let Some(s) = &v.status
        && let Some(op) = s.operation
    {
        let conflicts = s.conflicted();
        let text = tf("banner.in_progress", &[&op.label(), &conflicts]);
        crisol::banner(ui, warn, &text, |ui| {
            use git_core::repo::SequencerAction as A;
            if op == git_core::InProgressOp::Bisect {
                if ui.button(t("action.bisect_reset")).clicked() {
                    cmds.push(Cmd::Git(id, GitOp::BisectReset));
                }
                return;
            }
            if conflicts == 0 && ui.button(t("action.continue")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::Sequencer {
                        op,
                        action: A::Continue,
                    },
                ));
            }
            if op != git_core::InProgressOp::Merge && ui.button(t("action.skip")).clicked() {
                cmds.push(Cmd::Git(id, GitOp::Sequencer { op, action: A::Skip }));
            }
            if ui.button(t("action.abort")).clicked() {
                cmds.push(Cmd::Git(id, GitOp::Sequencer { op, action: A::Abort }));
            }
        });
    }
    if let Some(f) = &v.last_failure
        && f.kind == Some(git_core::FailureKind::AuthRequired)
    {
        let command = f.interactive_command.clone().unwrap_or_default();
        crisol::banner(ui, warn, &tf("banner.auth", &[&f.label]), |ui| {
            if ui.button(t("action.run_in_terminal")).clicked() {
                cmds.push(Cmd::RunInTerminal(id, command.clone()));
            }
        });
    }
    if !trusted
        && let Some(i) = &v.info
        && !i.risky_config.is_empty()
    {
        let keys: Vec<String> = i.risky_config.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        crisol::banner(ui, warn, &tf("banner.risky", &[&keys.join(", ")]), |ui| {
            if ui.button(t("action.trust")).clicked() {
                cmds.push(Cmd::TrustRepo(id));
            }
        });
    }
    cmds
}

pub fn status_bar(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let snap = app.engine.sched.snapshot();
    let mut left = Vec::new();
    let mut right = Vec::new();
    if let Some(id) = app.active().filter(|a| *a != DASHBOARD)
        && let Some(p) = app.store.project(id)
    {
        left.push(StatusItem::new(format!("■ {}", p.name)).tooltip(p.path.display().to_string()));
        if let Some(s) = app.views.get(&id).and_then(|v| v.status.as_ref()) {
            let branch = s
                .branch
                .clone()
                .unwrap_or_else(|| format!("({})", t("status.detached")));
            left.push(StatusItem::new(format!("{branch}  ⬆{} ⬇{}", s.ahead, s.behind)));
            if s.is_dirty() {
                left.push(StatusItem::new(tf(
                    "status.changes",
                    &[&(s.staged() + s.unstaged() + s.untracked())],
                )));
            }
        }
        if let Some(i) = app.views.get(&id).and_then(|v| v.info.as_ref()) {
            let sign = if i.signing.enabled {
                format!("{} {}", t("status.signing"), i.signing.format)
            } else {
                t("status.unsigned").to_owned()
            };
            right.push(StatusItem::new(sign));
            if i.shallow {
                right.push(StatusItem::new(t("status.shallow")).warning());
            }
            if i.lfs {
                right.push(StatusItem::new("LFS"));
            }
        }
    }
    let queue = match snap.running.first() {
        None if snap.paused => tf("status.queue_paused", &[&snap.total_pending()]),
        None => tf("status.queue_idle", &[&snap.total_pending()]),
        Some((_, p, label, _)) => tf("status.queue_busy", &[&p.label(), label, &snap.total_pending()]),
    };
    let mut q = StatusItem::new(queue).tooltip(tf(
        "status.queue_tip",
        &[&app.engine.log.total(), &app.engine.log.max_concurrent()],
    ));
    if app.engine.log.concurrent() > 1 {
        q = q.warning();
    }
    right.push(q);
    if let Some(v) = &app.update_available {
        right.push(StatusItem::new(tf("status.update", &[v])));
    }
    if let Some(g) = &app.engine.git {
        right.push(StatusItem::new(format!("git {}", g.binary().version)));
    }
    crisol::show_status_bar(ui, &left, &right);
    let _ = RichText::new("");
    Vec::new()
}
