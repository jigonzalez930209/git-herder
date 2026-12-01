//! Git Graph–style commit graph: virtualized rows (only visible rows are painted),
//! lanes from `git-graph`, Bézier merges, ref badges, toolbar, keyboard navigation and
//! a full context menu.
mod menu;
use crisol::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Ui, epaint::CubicBezierShape};
use git_core::{Commit, MergeMode, RefLabel, ResetMode};
#[allow(unused_imports)]
pub use menu::*;
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;
use crate::state::{GraphRow, RepoView, WORKTREE_ROW};

const ROW_H: f32 = 26.0;
/// Right-hand columns (hash, author, date), fixed so rows line up.
const COL_HASH: f32 = 64.0;
const COL_AUTHOR: f32 = 128.0;
const COL_DATE: f32 = 88.0;
/// Row widths (after the lanes) under which the author / hash columns are dropped.
const NARROW_AUTHOR: f32 = 420.0;
const NARROW_HASH: f32 = 280.0;
const LANE_W: f32 = 14.0;
const DOT_R: f32 = 4.5;

fn lane_x(left: f32, lane: u16) -> f32 {
    left + crate::ui::style::PANEL_X as f32 + 4.0 + lane as f32 * LANE_W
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

/// Ref badges of a commit: icon + name, colour never the only signal.
fn ref_badges(ui: &mut Ui, c: &Commit, hide_tags: bool, hide_remotes: bool) {
    use crate::ui::style::{BadgeKind, badge};
    ui.spacing_mut().item_spacing.x = 4.0;
    for r in &c.refs {
        match r {
            RefLabel::HeadBranch(n) => {
                badge(
                    ui,
                    Some("git-branch"),
                    n,
                    Color32::from_rgb(46, 160, 67),
                    BadgeKind::Solid,
                );
            }
            RefLabel::Head => {
                badge(
                    ui,
                    Some("crosshair"),
                    "HEAD",
                    Color32::from_rgb(207, 34, 46),
                    BadgeKind::Solid,
                );
            }
            RefLabel::Local(n) => {
                badge(
                    ui,
                    Some("git-branch"),
                    n,
                    Color32::from_rgb(9, 105, 218),
                    BadgeKind::Soft,
                );
            }
            RefLabel::Remote(n) if !hide_remotes => {
                badge(
                    ui,
                    Some("cloud"),
                    n,
                    Color32::from_rgb(110, 119, 129),
                    BadgeKind::Outline,
                );
            }
            RefLabel::Tag(n) if !hide_tags => {
                badge(
                    ui,
                    Some("tag"),
                    n,
                    Color32::from_rgb(191, 135, 0),
                    BadgeKind::Soft,
                );
            }
            RefLabel::Stash => {
                badge(
                    ui,
                    Some("archive"),
                    "stash",
                    Color32::from_rgb(110, 119, 129),
                    BadgeKind::Outline,
                );
            }
            _ => {}
        }
    }
    ui.spacing_mut().item_spacing.x = crate::ui::style::ITEM_X;
}

fn toolbar(v: &mut RepoView, ui: &mut Ui, id: ProjectId, focus_search: bool, cmds: &mut Vec<Cmd>) {
    // Wraps on a narrow pane instead of widening it.
    ui.horizontal_wrapped(|ui| {
        let search_w = (ui.available_width() - 300.0).clamp(90.0, 170.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut v.search)
                .hint_text(t("graph.search"))
                .desired_width(search_w),
        );
        if focus_search {
            r.request_focus();
        }
        let mut reload = false;
        let filters = crate::ui::style::icon_text_button(ui, "filter", t("graph.filters"));
        egui::Popup::menu(&filters).show(|ui| {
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
            reload |= ui
                .checkbox(&mut v.prefs.stable_colors, t("graph.stable_colors"))
                .changed();
            ui.separator();
            ui.label(t("graph.columns"));
            let show = |ui: &mut Ui, hidden: &mut bool, key: &str| {
                let mut on = !*hidden;
                if ui.checkbox(&mut on, t(key)).changed() {
                    *hidden = !on;
                }
            };
            show(ui, &mut v.prefs.hide_hash, "graph.col_hash");
            show(ui, &mut v.prefs.hide_author, "graph.col_author");
            show(ui, &mut v.prefs.hide_date, "graph.col_date");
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
        let combo = egui::ComboBox::from_id_salt(("branch-filter", id))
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
        crate::ui::style::a11y_name(ui.ctx(), combo.response.id, t("graph.branch_filter"));
        if reload {
            cmds.push(Cmd::ReloadGraph(id));
        }
        if crate::ui::style::icon_button(ui, "locate-fixed", t("cmd.jump-head")) {
            cmds.push(Cmd::JumpToHead);
        }
        if crate::ui::style::icon_button(ui, "refresh-cw", t("cmd.refresh")) {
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
    crate::ui::style::panel(ui, |ui| toolbar(v, ui, id, focus_search, &mut cmds));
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
    // Clicking a row gives the graph keyboard focus; clicking elsewhere takes it away.
    let graph_rect = ui.available_rect_before_wrap();
    if ui.input(|i| i.pointer.any_pressed()) && !ui.rect_contains_pointer(graph_rect) {
        v.graph_focused = false;
    }
    let field_focused = ui.memory(|m| m.focused().is_some()) && ui.ctx().egui_wants_keyboard_input();
    if v.graph_focused && !field_focused {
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

    let graph_w = (v.layout.max_width().max(1) as f32 * LANE_W + crate::ui::style::PANEL_X as f32 + 16.0)
        .min(ui.available_width() * 0.4);
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("graph-scroll", id))
        .auto_shrink(false);
    if let Some(r) = v.scroll_to_row.take() {
        area = area.vertical_scroll_offset((r as f32 * ROW_H - ui.available_height() / 2.0).max(0.0));
    }
    let hide_tags = v.prefs.hide_tags;
    let hide_remotes = v.prefs.hide_remotes;
    // Narrow pane: drop the author, then the hash column (as if hidden by hand), so the
    // rows never grow wider than the pane and push the right column off-screen.
    let avail = ui.available_width() - graph_w;
    let (hide_hash, hide_author, hide_date) = (
        v.prefs.hide_hash || avail < NARROW_HASH,
        v.prefs.hide_author || avail < NARROW_AUTHOR,
        v.prefs.hide_date,
    );
    // No gap between rows, or the lane lines are drawn in dashes.
    let spacing_y = std::mem::replace(&mut ui.spacing_mut().item_spacing.y, 0.0);
    let out = area.show_rows(ui, ROW_H, n, |ui, range| {
        let mut last = range.start;
        for row in range.clone() {
            last = row;
            let GraphRow { id: oid, commit, .. } = v.rows[row].clone();
            let layout = &v.layout.rows()[row];
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
            let selected = v.selected.as_deref() == Some(oid.as_str());
            // Painted rows are invisible to screen readers: describe the commit.
            let a11y = match commit.and_then(|i| v.commits.get(i)) {
                Some(c) => {
                    let refs: Vec<&str> = c.refs.iter().map(|r| r.name()).collect();
                    let refs = if refs.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", refs.join(", "))
                    };
                    format!("{}{refs}, {}, {}", c.summary, c.short(), c.author_name)
                }
                None => tf(
                    "graph.uncommitted",
                    &[&v.status.as_ref().map(|s| s.entries.len()).unwrap_or(0)],
                ),
            };
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, &a11y));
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
            let text_rect = egui::Rect::from_min_max(egui::pos2(left + graph_w + 4.0, top), rect.max);
            let alpha = if matches { 1.0 } else { 0.35 };
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                |ui| {
                    ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));
                    // Selectable labels would sit on top of the row and take its clicks
                    // (I-beam cursor, nothing happens): the whole row is the click target.
                    ui.style_mut().interaction.selectable_labels = false;
                    ui.multiply_opacity(alpha);
                    match commit.and_then(|i| v.commits.get(i)) {
                        None => {
                            let s = v.status.as_ref();
                            let n = s.map(|s| s.entries.len()).unwrap_or(0);
                            ui.label(RichText::new(tf("graph.uncommitted", &[&n])).italics().strong());
                        }
                        Some(c) => {
                            if !c.refs.is_empty() {
                                ref_badges(ui, c, hide_tags, hide_remotes);
                            }
                            // Fixed right columns; the summary takes what is left.
                            let shown = [
                                (!hide_hash, COL_HASH),
                                (!hide_author, COL_AUTHOR),
                                (!hide_date, COL_DATE),
                            ];
                            let cols: f32 =
                                shown.iter().filter(|c| c.0).map(|c| c.1 + 12.0).sum::<f32>() + 4.0;
                            let summary_w = (ui.available_width() - cols).max(40.0);
                            crate::ui::style::cell(ui, summary_w, RichText::new(&c.summary));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                ui.add_space(4.0);
                                let weak = ui.visuals().weak_text_color();
                                let date = crate::ui::relative_time(c.author_time, now);
                                if !hide_date {
                                    crate::ui::style::cell(ui, COL_DATE, RichText::new(date).color(weak));
                                }
                                if !hide_author {
                                    crate::ui::style::cell(
                                        ui,
                                        COL_AUTHOR,
                                        RichText::new(&c.author_name).color(weak),
                                    );
                                }
                                if !hide_hash {
                                    crate::ui::style::cell(
                                        ui,
                                        COL_HASH,
                                        RichText::new(c.short()).monospace().color(weak),
                                    );
                                }
                            });
                        }
                    }
                },
            );
            if resp.clicked() {
                v.graph_focused = true;
                // The row must not keep egui focus, or ↑/↓ would move focus instead.
                ui.memory_mut(|m| m.surrender_focus(resp.id));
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
    ui.spacing_mut().item_spacing.y = spacing_y;
    // Paged loading: ask for the next block when the last rows become visible.
    let v = app.view(id);
    if out.inner + 50 >= n && !v.log_loading && !v.log_done {
        cmds.push(Cmd::LoadMore(id));
    }
    v.prefs.scroll_row = (out.state.unclamped_offset().y / ROW_H) as usize;
    cmds
}
