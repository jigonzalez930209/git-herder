//! Top-right panel: repository metrics and health. KPI cards, exact disk breakdown,
//! commit frequency (crisol-plot), weekday/hour heatmap, churn, authors, alerts and
//! safe maintenance actions (always previewed first).
use crisol::components::plot::{LegendPosition, Plot, PlotState, Series};
use crisol::egui::{self, Color32, RichText, Sense, Ui};
use git_analytics::health::Severity;
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};

const DAY: i64 = 86_400;

/// A read-only chart: no toolbox, no legend, no hover popup and no pan / zoom.
fn static_chart(ui: &mut Ui, icons: &mut crisol::Icons, state: &mut PlotState, plot: Plot<'_>) {
    let mut cfg = plot.current_config().clone();
    cfg.toolbar = false;
    cfg.legend = LegendPosition::Hidden;
    cfg.legend_frame = false;
    cfg.hover_popup = false;
    cfg.hover_guides = false;
    let resp = plot
        .config(cfg)
        .settings_button(false)
        .export_button(false)
        .show(ui, icons, state);
    // Topmost hit target over the chart swallows drag, scroll and clicks.
    let rect = resp.response.rect;
    if ui
        .interact(rect, resp.response.id.with("static"), Sense::click_and_drag())
        .hovered()
    {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Default);
    }
}

/// Height needed to show at least one full row of KPI cards.
const MIN_BODY_H: f32 = 64.0;

/// Inner width of a KPI card (fits "23 h ago" / "last commit" and their translations).
const KPI_W: f32 = 92.0;

/// KPI cards of equal width, as many per row as fit: they never overflow the column.
fn kpis(ui: &mut Ui, items: &[(String, &str)]) {
    let gap = ui.spacing().item_spacing.x;
    let card = KPI_W + 16.0 + 2.0; // inner width + margins + stroke
    let per_row = (((ui.available_width() + gap) / (card + gap)).floor() as usize).max(1);
    for row in items.chunks(per_row) {
        ui.horizontal(|ui| {
            for (value, label) in row {
                kpi(ui, value, label);
            }
        });
    }
}

fn kpi(ui: &mut Ui, value: &str, label: &str) {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(KPI_W);
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new(value).size(17.0).strong()).truncate());
                ui.add(egui::Label::new(crate::ui::muted(ui, label)).truncate());
            });
        });
}

/// Horizontal stacked bar with a text legend (sizes are always written out).
fn stacked_bar(ui: &mut Ui, parts: &[(&str, u64, Color32)]) {
    let total: u64 = parts.iter().map(|p| p.1).sum::<u64>().max(1);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 10.0), Sense::hover());
    let mut x = rect.left();
    for (_, v, c) in parts {
        let w = rect.width() * (*v as f32 / total as f32);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(w, rect.height())),
            0.0,
            *c,
        );
        x += w;
    }
    ui.add_space(4.0);
    // Two aligned columns: swatch + label + size, never clipped by the panel edge.
    egui::Grid::new(ui.next_auto_id())
        .num_columns(2)
        .spacing([24.0, 4.0])
        .show(ui, |ui| {
            for (i, (label, v, c)) in parts.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                    ui.painter().rect_filled(r, 2.0, *c);
                    ui.label(*label);
                    let pct = *v as f64 * 100.0 / total as f64;
                    ui.label(crate::ui::muted(
                        ui,
                        format!("{} · {pct:.0}%", crate::ui::bytes(*v)),
                    ));
                });
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
}

fn heatmap(ui: &mut Ui, data: &[Vec<u32>]) {
    let max = data.iter().flatten().copied().max().unwrap_or(0).max(1);
    let cell = ((ui.available_width() - 34.0) / 24.0).clamp(6.0, 16.0);
    let base = ui.visuals().selection.bg_fill;
    let empty = ui.visuals().faint_bg_color;
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    for (d, row) in data.iter().enumerate().take(7) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.add_sized([30.0, cell], egui::Label::new(RichText::new(days[d]).small()));
            for (h, n) in row.iter().enumerate().take(24) {
                let (r, resp) = ui.allocate_exact_size(egui::vec2(cell, cell), Sense::hover());
                let a = *n as f32 / max as f32;
                let c = if *n == 0 {
                    empty
                } else {
                    base.gamma_multiply(0.25 + 0.75 * a)
                };
                ui.painter().rect_filled(r.shrink(0.5), 1.5, c);
                resp.on_hover_text(format!("{} {h:02}:00 — {n}", days[d]));
            }
        });
    }
}

pub fn show(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    crate::ui::style::panel(ui, |ui| show_inner(app, ui, id))
}

fn show_inner(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let enabled = app.store.data.settings.analytics_enabled
        && !app
            .store
            .project(id)
            .is_some_and(|p| p.overrides.analytics_excluded);
    let now = crate::app::now_secs();
    let head = app
        .views
        .get(&id)
        .and_then(|v| v.status.as_ref())
        .and_then(|s| s.head_oid.clone());
    let v = app.view(id);
    // Lazy: request once per HEAD (served from the SQLite cache when unchanged).
    if enabled
        && !v.analytics_loading
        && v.analytics_error.is_none()
        && head.is_some()
        && v.analytics_head != head
    {
        cmds.push(Cmd::Analytics(id, false));
    }
    // Controls first (right to left), then the title in the space left: on a narrow
    // column the title is cut with "…" instead of running under the buttons.
    ui.add_space(crate::ui::style::SECTION_GAP - crate::ui::style::ITEM_Y);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::ui::style::icon_button(ui, "settings", t("repo_settings.open")) {
                cmds.push(Cmd::RepoSettings(Some(id)));
            }
            if crate::ui::style::icon_button(ui, "refresh-cw", t("metrics.recompute")) {
                cmds.push(Cmd::Analytics(id, true));
            }
            ui.menu_button(t("metrics.maintenance"), |ui| {
                for (k, what) in [
                    ("metrics.gc", "gc"),
                    ("metrics.prune", "prune"),
                    ("metrics.clean", "clean"),
                    ("metrics.clean_ignored", "clean-ignored"),
                    ("metrics.large", "large"),
                    ("metrics.maintenance_start", "maintenance-start"),
                    ("metrics.maintenance_stop", "maintenance-stop"),
                ] {
                    if ui.button(t(k)).clicked() {
                        cmds.push(Cmd::Preview(id, what));
                        ui.close();
                    }
                }
            });
            for d in [365, 90, 30] {
                if ui.selectable_label(v.range_days == d, format!("{d}d")).clicked() {
                    v.range_days = d;
                }
            }
            if v.analytics_loading {
                ui.spinner();
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                crate::ui::style::section_truncated(ui, t("metrics.title"));
            });
        });
    });
    if !enabled {
        ui.label(crate::ui::muted(ui, t("metrics.disabled")));
        return cmds;
    }
    if let Some(e) = &v.analytics_error {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
    // Too short for a full row of cards (small windows): keep the header and say so,
    // instead of a body clipped through the middle of the cards.
    if ui.available_height() < MIN_BODY_H {
        // The hint only when it fits whole; otherwise the header alone.
        if ui.available_height() >= 2.0 * ui.text_style_height(&egui::TextStyle::Body) {
            ui.add(egui::Label::new(crate::ui::muted(ui, t("metrics.no_room"))).truncate());
        }
        return cmds;
    }
    let Some(a) = v.analytics.clone() else {
        ui.centered_and_justified(|ui| ui.label(crate::ui::muted(ui, t("metrics.computing"))));
        return cmds;
    };
    let range = v.range_days;
    egui::ScrollArea::vertical()
        .id_salt(("metrics", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut items = vec![
                (a.activity.total_commits.to_string(), t("metrics.commits")),
                (a.health.local_branches.to_string(), t("metrics.branches")),
                (a.activity.authors.len().to_string(), t("metrics.authors")),
            ];
            if let Some(d) = &a.disk {
                items.push((crate::ui::bytes(d.total), t("metrics.size")));
            }
            if let Some(l) = a.activity.last_commit {
                items.push((crate::ui::relative_time(l, now), t("metrics.last_commit")));
            }
            kpis(ui, &items);

            // Health alerts.
            for al in &a.health.alerts {
                let (icon, c) = match al.severity {
                    Severity::Info => ("ℹ", ui.visuals().hyperlink_color),
                    _ => ("⚠", ui.visuals().warn_fg_color),
                };
                // Translated by kind; alerts cached before `kind` existed keep English.
                let (title, detail) = if al.kind.is_empty() {
                    (al.title.clone(), al.detail.clone())
                } else {
                    let args: Vec<&dyn std::fmt::Display> =
                        al.args.iter().map(|a| a as &dyn std::fmt::Display).collect();
                    (
                        t(&format!("health.{}.title", al.kind)).to_owned(),
                        tf(&format!("health.{}.detail", al.kind), &args),
                    )
                };
                ui.horizontal(|ui| {
                    ui.colored_label(c, icon);
                    ui.label(RichText::new(title).strong()).on_hover_text(detail);
                });
            }
            if !a.health.merged_branches.is_empty() {
                ui.collapsing(
                    crate::i18n::tn(
                        "metrics.merged_branches",
                        a.health.merged_branches.len(),
                        &[&a.health.merged_branches.len()],
                    ),
                    |ui| {
                        for b in &a.health.merged_branches {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(b).monospace());
                                if crate::ui::read_only::git_small_button(ui, t("metrics.delete")).clicked() {
                                    cmds.push(Cmd::Git(
                                        id,
                                        crate::ops::GitOp::DeleteBranch {
                                            name: b.clone(),
                                            force: false,
                                        },
                                    ));
                                }
                            });
                        }
                    },
                );
            }

            // Disk.
            if let Some(d) = &a.disk {
                ui.add_space(4.0);
                crate::ui::style::section(ui, t("metrics.disk"));
                stacked_bar(
                    ui,
                    &[
                        (t("metrics.tracked"), d.tracked, Color32::from_rgb(66, 133, 244)),
                        (
                            ".git",
                            d.git.packs + d.git.loose + d.git.lfs + d.git.other,
                            Color32::from_rgb(251, 140, 0),
                        ),
                        (t("metrics.ignored"), d.ignored, Color32::from_rgb(120, 144, 156)),
                        (
                            t("metrics.untracked"),
                            d.untracked,
                            Color32::from_rgb(171, 71, 188),
                        ),
                        (
                            t("metrics.temporary"),
                            d.temporary,
                            Color32::from_rgb(234, 67, 53),
                        ),
                    ],
                );
                ui.label(crate::ui::muted(
                    ui,
                    tf(
                        "metrics.git_detail",
                        &[
                            &crate::ui::bytes(d.git.packs),
                            &d.git.pack_count,
                            &crate::ui::bytes(d.git.loose),
                            &d.git.loose_count,
                            &crate::ui::bytes(d.git.lfs),
                        ],
                    ),
                ));
                if !d.top_ignored.is_empty() {
                    ui.collapsing(t("metrics.top_ignored"), |ui| {
                        for (p, s) in d.top_ignored.iter().take(5) {
                            ui.label(format!("{}  {p}", crate::ui::bytes(*s)));
                        }
                    });
                }
                if !d.largest_tracked.is_empty() {
                    ui.collapsing(t("metrics.largest_tracked"), |ui| {
                        for (p, s) in d.largest_tracked.iter().take(10) {
                            ui.label(format!("{}  {p}", crate::ui::bytes(*s)));
                        }
                    });
                }
            }

            // Commit frequency.
            ui.add_space(4.0);
            crate::ui::style::section(ui, &tf("metrics.frequency", &[&range]));
            let series: Vec<[f64; 2]> = if range > 90 {
                a.activity
                    .weekly(now, range / 7)
                    .into_iter()
                    .map(|(d, n)| [(d - now / DAY) as f64, n as f64])
                    .collect()
            } else {
                a.activity
                    .frequency(now, range)
                    .into_iter()
                    .map(|(d, n)| [(d - now / DAY) as f64, n as f64])
                    .collect()
            };
            let total: f64 = series.iter().map(|p| p[1]).sum();
            ui.label(crate::ui::muted(ui, tf("metrics.in_range", &[&(total as u64)])));
            let w = ui.available_width();
            let plot = Plot::new(("freq", id))
                .series(
                    Series::bars(t("metrics.commits"), series).bar_width(if range > 90 { 5.0 } else { 0.8 }),
                )
                .y_limits(Some(0.0), None)
                .width(w)
                .height(120.0);
            let state = &mut app.views.get_mut(&id).expect("view").plot_freq;
            static_chart(ui, &mut app.icons, state, plot);

            // Heatmap.
            if !a.activity.heatmap.is_empty() {
                ui.add_space(4.0);
                crate::ui::style::section(ui, t("metrics.heatmap"));
                heatmap(ui, &a.activity.heatmap);
            }

            // Churn.
            let from = now / DAY - range;
            let churn: Vec<_> = a.activity.churn.range(from..).collect();
            if !churn.is_empty() {
                ui.add_space(4.0);
                crate::ui::style::section(ui, t("metrics.churn"));
                let added: Vec<[f64; 2]> = churn
                    .iter()
                    .map(|(d, (ad, _))| [(**d - now / DAY) as f64, *ad as f64])
                    .collect();
                let removed: Vec<[f64; 2]> = churn
                    .iter()
                    .map(|(d, (_, r))| [(**d - now / DAY) as f64, -(*r as f64)])
                    .collect();
                let plot = Plot::new(("churn", id))
                    .series(Series::bars(t("metrics.added"), added).bar_width(5.0))
                    .series(Series::bars(t("metrics.removed"), removed).bar_width(5.0))
                    .width(w)
                    .height(100.0);
                let state = &mut app.views.get_mut(&id).expect("view").plot_churn;
                static_chart(ui, &mut app.icons, state, plot);
            }

            // Authors (.mailmap-aware).
            if !a.activity.authors.is_empty() {
                ui.add_space(4.0);
                ui.collapsing(t("metrics.top_authors"), |ui| {
                    egui::Grid::new(("authors", id))
                        .striped(true)
                        .num_columns(3)
                        .show(ui, |ui| {
                            for au in a.activity.authors.iter().take(15) {
                                ui.label(&au.name).on_hover_text(&au.email);
                                ui.label(au.commits.to_string());
                                ui.label(RichText::new(format!("+{} −{}", au.added, au.removed)).small());
                                ui.end_row();
                            }
                        });
                });
            }
            ui.label(crate::ui::muted(
                ui,
                tf(
                    "metrics.computed",
                    &[&crate::ui::relative_time(a.computed_at, now)],
                ),
            ));
        });
    cmds
}
