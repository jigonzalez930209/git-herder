//! Title bar with menus, document tabs, central tab layout and status bar.
use crisol::components::prelude::*;
use crisol::egui::{self, RichText, Ui};
use crisol::{
    Icons, StatusItem, TabEvent, TabIcon, TabItem, ThemeId, WindowAction, apply_window_action, is_maximized,
    show_tab_strip, title_menu,
};
use git_core::PullStrategy;

use crate::app::{App, Cmd, DASHBOARD};
use crate::i18n::{t, tf};
use crate::ops::GitOp;

pub fn title_bar(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    // The centered title is drawn over the bar; hide it when it would cover the menus
    // (narrow windows, longer translations). Menu width is measured on the previous frame.
    let menus_id = egui::Id::NULL.with("title-menus-right");
    let menus_right = ui.ctx().data(|d| d.get_temp::<f32>(menus_id)).unwrap_or(f32::MAX);
    let title_w = ui
        .painter()
        .layout_no_wrap(
            "Git Herder".into(),
            egui::TextStyle::Body.resolve(ui.style()),
            egui::Color32::WHITE,
        )
        .size()
        .x;
    let fits = ui.max_rect().center().x - title_w / 2.0 - 16.0 > menus_right;
    let title = if fits { "Git Herder" } else { "" };
    let maximized = is_maximized(ui.ctx());
    let active = app.active().filter(|a| *a != DASHBOARD);
    let sidebar = app.store.data.session.sidebar_visible;
    let console = app.store.data.session.bottom_panel_open;
    let theme = app.theme.requested();
    let lang = crate::i18n::language();
    let hc = app.high_contrast;
    let action = show_title_bar(ui, &mut app.icons, title, maximized, |ui| {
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
        let right = ui.min_rect().right();
        ui.ctx().data_mut(|d| d.insert_temp(menus_id, right));
    });
    if let Some(a) = action {
        apply_window_action(ui.ctx(), a);
    }
    cmds
}

/// Title bar: logo + menus on the left, the title centered, window controls flush with
/// the top-right corner. Drawn edge to edge (ignoring the panel's inner margin) so the
/// controls reach the window border, and everything between the menus and the controls
/// drags the window.
fn show_title_bar(
    ui: &mut Ui,
    icons: &mut Icons,
    title: &str,
    maximized: bool,
    left: impl FnOnce(&mut Ui),
) -> Option<WindowAction> {
    use crisol::metrics::{ICON_LARGE, ICON_SMALL, TITLE_HEIGHT};
    use egui::{Align, Layout, Sense, UiBuilder, Vec2};
    let content = ui.ctx().content_rect();
    let rect = egui::Rect::from_min_size(content.min, Vec2::new(content.width(), TITLE_HEIGHT));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(rect));
    ui.set_clip_rect(rect);
    let ui = &mut ui;
    ui.painter().rect_filled(rect, 0.0, ui.visuals().panel_fill);
    let mut action = None;

    let left_edge = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::left_to_right(Align::Center)),
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
                let font = crisol::style::get(ui.ctx()).font(13.0);
                ui.style_mut().text_styles.insert(egui::TextStyle::Button, font);
                let w = &mut ui.visuals_mut().widgets;
                w.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                w.inactive.bg_fill = egui::Color32::TRANSPARENT;
                w.inactive.bg_stroke = egui::Stroke::NONE;
                w.hovered.bg_stroke = egui::Stroke::NONE;
                w.active.bg_stroke = egui::Stroke::NONE;
                ui.add_space(12.0);
                if let Some(tex) = icons.texture(ui.ctx(), "logo") {
                    ui.add(egui::Image::new(&tex).fit_to_exact_size(Vec2::splat(ICON_LARGE)));
                }
                ui.add_space(10.0);
                left(ui);
            },
        )
        .response
        .rect
        .right();

    // Window controls: full bar height, flush with the right edge, no separator.
    let btn = Vec2::new(46.0, TITLE_HEIGHT);
    let mut x = rect.right();
    let controls: [(&str, bool, &str, WindowAction); 3] = [
        ("close", true, t("window.close"), WindowAction::Close),
        (
            if maximized { "restore" } else { "maximize" },
            false,
            if maximized {
                t("window.restore")
            } else {
                t("window.maximize")
            },
            WindowAction::ToggleMaximize,
        ),
        ("minimize", false, t("window.minimize"), WindowAction::Minimize),
    ];
    for (icon, close, tip, act) in controls {
        x -= btn.x;
        let r = egui::Rect::from_min_size(egui::pos2(x, rect.top()), btn);
        let resp = ui.interact(r, ui.scope_id().with(("window-btn", icon)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
        let hovered = resp.hovered() || resp.is_pointer_button_down_on();
        let fill = match (hovered, close) {
            (true, true) => egui::Color32::from_rgb(196, 43, 28),
            (true, false) => ui.visuals().widgets.hovered.weak_bg_fill,
            _ => egui::Color32::TRANSPARENT,
        };
        ui.painter().rect_filled(r, 0.0, fill);
        let color = if hovered && close {
            egui::Color32::WHITE
        } else {
            ui.visuals().text_color()
        };
        icons.paint(ui, icon, r.center(), ICON_SMALL, color);
        if resp.on_hover_text(tip).clicked() {
            action = Some(act);
        }
    }
    let right_edge = x;

    // Drag surface: all free space between the menus and the controls.
    let drag = egui::Rect::from_min_max(
        egui::pos2((left_edge + 4.0).min(right_edge), rect.top()),
        egui::pos2(right_edge, rect.bottom()),
    );
    let resp = ui.interact(drag, ui.scope_id().with("title-drag"), Sense::click_and_drag());
    if resp.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    if resp.double_clicked() {
        action = Some(WindowAction::ToggleMaximize);
    }
    if !title.is_empty() {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            title,
            crisol::style::get(ui.ctx()).font(12.5),
            ui.visuals().text_color(),
        );
    }
    action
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
    cmds.extend(super::banners::repo_banners(app, ui, id));
    let mut left_ratio = 1.0 - app.store.data.session.left_ratio;
    let mut c1 = Vec::new();
    let mut c2 = Vec::new();
    let mut c3 = Vec::new();
    // The panes are drawn one after another; a RefCell lets both closures reach `app`.
    let cell = std::cell::RefCell::new(&mut *app);
    // The right column (metrics + inspector) needs ~440 pt and the graph ~340 pt; a
    // plain ratio squeezed the inspector off-screen at 1024 px. Clamp for display only
    // and persist only what the user drags.
    let (right_min, graph_min) = (440.0_f32, 340.0_f32);
    let width = ui.available_width().max(1.0);
    // Right column: its minimum, or whatever the graph's minimum leaves (never under 45%).
    let right = right_min.min(width - graph_min).max(width * 0.45);
    let graph = graph_min.min(width - right);
    let shown = left_ratio.clamp(right / width, (1.0 - graph / width).max(right / width));
    let before = shown;
    let mut shown = shown;
    let mut moved = crisol::split_panes(
        ui,
        &mut shown,
        |ui| c1 = super::graph::show(&mut cell.borrow_mut(), ui, id),
        |ui| {
            // VS Code–style activity bar on the far right; the selected view fills the
            // rest of the column.
            let full = ui.max_rect();
            let bar = egui::Rect::from_min_max(egui::pos2(full.right() - ACTIVITY_W, full.top()), full.max);
            let content = egui::Rect::from_min_max(full.min, egui::pos2(bar.left() - 1.0, full.bottom()));
            activity_bar(&mut cell.borrow_mut(), ui, bar, id);
            ui.painter().vline(
                bar.left() - 0.5,
                full.y_range(),
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
            let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(content));
            cui.set_clip_rect(content.intersect(ui.clip_rect()));
            // An in-progress conflict always takes over the view.
            let general = {
                let v = cell.borrow_mut();
                let v = v.views.get(&id);
                v.is_some_and(|v| v.tab == crate::state::InspectorTab::General && v.conflict.is_none())
            };
            if general {
                c2 = super::metrics::show(&mut cell.borrow_mut(), &mut cui, id);
            } else {
                c3 = super::inspector::show(&mut cell.borrow_mut(), &mut cui, id);
            }
            ui.advance_cursor_after_rect(full);
        },
    );
    moved &= (shown - before).abs() > f32::EPSILON;
    if moved {
        left_ratio = shown;
    }
    if moved {
        app.store.data.session.left_ratio = 1.0 - left_ratio;
        app.store.mark_dirty();
    }
    cmds.extend(c1);
    cmds.extend(c2);
    cmds.extend(c3);
    cmds
}

const ACTIVITY_W: f32 = 44.0;

/// Icon-only view switcher (General, Changes … Tools). Hover shows the name and a short
/// explanation; the selected view gets an accent bar on its inner edge.
fn activity_bar(app: &mut App, ui: &mut Ui, rect: egui::Rect, id: repo_store::ProjectId) {
    use crate::state::InspectorTab;
    let v = app.view(id);
    let changes = v
        .status
        .as_ref()
        .filter(|s| s.is_dirty())
        .map(|s| s.entries.len());
    let accent = ui.visuals().selection.stroke.color;
    let mut y = rect.top() + 4.0;
    for tab in InspectorTab::ALL {
        let r = egui::Rect::from_min_size(egui::pos2(rect.left(), y), egui::vec2(ACTIVITY_W, 40.0));
        y += 40.0;
        let resp = ui.interact(
            r,
            ui.scope_id().with(("activity", tab.key())),
            egui::Sense::click(),
        );
        let selected = v.tab == tab;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, t(tab.key())));
        if resp.hovered() && !selected {
            ui.painter()
                .rect_filled(r.shrink(3.0), 4.0, ui.visuals().widgets.hovered.weak_bg_fill);
        }
        if selected {
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.min + egui::vec2(0.0, 6.0), egui::vec2(2.0, r.height() - 12.0)),
                1.0,
                accent,
            );
        }
        let color = if selected || resp.hovered() {
            ui.visuals().strong_text_color()
        } else {
            ui.visuals().weak_text_color()
        };
        super::style::paint_icon(ui, tab.icon(), r.center(), 20.0, color);
        if tab == InspectorTab::Changes
            && let Some(n) = changes
        {
            let label = if n > 99 { "99+".to_owned() } else { n.to_string() };
            let font = egui::FontId::proportional(9.0);
            let galley = ui.painter().layout_no_wrap(label, font, egui::Color32::WHITE);
            let size = egui::vec2((galley.size().x + 6.0).max(14.0), 14.0);
            let badge = egui::Rect::from_min_size(egui::pos2(r.center().x + 2.0, r.top() + 5.0), size);
            ui.painter().rect_filled(badge, 7.0, accent);
            ui.painter()
                .galley(badge.center() - galley.size() / 2.0, galley, egui::Color32::WHITE);
        }
        let resp = resp.on_hover_ui(|ui| {
            ui.label(RichText::new(t(tab.key())).strong());
            ui.label(t(tab.hint_key()));
        });
        if resp.clicked() {
            v.tab = tab;
        }
    }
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
                let n = s.staged() + s.unstaged() + s.untracked();
                let key = if n == 1 { "status.change" } else { "status.changes" };
                left.push(StatusItem::new(tf(key, &[&n])));
            }
        }
        if let Some(i) = app.views.get(&id).and_then(|v| v.info.as_ref()) {
            let (sign, tip) = if i.signing.enabled {
                (
                    format!("{} {}", t("status.signing"), i.signing.format),
                    t("status.signing_tip"),
                )
            } else {
                (t("status.unsigned").to_owned(), t("status.unsigned_tip"))
            };
            right.push(StatusItem::new(sign).tooltip(tip));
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
        Some((task, p, label, _)) => {
            let busy = tf("status.queue_busy", &[&p.label(), label, &snap.total_pending()]);
            match snap.progress.iter().find(|(t, _)| t == task) {
                Some((_, line)) => format!("{busy} · {line}"),
                None => busy,
            }
        }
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
        right.push(StatusItem::new(format!(
            "git {}",
            crate::app::git_version_label(g)
        )));
    }
    crisol::show_status_bar(ui, &left, &right);
    let _ = RichText::new("");
    Vec::new()
}
