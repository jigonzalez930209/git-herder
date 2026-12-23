//! Multi-repository sidebar: groups, per-project colour, sync dots, dirty highlight,
//! in-progress badges, filter toggles, drag & drop and context menus.
use crisol::egui::{self, Color32, RichText, Sense, Ui};
use repo_store::{GroupId, Project, ProjectId};

use crate::app::{App, BulkScope, Cmd};
use crate::i18n::{t, tf};
use crate::state::RepoView;

/// Preset colours offered in the colour picker.
pub const PALETTE: [[u8; 3]; 12] = [
    [66, 133, 244],
    [52, 168, 83],
    [251, 140, 0],
    [234, 67, 53],
    [171, 71, 188],
    [0, 172, 193],
    [124, 179, 66],
    [255, 202, 40],
    [236, 64, 122],
    [92, 107, 192],
    [141, 110, 99],
    [120, 144, 156],
];

/// Does `p` pass the sidebar filter?
pub fn visible(f: &crate::app::SidebarState, p: &Project, v: Option<&RepoView>) -> bool {
    let q = f.filter.trim().to_lowercase();
    if !q.is_empty()
        && !p.name.to_lowercase().contains(&q)
        && !p.path.to_string_lossy().to_lowercase().contains(&q)
    {
        return false;
    }
    if f.group_filter.is_some() && p.group != f.group_filter {
        return false;
    }
    let st = v.and_then(|v| v.status.as_ref());
    if f.dirty_only && !st.is_some_and(|s| s.is_dirty()) {
        return false;
    }
    if f.ahead_only && !st.is_some_and(|s| s.ahead > 0) {
        return false;
    }
    if f.behind_only && !st.is_some_and(|s| s.behind > 0) {
        return false;
    }
    true
}

fn project_row(
    app: &App,
    ui: &mut Ui,
    p: &Project,
    cmds: &mut Vec<Cmd>,
    drop_target: &mut Option<(ProjectId, Option<GroupId>)>,
) {
    let v = app.views.get(&p.id);
    let st = v.and_then(|v| v.status.as_ref());
    let active = app.active() == Some(p.id);
    let missing = v.is_some_and(|v| v.missing);
    let color = crate::ui::rgb(p.color);
    let row_h = 38.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    if active {
        painter.rect_filled(rect, 3.0, ui.visuals().selection.bg_fill.gamma_multiply(0.6));
    } else if resp.hovered() {
        painter.rect_filled(rect, 3.0, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    // Colour stripe.
    painter.rect_filled(
        egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 4.0), egui::vec2(3.0, row_h - 8.0)),
        1.0,
        color,
    );
    let text = ui.visuals().text_color();
    let weak = ui.visuals().weak_text_color();
    let dirty = st.is_some_and(|s| s.is_dirty());
    let name_font = egui::FontId::proportional(13.0);
    let mut name = p.name.clone();
    if p.favorite {
        name = format!("★ {name}");
    }
    // Right side badges first so text clips cleanly before them.
    let mut x = rect.right() - 6.0;
    let mut badge = |s: String, c: Color32| {
        let g = painter.layout_no_wrap(s, egui::FontId::proportional(11.0), Color32::WHITE);
        let w = g.size().x + 8.0;
        let r = egui::Rect::from_min_size(egui::pos2(x - w, rect.min.y + 5.0), egui::vec2(w, 15.0));
        painter.rect_filled(r, 7.0, c);
        painter.galley(
            crate::ui::style::optical_text_pos(&painter, r, &g),
            g,
            Color32::WHITE,
        );
        x -= w + 3.0;
    };
    if let Some(s) = st {
        if let Some(op) = s.operation {
            badge(crate::ops::progress_text(op), Color32::from_rgb(200, 60, 60));
        }
        if s.behind > 0 {
            badge(format!("⬇{}", s.behind), Color32::from_rgb(90, 120, 200));
        }
        if s.ahead > 0 {
            badge(format!("•⬆{}", s.ahead), Color32::from_rgb(40, 150, 90));
        }
        if s.stash_count > 0 {
            badge(format!("⎘{}", s.stash_count), Color32::from_gray(110));
        }
    }
    if v.is_some_and(|v| v.running_ops > 0) {
        badge("⟳".into(), Color32::from_gray(120));
    }
    let text_clip =
        egui::Rect::from_min_max(rect.min, egui::pos2((x - 4.0).max(rect.min.x + 20.0), rect.max.y))
            .intersect(painter.clip_rect());
    let text_painter = painter.with_clip_rect(text_clip);
    let name_color = if missing {
        ui.visuals().error_fg_color
    } else if dirty {
        ui.visuals().warn_fg_color
    } else {
        text
    };
    text_painter.text(
        rect.min + egui::vec2(12.0, 4.0),
        egui::Align2::LEFT_TOP,
        &name,
        name_font,
        name_color,
    );
    let line2 = match (st, missing) {
        (_, true) => t("sidebar.missing").to_owned(),
        (Some(s), _) => {
            let branch = if s.unborn {
                t("status.unborn").to_owned()
            } else {
                s.branch
                    .clone()
                    .unwrap_or_else(|| t("status.detached").to_owned())
            };
            if dirty {
                tf("sidebar.branch_dirty", &[&branch, &s.entries.len()])
            } else {
                branch
            }
        }
        (None, _) => "…".to_owned(),
    };
    text_painter.text(
        rect.min + egui::vec2(12.0, 21.0),
        egui::Align2::LEFT_TOP,
        line2,
        egui::FontId::proportional(11.0),
        weak,
    );

    let mut tip = p.path.display().to_string();
    if let Some(s) = st {
        tip += &format!(
            "\n{}",
            tf(
                "sidebar.tooltip",
                &[&s.staged(), &s.unstaged(), &s.untracked(), &s.ahead, &s.behind]
            )
        );
    }
    // Painted text is invisible to screen readers: expose name + state to AccessKit.
    let a11y = format!(
        "{}{}",
        p.name,
        if dirty {
            format!(", {}", t("sidebar.f_dirty"))
        } else {
            String::new()
        }
    );
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &a11y));
    let resp = resp.on_hover_text(tip);
    if resp.clicked() {
        cmds.push(Cmd::OpenTab(p.id));
    }
    if resp.drag_started() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("sidebar-drag"), p.id));
    }
    let dragging: Option<ProjectId> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("sidebar-drag")));
    if dragging.is_some_and(|d| d != p.id) && ui.rect_contains_pointer(rect) {
        painter.hline(
            rect.x_range(),
            rect.top(),
            egui::Stroke::new(2.0, ui.visuals().selection.stroke.color),
        );
        *drop_target = Some((p.id, p.group));
    }
    resp.context_menu(|ui| {
        if missing && ui.button(t("sidebar.locate")).clicked() {
            cmds.push(Cmd::LocateProject(p.id));
            ui.close();
        }
        if ui.button(t("sidebar.open")).clicked() {
            cmds.push(Cmd::OpenTab(p.id));
            ui.close();
        }
        if ui.button(t("cmd.refresh")).clicked() {
            cmds.push(Cmd::Refresh(p.id));
            ui.close();
        }
        if ui.button(t("cmd.terminal")).clicked() {
            cmds.push(Cmd::NewTerminal(p.id));
            ui.close();
        }
        if ui.button(t("sidebar.reveal")).clicked() {
            cmds.push(Cmd::Reveal(p.path.clone()));
            ui.close();
        }
        if ui.button(t("sidebar.open_editor")).clicked() {
            cmds.push(Cmd::OpenInEditor(p.path.clone()));
            ui.close();
        }
        if ui.button(t("sidebar.copy_path")).clicked() {
            cmds.push(Cmd::CopyText(p.path.display().to_string()));
            ui.close();
        }
        if ui.button(t("repo_settings.open")).clicked() {
            cmds.push(Cmd::RepoSettings(Some(p.id)));
            ui.close();
        }
        crate::ui::plugin_menu(ui, p.id, plugin_host::When::Repo, &Default::default(), cmds);
        ui.separator();
        let fav = if p.favorite {
            t("sidebar.unfavorite")
        } else {
            t("sidebar.favorite")
        };
        if ui.button(fav).clicked() {
            cmds.push(Cmd::ToggleFavorite(p.id));
            ui.close();
        }
        if ui.button(t("sidebar.rename")).clicked() {
            cmds.push(Cmd::RenameProject(p.id));
            ui.close();
        }
        ui.menu_button(t("sidebar.color"), |ui| {
            egui::Grid::new(("colors", p.id)).show(ui, |ui| {
                for (i, c) in PALETTE.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::click());
                    ui.painter().rect_filled(r, 3.0, crate::ui::rgb(*c));
                    if *c == p.color {
                        ui.painter().rect_stroke(
                            r,
                            3.0,
                            egui::Stroke::new(2.0, ui.visuals().text_color()),
                            egui::StrokeKind::Outside,
                        );
                    }
                    if resp.clicked() {
                        cmds.push(Cmd::SetColor(p.id, *c));
                        ui.close();
                    }
                    if i % 6 == 5 {
                        ui.end_row();
                    }
                }
            });
        });
        ui.menu_button(t("sidebar.move_to_group"), |ui| {
            if ui
                .selectable_label(p.group.is_none(), t("sidebar.ungrouped"))
                .clicked()
            {
                cmds.push(Cmd::MoveToGroup(p.id, None));
                ui.close();
            }
            for g in &app.store.data.groups {
                if ui.selectable_label(p.group == Some(g.id), &g.name).clicked() {
                    cmds.push(Cmd::MoveToGroup(p.id, Some(g.id)));
                    ui.close();
                }
            }
        });
        // Git's own ownership check: add the folder to `safe.directory` (shown and run in
        // the terminal, like the banner). Trusting the repository's config is separate.
        if v.is_some_and(|v| v.failure == Some(git_core::FailureKind::DubiousOwnership))
            && ui.button(t("sidebar.trust")).clicked()
        {
            let cmd = format!(
                "git config --global --add safe.directory {}",
                crate::ops::shell_quote(&p.path.display().to_string())
            );
            cmds.push(Cmd::RunInTerminal(p.id, cmd));
            ui.close();
        }
        ui.separator();
        // Asked twice: the repository's settings (colour, group, trust) go with it.
        let remove = RichText::new(t("sidebar.remove")).color(ui.visuals().error_fg_color);
        ui.menu_button(remove, |ui| {
            ui.label(crate::ui::muted(ui, t("sidebar.remove_hint")));
            if ui.button(t("sidebar.remove_confirm")).clicked() {
                cmds.push(Cmd::RemoveProject(p.id));
                ui.close();
            }
        });
    });

    // Worktrees of the active project, indented.
    if active && let Some(info) = v.and_then(|v| v.info.as_ref()) {
        for w in info.worktrees.iter().filter(|w| !w.is_main) {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                let label = format!(
                    "{} — {}",
                    w.branch.as_deref().unwrap_or("detached"),
                    w.path.display()
                );
                let r = ui.add(
                    egui::Label::new(RichText::new(label).small())
                        .truncate()
                        .sense(Sense::click()),
                );
                if r.on_hover_text(t("sidebar.open_worktree")).clicked() {
                    cmds.push(Cmd::OpenWorktree(w.path.clone()));
                }
            });
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(8, crate::ui::style::PANEL_Y))
        .show(ui, |ui| show_inner(app, ui))
        .inner
}

fn show_inner(app: &mut App, ui: &mut Ui) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let has_report = app.bulk_report.is_some();
    // Buttons first (right to left), then the title truncated to the space left, so a
    // narrow sidebar never pushes the buttons out or overlaps them.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui::style::icon_button(ui, "plus", t("cmd.add-repo")) {
                cmds.push(Cmd::AddRepository);
            }
            crate::ui::style::icon_menu(ui, "ellipsis", t("sync.more"), |ui| {
                for (k, c) in [
                    ("cmd.add-repo", Cmd::AddRepository),
                    ("cmd.scan", Cmd::ScanFolder),
                    ("cmd.clone", Cmd::CloneDialog),
                    ("cmd.new_group", Cmd::NewGroup),
                    ("cmd.dashboard", Cmd::OpenDashboard),
                    ("cmd.refresh-all", Cmd::RefreshAll),
                ] {
                    if crate::ui::read_only::cmd_button(ui, t(k), &c).clicked() {
                        cmds.push(c);
                        ui.close();
                    }
                }
            });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(t("sidebar.title")).strong()).truncate());
            });
        });
    });
    let views = app.store.data.saved_views.clone();
    let f = &mut app.sidebar;
    let mut filter_edited = ui
        .add(
            egui::TextEdit::singleline(&mut f.filter)
                .hint_text(t("sidebar.filter"))
                .desired_width(f32::INFINITY),
        )
        .changed();
    ui.horizontal_wrapped(|ui| {
        filter_edited |= ui.toggle_value(&mut f.dirty_only, t("sidebar.f_dirty")).changed();
        filter_edited |= ui.toggle_value(&mut f.ahead_only, t("sidebar.f_ahead")).changed();
        filter_edited |= ui
            .toggle_value(&mut f.behind_only, t("sidebar.f_behind"))
            .changed();
        crate::ui::sidebar_views::menu(ui, &views, &mut cmds);
    });
    if filter_edited {
        f.active_view = None;
    }
    crate::ui::sidebar_views::active_chip(ui, f.active_view.as_deref(), &mut cmds);
    ui.separator();

    let mut groups = app.store.data.groups.clone();
    groups.sort_by_key(|g| g.order);
    let mut projects = app.store.data.projects.clone();
    projects.sort_by_key(|p| (!p.favorite, p.order));
    let mut drop_target = None;
    if projects.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| {
            ui.label(crate::ui::muted(ui, t("sidebar.empty")));
            if ui.button(t("cmd.add-repo")).clicked() {
                cmds.push(Cmd::AddRepository);
            }
            if ui.button(t("cmd.scan")).clicked() {
                cmds.push(Cmd::ScanFolder);
            }
            if crate::ui::read_only::git_button(ui, t("cmd.clone")).clicked() {
                cmds.push(Cmd::CloneDialog);
            }
        });
        return cmds;
    }
    egui::ScrollArea::vertical()
        .id_salt("sidebar")
        .auto_shrink(false)
        .show(ui, |ui| {
            let sections: Vec<(Option<&repo_store::Group>, Vec<&Project>)> = groups
                .iter()
                .map(|g| {
                    (
                        Some(g),
                        projects.iter().filter(|p| p.group == Some(g.id)).collect(),
                    )
                })
                .chain(std::iter::once((
                    None,
                    projects
                        .iter()
                        .filter(|p| p.group.is_none() || !groups.iter().any(|g| Some(g.id) == p.group))
                        .collect(),
                )))
                .collect();
            for (g, members) in sections {
                let shown: Vec<&Project> = members
                    .into_iter()
                    .filter(|p| visible(&app.sidebar, p, app.views.get(&p.id)))
                    .collect();
                if let Some(g) = g {
                    let arrow = if g.collapsed { "⊞" } else { "⊟" };
                    let r = ui.add(
                        egui::Label::new(
                            RichText::new(format!("{arrow} {}  ({})", g.name, shown.len())).strong(),
                        )
                        .sense(Sense::click()),
                    );
                    if r.clicked() {
                        cmds.push(Cmd::ToggleGroup(g.id));
                    }
                    let dragging: Option<ProjectId> =
                        ui.ctx().data(|d| d.get_temp(egui::Id::unique("sidebar-drag")));
                    if dragging.is_some() && ui.rect_contains_pointer(r.rect) {
                        drop_target = Some((u64::MAX, Some(g.id)));
                    }
                    r.context_menu(|ui| {
                        if ui.button(t("sidebar.rename_group")).clicked() {
                            cmds.push(Cmd::RenameGroup(g.id));
                            ui.close();
                        }
                        if ui.button(t("sidebar.delete_group")).clicked() {
                            cmds.push(Cmd::DeleteGroup(g.id));
                            ui.close();
                        }
                        ui.separator();
                        ui.menu_button(t("bulk.menu_group"), |ui| {
                            crate::ui::dialogs::bulk_menu(ui, BulkScope::Group(g.id), has_report, &mut cmds);
                        });
                    });
                    if g.collapsed {
                        continue;
                    }
                } else if !app.store.data.groups.is_empty() && !shown.is_empty() {
                    ui.label(RichText::new(t("sidebar.ungrouped")).strong());
                }
                for p in shown {
                    project_row(app, ui, p, &mut cmds, &mut drop_target);
                }
                ui.add_space(4.0);
            }
        });

    // Finish drag & drop: reorder before the target row and adopt its group.
    let dragging: Option<ProjectId> = ui.ctx().data(|d| d.get_temp(egui::Id::unique("sidebar-drag")));
    if let Some(src) = dragging {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if ui.input(|i| i.pointer.any_released()) {
            ui.ctx()
                .data_mut(|d| d.remove::<ProjectId>(egui::Id::unique("sidebar-drag")));
            if let Some((target, group)) = drop_target {
                let src_group = app.store.project(src).and_then(|p| p.group);
                if group != src_group {
                    cmds.push(Cmd::MoveToGroup(src, group));
                }
                if target != u64::MAX && target != src {
                    cmds.push(Cmd::Reorder(src, target));
                }
            }
        }
    }
    cmds
}
