//! Git Graph–style commit graph: virtualized rows (only visible rows are painted),
//! lanes from `git-graph`, Bézier merges, ref badges, toolbar, keyboard navigation and
//! a full context menu.
pub mod dnd;
mod header;
mod inline;
mod menu;
pub mod navigate;
mod rows;
mod sync;
mod table;
use crisol::egui::{self, Color32, Pos2, RichText, Sense, Stroke, Ui, epaint::CubicBezierShape};
use git_core::{Commit, MergeMode, PullStrategy, RefLabel, ResetMode};
#[allow(unused_imports)]
pub use menu::*;
use repo_store::ProjectId;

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
/// Narrowest the badges + summary area may get before the table scrolls sideways.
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

pub(super) fn toolbar(
    v: &mut RepoView,
    ui: &mut Ui,
    id: ProjectId,
    focus_search: bool,
    pull: PullStrategy,
    cmds: &mut Vec<Cmd>,
) {
    // Wraps on a narrow pane instead of widening it.
    ui.horizontal_wrapped(|ui| {
        let narrow = ui.available_width() < 620.0;
        if narrow {
            ui.spacing_mut().item_spacing.x = 3.0;
        }
        let search_w = (ui.available_width() - 430.0).clamp(80.0, 260.0);
        let r = ui.add(
            egui::TextEdit::singleline(&mut v.search)
                .hint_text(t("graph.search_short"))
                .desired_width(search_w),
        );
        let r = r.on_hover_text(format!("{}\n{}", t("graph.search"), t("graph.search_loaded")));
        crate::ui::style::a11y_name(ui.ctx(), r.id, t("graph.search"));
        if focus_search {
            r.request_focus();
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !v.search.trim().is_empty() {
            let found = navigate::find(v, &v.search).or_else(|| {
                let start = v
                    .selected
                    .as_deref()
                    .and_then(|s| v.rows.iter().position(|row| row.id == s))
                    .map_or(0, |i| i + 1);
                let n = v.rows.len();
                (0..n).map(|off| (start + off) % n).find(|&i| v.matches(i))
            });
            match found {
                Some(row) => {
                    cmds.push(Cmd::SelectCommit(id, v.rows[row].id.clone()));
                    v.scroll_to_row = Some(row);
                }
                None => cmds.push(Cmd::Toast(tf("graph.goto_missing", &[&v.search]))),
            }
        }
        let mut reload = false;
        let active_filters = usize::from(!v.search_author.trim().is_empty())
            + usize::from(!v.search_path.trim().is_empty())
            + usize::from(v.prefs.first_parent)
            + usize::from(v.prefs.current_branch_only)
            + usize::from(v.prefs.hide_remotes)
            + usize::from(v.prefs.hide_tags)
            + usize::from(v.prefs.collapse_merged)
            + usize::from(v.branch_filter.is_some());
        let filters_label = if active_filters > 0 {
            format!("{} ({active_filters})", t("graph.filters"))
        } else {
            t("graph.filters").to_owned()
        };
        let short = match active_filters {
            0 => String::new(),
            n => n.to_string(),
        };
        let shown = if narrow { &short } else { &filters_label };
        let filters =
            crate::ui::style::icon_text_button(ui, "filter", shown).on_hover_text(t("graph.filters"));
        crate::ui::style::a11y_name(ui.ctx(), filters.id, &filters_label);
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
            if active_filters > 0 {
                ui.separator();
                if ui.button(t("output.clear")).clicked() {
                    v.search_author.clear();
                    v.search_path.clear();
                    v.prefs.first_parent = false;
                    v.prefs.current_branch_only = false;
                    v.prefs.hide_remotes = false;
                    v.prefs.hide_tags = false;
                    v.prefs.collapse_merged = false;
                    v.branch_filter = None;
                    reload = true;
                }
            }
        });
        if crate::ui::style::icon_toggle_button(
            ui,
            "list-collapse",
            v.prefs.compact,
            t("graph.compact"),
            t("graph.compact"),
        ) {
            v.prefs.compact = !v.prefs.compact;
        }
        // Merged branches folded into their merge commit (first-parent history).
        let collapse_tip = format!(
            "{}\n{}",
            t("graph.collapse_merged"),
            t("graph.collapse_merged_hint")
        );
        if crate::ui::style::icon_toggle_button(
            ui,
            "git-merge",
            v.prefs.collapse_merged,
            t("graph.collapse_merged"),
            &collapse_tip,
        ) {
            v.prefs.collapse_merged = !v.prefs.collapse_merged;
            reload = true;
        }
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
            .width(if narrow { 85.0 } else { 105.0 })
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
        crate::ui::read_only::git_scope(ui, |ui| sync::sync_buttons(ui, v, id, pull, cmds));
        if let Some(b) = v.prefs.focus_branch.clone()
            && ui
                .button(tf("graph.focus_on", &[&b]))
                .on_hover_text(t("graph.focus_clear"))
                .clicked()
        {
            cmds.push(Cmd::FocusBranch(id, None));
        }
        if let Some(cmp) = &v.compare {
            ui.label(RichText::new(tf("graph.comparing", &[&&cmp[..cmp.len().min(7)]])).small());
            if crate::ui::style::icon_button(ui, "x", t("graph.compare_clear")) {
                cmds.push(Cmd::SetCompare(id, None));
            }
        }
        if v.log_loading {
            ui.spinner();
        }
    });
}

/// What plugins add to the graph for one frame.
pub(crate) struct PluginUi {
    /// Commit → decorations (badges).
    pub badges: std::collections::HashMap<String, Vec<plugin_host::Decoration>>,
    pub decorates: bool,
    /// Commands for the commit and branch menus.
    pub commands: Vec<plugin_host::OfferedCommand>,
}

/// The commit graph of repository `id`.
pub fn show(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    // Plugin badges are lent to the table for the frame (the view borrows the app).
    let host = app.plugins.host.clone();
    let mut commands = host.commands(plugin_host::When::Commit);
    commands.extend(host.commands(plugin_host::When::Branch));
    let px = PluginUi {
        badges: std::mem::take(app.plugins.badges.entry(id).or_default()),
        decorates: host.decorates(plugin_host::DecorationKind::CommitBadge),
        commands,
    };
    let cmds = table::show_table(app, ui, id, &px);
    app.plugins.badges.insert(id, px.badges);
    cmds
}

/// The color of a plugin decoration's tone.
pub fn plugin_tone_color(t: plugin_host::Tone) -> egui::Color32 {
    rows::plugin_tone(t)
}
