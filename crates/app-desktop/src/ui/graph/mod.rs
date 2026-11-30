//! Git Graph–style commit graph: virtualized rows (only visible rows are painted),
//! lanes from `git-graph`, Bézier merges, ref badges, toolbar, keyboard navigation and
//! a full context menu.
mod menu;
use crisol::egui::{self, Color32, FontId, Pos2, RichText, Sense, Stroke, Ui, epaint::CubicBezierShape};
use git_core::{Commit, MergeMode, RefLabel, ResetMode};
#[allow(unused_imports)]
pub use menu::*;
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;
use crate::state::{GraphRow, RepoView, WORKTREE_ROW};

const ROW_H: f32 = 24.0;
const LANE_W: f32 = 14.0;
const DOT_R: f32 = 4.5;

fn lane_x(left: f32, lane: u16) -> f32 {
    left + 10.0 + lane as f32 * LANE_W
}

fn lane_color(c: u16, dark: bool) -> Color32 {
    crate::ui::rgb(git_graph::color_rgb(c, dark))
}

fn segment(painter: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
    let stroke = Stroke::new(1.8, color);
    if (a.x - b.x).abs() < 0.5 {
        painter.line_segment([a, b], stroke);
    } else {
        let my = (a.y + b.y) / 2.0;
        painter.add(CubicBezierShape::from_points_stroke(
            [a, Pos2::new(a.x, my), Pos2::new(b.x, my), b],
            false,
            Color32::TRANSPARENT,
            stroke,
        ));
    }
}

fn badge(ui: &mut Ui, text: &str, fill: Color32, outline: bool) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(11.0), Color32::WHITE);
    let size = galley.size() + egui::vec2(8.0, 2.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let color = if outline {
        ui.painter()
            .rect_stroke(rect, 3.0, Stroke::new(1.0, fill), egui::StrokeKind::Inside);
        fill
    } else {
        ui.painter().rect_filled(rect, 3.0, fill);
        if fill.r() as u32 + fill.g() as u32 + fill.b() as u32 > 480 {
            Color32::BLACK
        } else {
            Color32::WHITE
        }
    };
    ui.painter()
        .galley_with_override_text_color(rect.min + egui::vec2(4.0, 1.0), galley, color);
}

fn ref_badges(ui: &mut Ui, c: &Commit, hide_tags: bool, hide_remotes: bool) {
    for r in &c.refs {
        match r {
            RefLabel::HeadBranch(n) => badge(ui, &format!("▶ {n}"), Color32::from_rgb(40, 150, 90), false),
            RefLabel::Head => badge(ui, "HEAD", Color32::from_rgb(200, 80, 60), false),
            RefLabel::Local(n) => badge(ui, n, Color32::from_rgb(66, 133, 244), false),
            RefLabel::Remote(n) if !hide_remotes => badge(ui, n, Color32::from_rgb(120, 144, 156), true),
            RefLabel::Tag(n) if !hide_tags => {
                badge(ui, &format!("🏷 {n}"), Color32::from_rgb(230, 170, 30), false)
            }
            RefLabel::Stash => badge(ui, "stash", Color32::from_gray(120), true),
            _ => {}
        }
    }
}

fn toolbar(v: &mut RepoView, ui: &mut Ui, id: ProjectId, focus_search: bool, cmds: &mut Vec<Cmd>) {
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut v.search)
                .hint_text(t("graph.search"))
                .desired_width(170.0),
        );
        if focus_search {
            r.request_focus();
        }
        let mut reload = false;
        ui.menu_button(t("graph.filters"), |ui| {
            ui.label(t("graph.author"));
            reload |= ui.text_edit_singleline(&mut v.search_author).lost_focus();
            ui.label(t("graph.path"));
            reload |= ui.text_edit_singleline(&mut v.search_path).lost_focus();
            ui.separator();
            reload |= ui
                .checkbox(&mut v.prefs.first_parent, t("graph.first_parent"))
                .changed();
            reload |= ui
                .checkbox(&mut v.prefs.current_branch_only, t("graph.current_only"))
                .changed();
            reload |= ui
                .checkbox(&mut v.prefs.hide_remotes, t("graph.hide_remotes"))
                .changed();
            ui.checkbox(&mut v.prefs.hide_tags, t("graph.hide_tags"));
        });
        let branches: Vec<String> = v
            .info
            .as_ref()
            .map(|i| i.branches.iter().map(|b| b.name.clone()).collect())
            .unwrap_or_default();
        let current = v
            .branch_filter
            .clone()
            .unwrap_or_else(|| t("graph.all_branches").to_owned());
        egui::ComboBox::from_id_salt(("branch-filter", id))
            .selected_text(current)
            .width(130.0)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(v.branch_filter.is_none(), t("graph.all_branches"))
                    .clicked()
                {
                    v.branch_filter = None;
                    reload = true;
                }
                for b in branches {
                    if ui
                        .selectable_label(v.branch_filter.as_deref() == Some(&b), &b)
                        .clicked()
                    {
                        v.branch_filter = Some(b);
                        reload = true;
                    }
                }
            });
        if reload {
            cmds.push(Cmd::ReloadGraph(id));
        }
        if ui.button("⏏").on_hover_text(t("cmd.jump-head")).clicked() {
            cmds.push(Cmd::JumpToHead);
        }
        if ui.button("⟳").on_hover_text(t("cmd.refresh")).clicked() {
            cmds.push(Cmd::Refresh(id));
        }
        if let Some(cmp) = &v.compare {
            ui.label(RichText::new(tf("graph.comparing", &[&&cmp[..cmp.len().min(7)]])).small());
        }
        if v.log_loading {
            ui.spinner();
        }
    });
}

pub fn show(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let focus_search = std::mem::take(&mut app.search_focus);
    let dark = ui.visuals().dark_mode;
    let now = crate::app::now_secs();
    let v = app.view(id);
    toolbar(v, ui, id, focus_search, &mut cmds);
    ui.separator();
    if let Some(e) = &v.log_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    if v.rows.is_empty() {
        let msg = if v.log_loading {
            t("graph.loading")
        } else {
            t("graph.empty")
        };
        ui.centered_and_justified(|ui| ui.label(crate::ui::muted(ui, msg)));
        return cmds;
    }

    // Keyboard navigation while the graph has focus.
    let n = v.rows.len();
    let sel_row = v
        .selected
        .as_deref()
        .and_then(|s| v.rows.iter().position(|r| r.id == s));
    let graph_id = ui.scope_id().with(("graph", id));
    if ui.memory(|m| m.has_focus(graph_id)) {
        let (up, down) = ui.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
            )
        });
        let target = match (sel_row, up, down) {
            (Some(r), true, _) => Some(r.saturating_sub(1)),
            (Some(r), _, true) => Some((r + 1).min(n - 1)),
            (None, _, true) => Some(0),
            _ => None,
        };
        if let Some(r) = target {
            cmds.push(Cmd::SelectCommit(id, v.rows[r].id.clone()));
            v.scroll_to_row = Some(r);
        }
    }

    let graph_w = (v.layout.max_width().max(1) as f32 * LANE_W + 16.0).min(ui.available_width() * 0.4);
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("graph-scroll", id))
        .auto_shrink(false);
    if let Some(r) = v.scroll_to_row.take() {
        area = area.vertical_scroll_offset((r as f32 * ROW_H - ui.available_height() / 2.0).max(0.0));
    }
    let hide_tags = v.prefs.hide_tags;
    let hide_remotes = v.prefs.hide_remotes;
    let out = area.show_rows(ui, ROW_H, n, |ui, range| {
        let mut last = range.start;
        for row in range.clone() {
            last = row;
            let GraphRow { id: oid, commit, .. } = v.rows[row].clone();
            let layout = &v.layout.rows()[row];
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
            let selected = v.selected.as_deref() == Some(oid.as_str());
            let is_compare = v.compare.as_deref() == Some(oid.as_str());
            let matches = v.matches(row);
            if selected {
                ui.painter()
                    .rect_filled(rect, 0.0, ui.visuals().selection.bg_fill);
            } else if is_compare {
                ui.painter().rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, ui.visuals().selection.stroke.color),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, 0.0, ui.visuals().widgets.hovered.weak_bg_fill);
            }
            // Lanes.
            let left = rect.left();
            let (top, mid, bot) = (rect.top(), rect.center().y, rect.bottom());
            let painter = ui.painter_at(egui::Rect::from_min_size(rect.min, egui::vec2(graph_w, ROW_H)));
            for e in &layout.top {
                segment(
                    &painter,
                    Pos2::new(lane_x(left, e.from), top),
                    Pos2::new(lane_x(left, e.to), mid),
                    lane_color(e.color, dark),
                );
            }
            for e in &layout.bottom {
                segment(
                    &painter,
                    Pos2::new(lane_x(left, e.from), mid),
                    Pos2::new(lane_x(left, e.to), bot),
                    lane_color(e.color, dark),
                );
            }
            let center = Pos2::new(lane_x(left, layout.lane), mid);
            let nc = lane_color(layout.color, dark);
            if commit.is_none() {
                painter.circle_stroke(center, DOT_R, Stroke::new(2.0, nc));
            } else if layout.is_merge {
                painter.circle_filled(center, DOT_R, ui.visuals().panel_fill);
                painter.circle_stroke(center, DOT_R, Stroke::new(2.0, nc));
            } else {
                painter.circle_filled(center, DOT_R, nc);
            }
            // Text columns.
            let text_rect = egui::Rect::from_min_max(egui::pos2(left + graph_w, top), rect.max);
            let alpha = if matches { 1.0 } else { 0.35 };
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
                    ui.multiply_opacity(alpha);
                    match commit.and_then(|i| v.commits.get(i)) {
                        None => {
                            let s = v.status.as_ref();
                            let n = s.map(|s| s.entries.len()).unwrap_or(0);
                            ui.label(RichText::new(tf("graph.uncommitted", &[&n])).italics().strong());
                        }
                        Some(c) => {
                            ref_badges(ui, c, hide_tags, hide_remotes);
                            ui.add(egui::Label::new(&c.summary).truncate());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(crate::ui::muted(ui, crate::ui::relative_time(c.author_time, now)));
                                ui.label(crate::ui::muted(ui, &c.author_name));
                                ui.label(RichText::new(c.short()).monospace().weak());
                            });
                        }
                    }
                },
            );
            if resp.clicked() {
                ui.memory_mut(|m| m.request_focus(graph_id));
                cmds.push(Cmd::SelectCommit(id, oid.clone()));
            }
            if let Some(c) = commit.and_then(|i| v.commits.get(i)) {
                let c = c.clone();
                resp.on_hover_text(format!(
                    "{}\n{} <{}>\n{}",
                    c.oid,
                    c.author_name,
                    c.author_email,
                    crate::ui::date(c.author_time)
                ))
                .context_menu(|ui| context_menu(ui, id, v, &c, &mut cmds));
            } else if oid == WORKTREE_ROW {
                resp.context_menu(|ui| {
                    if ui.button(t("cmd.stage_all")).clicked() {
                        cmds.push(Cmd::Git(id, GitOp::StageAll));
                        ui.close();
                    }
                    if ui.button(t("cmd.stash")).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::StashPush {
                                message: None,
                                include_untracked: true,
                                paths: Vec::new(),
                            },
                        ));
                        ui.close();
                    }
                });
            }
        }
        last
    });
    // Paged loading: ask for the next block when the last rows become visible.
    let v = app.view(id);
    if out.inner + 50 >= n && !v.log_loading && !v.log_done {
        cmds.push(Cmd::LoadMore(id));
    }
    v.prefs.scroll_row = (out.state.unclamped_offset().y / ROW_H) as usize;
    cmds
}
