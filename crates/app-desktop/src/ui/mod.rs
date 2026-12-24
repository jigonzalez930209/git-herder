//! UI modules. Each `show` function draws a region and returns commands.
pub mod activity;
pub mod attention;
pub mod banners;
pub mod chrome;
pub mod conflict;
pub mod console;
pub mod contrast;
pub mod dashboard;
pub mod detached;
pub mod dialogs;
pub mod graph;
pub mod highlight;
pub mod inspector;
pub mod metrics;
pub mod probe;
pub mod read_only;
pub mod sidebar;
pub mod sidebar_views;
pub mod status_bar;
pub mod style;
pub mod timeline;
pub mod title_bar;
pub mod workspace_panel;

use crisol::egui::{self, Color32, RichText, Ui};
mod plugin_ui;
pub use plugin_ui::{PLUGIN_COMMANDS, PLUGIN_LINES, plugin_lines, plugin_menu};

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// "3 min ago" style relative time.
pub fn relative_time(ts: i64, now: i64) -> String {
    let d = (now - ts).max(0);
    let (n, key) = match d {
        0..=59 => return crate::i18n::t("time.now").to_owned(),
        60..=3599 => (d / 60, "time.minutes"),
        3600..=86_399 => (d / 3600, "time.hours"),
        86_400..=2_591_999 => (d / 86_400, "time.days"),
        2_592_000..=31_535_999 => (d / 2_592_000, "time.months"),
        _ => (d / 31_536_000, "time.years"),
    };
    crate::i18n::tf(key, &[&n])
}

/// Absolute UTC date `YYYY-MM-DD HH:MM`.
pub fn date(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let secs = ts.rem_euclid(86_400);
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}",
        secs / 3600,
        (secs % 3600) / 60
    )
}

pub fn bytes(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

/// A small rounded label ("pill") with text that is never color-only.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    let galley =
        ui.painter()
            .layout_no_wrap(text.to_owned(), egui::FontId::proportional(11.0), Color32::WHITE);
    let size = galley.size() + egui::vec2(10.0, 4.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    ui.painter().rect_filled(rect, 4.0, color.gamma_multiply(0.85));
    let text_color = if color.r() as u32 + color.g() as u32 + color.b() as u32 > 480 {
        Color32::BLACK
    } else {
        Color32::WHITE
    };
    ui.painter()
        .galley_with_override_text_color(rect.min + egui::vec2(5.0, 2.0), galley, text_color);
    resp
}

pub fn muted(ui: &Ui, s: impl Into<String>) -> RichText {
    RichText::new(s.into()).color(ui.visuals().weak_text_color())
}

/// Vertical split with a draggable divider; `ratio` is the top share.
pub fn vsplit(
    ui: &mut Ui,
    id: &str,
    ratio: &mut f32,
    top: impl FnOnce(&mut Ui),
    bottom: impl FnOnce(&mut Ui),
) {
    let parent_clip = ui.clip_rect();
    let rect = ui.available_rect_before_wrap();
    let h = rect.height().max(0.0);
    *ratio = ratio.clamp(0.15, 0.85);
    let top_h = (h * *ratio).round().min((h - 6.0).max(0.0));
    let top_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), (top_h - 3.0).max(0.0)));
    let handle = egui::Rect::from_min_size(
        rect.min + egui::vec2(0.0, (top_h - 3.0).max(0.0)),
        egui::vec2(rect.width(), 6.0),
    );
    let bottom_rect = egui::Rect::from_min_max(
        egui::pos2(rect.min.x, (rect.min.y + top_h + 3.0).min(rect.max.y)),
        rect.max,
    );
    let resp = ui.interact(handle, ui.scope_id().with(id), egui::Sense::drag());
    if resp.dragged() {
        *ratio = ((top_h + resp.drag_delta().y) / h.max(1.0)).clamp(0.15, 0.85);
    }
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    ui.painter().hline(
        handle.x_range(),
        handle.center().y,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(top_rect).id_salt((id, 1)), |ui| {
        ui.set_clip_rect(top_rect.intersect(parent_clip));
        top(ui)
    });
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(bottom_rect).id_salt((id, 2)),
        |ui| {
            ui.set_clip_rect(bottom_rect.intersect(parent_clip));
            bottom(ui)
        },
    );
    ui.allocate_rect(rect, egui::Sense::hover());
}

/// High-contrast adjustment applied on top of the current theme.
pub fn apply_high_contrast(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let dark = style.visuals.dark_mode;
        let fg = if dark { Color32::WHITE } else { Color32::BLACK };
        let v = &mut style.visuals;
        v.override_text_color = Some(fg);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.bg_stroke = egui::Stroke::new(1.5, fg);
            w.fg_stroke.color = fg;
        }
        v.selection.stroke = egui::Stroke::new(2.0, fg);
        v.widgets.hovered.bg_stroke.width = 2.0;
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_and_sizes() {
        assert_eq!(super::date(0), "1970-01-01 00:00");
        assert_eq!(super::date(1_704_067_200), "2024-01-01 00:00");
        assert_eq!(super::bytes(512), "512 B");
        assert_eq!(super::bytes(1536), "1.5 KB");
    }
}
