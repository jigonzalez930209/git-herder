//! VS Code-style activity bar that picks the view of the right column.
use crisol::egui::{self, RichText, Ui};

use crate::app::App;
use crate::i18n::t;

pub const ACTIVITY_W: f32 = 44.0;

/// Icon-only view switcher grouped into Primary (Changes, Commit, Refs, PRs, Radar) and
/// Secondary (Overview, Tools) clusters. Hover shows the name and a short explanation.
pub fn activity_bar(app: &mut App, ui: &mut Ui, rect: egui::Rect, id: repo_store::ProjectId) {
    use crate::state::InspectorTab;
    let v = app.view(id);
    let changes = v
        .status
        .as_ref()
        .filter(|s| s.is_dirty())
        .map(|s| s.entries.len());
    let prs = v.forge.as_ref().map(|f| f.prs.len()).filter(|&n| n > 0);
    let radar = v
        .radar
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map(|r| r.hits.len())
        .filter(|&n| n > 0);
    let accent = ui.visuals().selection.stroke.color;
    let err_color = ui.visuals().error_fg_color;
    let total = InspectorTab::PRIMARY.len() + InspectorTab::SECONDARY.len();
    let div_h = 8.0;
    // The column may reach below what is visible in a small window.
    let rect = rect.intersect(ui.clip_rect());
    let step = ((rect.height() - 8.0 - div_h) / total as f32).clamp(16.0, 40.0);
    let mut y = rect.top() + 4.0;
    let mut draw_tab = |tab: InspectorTab, idx: usize, y: f32| {
        let r = egui::Rect::from_min_size(egui::pos2(rect.left(), y), egui::vec2(ACTIVITY_W, step));
        let (title_key, hint_key) = if tab == InspectorTab::Branches {
            ("tab.refs", "tab.hint.refs")
        } else {
            (tab.key(), tab.hint_key())
        };
        crate::ui::probe::record(ui.ctx(), "activity", tab.key(), r);
        let resp = ui.interact(
            r,
            ui.scope_id().with(("activity", tab.key())),
            egui::Sense::click(),
        );
        let selected = v.tab.group() == tab;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, selected, t(title_key)));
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
        // Still readable in the smallest window, where the rows are 16 high.
        let icon = (step - 4.0).clamp(14.0, 20.0);
        crate::ui::style::paint_icon(ui, tab.icon(), r.center(), icon, color);
        let badge = match tab {
            InspectorTab::Changes => changes.map(|n| (n, accent)),
            InspectorTab::PullRequests => prs.map(|n| (n, accent)),
            InspectorTab::Radar => radar.map(|n| (n, err_color)),
            _ => None,
        };
        if let Some((n, fill)) = badge {
            let lum = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
            let badge_fg = if lum > 150.0 {
                egui::Color32::from_rgb(20, 20, 24)
            } else {
                egui::Color32::WHITE
            };
            let label = if n > 99 { "99+".to_owned() } else { n.to_string() };
            let font = egui::FontId::proportional(9.0);
            let galley = ui.painter().layout_no_wrap(label, font, badge_fg);
            let size = egui::vec2((galley.size().x + 6.0).max(14.0), 14.0);
            let b = egui::Rect::from_min_size(
                egui::pos2(r.center().x + 2.0, r.top() + ((step - 14.0) / 2.0).min(5.0)),
                size,
            );
            ui.painter().rect_filled(b, 7.0, fill);
            let pos = crate::ui::style::optical_text_pos(ui.painter(), b, &galley);
            ui.painter().galley(pos, galley, badge_fg);
        }
        let resp = resp.on_hover_ui(|ui| {
            ui.label(RichText::new(format!("{} (Ctrl+{idx})", t(title_key))).strong());
            ui.label(t(hint_key));
        });
        if resp.clicked() && v.tab.group() != tab {
            v.tab = tab;
            v.tab_chosen = true;
        }
    };
    let mut idx = 1;
    for tab in InspectorTab::PRIMARY {
        draw_tab(tab, idx, y);
        idx += 1;
        y += step;
    }
    ui.painter().hline(
        rect.left() + 10.0..=rect.right() - 10.0,
        y + div_h / 2.0,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    y += div_h;
    for tab in InspectorTab::SECONDARY {
        draw_tab(tab, idx, y);
        idx += 1;
        y += step;
    }
}
