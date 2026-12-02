//! VS Code-style activity bar that picks the view of the right column.
use crisol::egui::{self, RichText, Ui};

use crate::app::App;
use crate::i18n::t;

pub const ACTIVITY_W: f32 = 44.0;

/// Icon-only view switcher (General, Changes … Tools). Hover shows the name and a short
/// explanation; the selected view gets an accent bar on its inner edge.
pub fn activity_bar(app: &mut App, ui: &mut Ui, rect: egui::Rect, id: repo_store::ProjectId) {
    use crate::state::InspectorTab;
    let v = app.view(id);
    let changes = v
        .status
        .as_ref()
        .filter(|s| s.is_dirty())
        .map(|s| s.entries.len());
    let accent = ui.visuals().selection.stroke.color;
    // 40 pt per icon, less when the window is short: every view stays reachable.
    let step = ((rect.height() - 8.0) / InspectorTab::ALL.len() as f32).clamp(24.0, 40.0);
    let mut y = rect.top() + 4.0;
    for tab in InspectorTab::ALL {
        let r = egui::Rect::from_min_size(egui::pos2(rect.left(), y), egui::vec2(ACTIVITY_W, step));
        y += step;
        crate::ui::probe::record(ui.ctx(), "activity", tab.key(), r);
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
        crate::ui::style::paint_icon(ui, tab.icon(), r.center(), (step / 2.0).min(20.0), color);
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
