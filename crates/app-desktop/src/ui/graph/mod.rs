//! Git Graph–style commit graph: virtualized rows (only visible rows are painted),
//! lanes from `git-graph`, Bézier merges, ref badges, toolbar, keyboard navigation and
//! a full context menu.
mod inline;
mod menu;
mod table;
use crisol::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Ui, epaint::CubicBezierShape};
use git_core::{Commit, MergeMode, RefLabel, ResetMode};
#[allow(unused_imports)]
pub use menu::*;
use repo_store::ProjectId;
pub use table::show;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;
use crate::state::{GraphRow, RepoView, WORKTREE_ROW};

const ROW_H: f32 = 26.0;
/// Height of the details unfolded under the selected commit.
const DETAIL_H: f32 = 210.0;
/// Right-hand columns (hash, author, date), fixed so rows line up.
const COL_HASH: f32 = 64.0;
const COL_AUTHOR: f32 = 128.0;
const COL_DATE: f32 = 88.0;
/// Narrowest the summary may get before the table scrolls sideways.
const SUMMARY_MIN: f32 = 220.0;
const LANE_W: f32 = 14.0;
const DOT_R: f32 = 4.5;

pub(super) fn lane_x(left: f32, lane: u16) -> f32 {
    left + crate::ui::style::PANEL_X as f32 + 4.0 + lane as f32 * LANE_W
}

pub(super) fn lane_color(c: u16, dark: bool) -> Color32 {
    crate::ui::rgb(git_graph::color_rgb(c, dark))
}

pub(super) fn segment(painter: &egui::Painter, a: Pos2, b: Pos2, color: Color32) {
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
pub(super) fn ref_badges(ui: &mut Ui, c: &Commit, hide_tags: bool, hide_remotes: bool) {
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

pub(super) fn toolbar(v: &mut RepoView, ui: &mut Ui, id: ProjectId, focus_search: bool, cmds: &mut Vec<Cmd>) {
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
            ui.separator();
            show(ui, &mut v.prefs.no_inline_details, "graph.inline_details");
        });
        ui.toggle_value(&mut v.prefs.compact, t("graph.compact"));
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
