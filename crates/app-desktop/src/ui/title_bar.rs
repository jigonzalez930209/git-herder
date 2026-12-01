//! Custom window title bar (menus, centered title, window controls, drag surface).
use crisol::egui::{self, Ui};
use crisol::{Icons, WindowAction};

use crate::i18n::t;

/// Title bar: logo + menus on the left, the title centered, window controls flush with
/// the top-right corner. Drawn edge to edge (ignoring the panel's inner margin) so the
/// controls reach the window border, and everything between the menus and the controls
/// drags the window.
pub fn show_title_bar(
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
