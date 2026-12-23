//! Visual tokens shared by every view: spacing, panel margins, icon buttons and the
//! single badge used for branches, tags and states. Values sit on a 4 px grid.

use super::contrast::{blend, readable};
use crisol::Icons;
use crisol::egui::{self, Color32, FontId, Margin, Rect, Response, RichText, Sense, Stroke, Ui, Vec2};

/// Outer padding of every panel.
pub const PANEL_X: i8 = 12;
pub const PANEL_Y: i8 = 10;
/// Space between unrelated groups inside a panel.
pub const SECTION_GAP: f32 = 12.0;
/// Space between widgets in a row.
pub const ITEM_X: f32 = 8.0;
pub const ITEM_Y: f32 = 6.0;
/// Icon sizes.
pub const ICON: f32 = 14.0;
pub const ICON_SMALL: f32 = 12.0;
/// Badge metrics.
pub const BADGE_H: f32 = 18.0;
const BADGE_PAD_X: f32 = 6.0;
const BADGE_ICON_GAP: f32 = 4.0;
const BADGE_RADIUS: f32 = 4.0;

/// Lucide/UI icon textures for the shared widgets. Textures belong to one egui context, so
/// the cache lives in the context's data: a cache shared across contexts (a thread-local)
/// would hand one context texture ids allocated by another and draw the wrong icons.
fn with_icons<R>(ctx: &egui::Context, f: impl FnOnce(&mut Icons) -> R) -> R {
    type Cache = std::sync::Arc<parking_lot::Mutex<Icons>>;
    let cache: Cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(egui::Id::NULL.with("git-herder-icons"), Cache::default)
            .clone()
    });
    // The context lock is released before `f` draws.
    let mut icons = cache.lock();
    f(&mut icons)
}

/// Apply the spacing tokens (idempotent; cheap to call every frame).
pub fn apply(ctx: &egui::Context) {
    let want = Vec2::new(ITEM_X, ITEM_Y);
    let st = ctx.style_of(ctx.theme());
    if st.spacing.item_spacing == want && st.visuals.widgets.inactive.expansion == 0.0 {
        return;
    }
    ctx.all_styles_mut(|s| {
        let sp = &mut s.spacing;
        sp.item_spacing = want;
        sp.button_padding = Vec2::new(10.0, 4.0);
        sp.interact_size.y = 24.0;
        sp.icon_spacing = 6.0;
        sp.indent = 16.0;
        sp.window_margin = Margin::same(16);
        sp.menu_margin = Margin::same(6);
        sp.combo_height = 280.0;
        sp.scroll.bar_width = 8.0;
        // Widgets must not grow outside their rect, or neighbours visually touch.
        let w = &mut s.visuals.widgets;
        for v in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            v.expansion = 0.0;
        }
    });
}

/// A panel body with the standard outer padding.
/// Also restores the spacing tokens: crisol's `split_panes` zeroes `item_spacing.x`.
pub fn panel<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    reset_spacing(ui);
    egui::Frame::new()
        .inner_margin(Margin::symmetric(PANEL_X, PANEL_Y))
        .show(ui, add)
        .inner
}

/// Restore the spacing tokens on this `Ui` (containers may have overridden them).
pub fn reset_spacing(ui: &mut Ui) {
    ui.spacing_mut().item_spacing = Vec2::new(ITEM_X, ITEM_Y);
}

/// Small uppercase section title with consistent space above it.
pub fn section(ui: &mut Ui, title: &str) {
    ui.add_space(SECTION_GAP - ITEM_Y);
    ui.label(section_text(ui, title));
}

/// A section title cut with "…" to the space left (headers that share a row with
/// controls laid out first).
pub fn section_truncated(ui: &mut Ui, title: &str) {
    ui.add(egui::Label::new(section_text(ui, title)).truncate());
}

fn section_text(ui: &Ui, title: &str) -> RichText {
    RichText::new(title.to_uppercase())
        .size(11.0)
        .strong()
        .color(ui.visuals().weak_text_color())
}

/// Square icon-only button with a tooltip (accessible label = tooltip).
pub fn icon_button(ui: &mut Ui, icon: &str, tooltip: &str) -> bool {
    with_icons(&ui.ctx().clone(), |icons| {
        crisol::small_button(ui, icons, icon, tooltip)
    })
}

/// [`icon_button`] that also returns where it was drawn (for overlays such as count
/// badges); same size and look as crisol's small button.
pub fn icon_button_at(ui: &mut Ui, icon: &str, tooltip: &str) -> (bool, Rect) {
    const SIZE: f32 = 21.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    if resp.is_pointer_button_down_on() || resp.hovered() {
        let w = &ui.visuals().widgets;
        let fill = if resp.is_pointer_button_down_on() {
            w.active.weak_bg_fill
        } else {
            w.hovered.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let color = ui.visuals().text_color();
    with_icons(&ui.ctx().clone(), |icons| {
        icons.paint(ui, icon, rect.center(), SIZE - 5.0, color)
    });
    (resp.on_hover_text(tooltip).clicked(), rect)
}

/// Square icon-only toggle button with a short accessible `label` and hover `tooltip`.
pub fn icon_toggle_button(ui: &mut Ui, icon: &str, selected: bool, label: &str, tooltip: &str) -> bool {
    const SIZE: f32 = 21.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, label));
    if selected {
        ui.painter()
            .rect_filled(rect, 4.0, ui.visuals().selection.bg_fill);
        ui.painter()
            .rect_stroke(rect, 4.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    } else if resp.is_pointer_button_down_on() || resp.hovered() {
        let w = &ui.visuals().widgets;
        let fill = if resp.is_pointer_button_down_on() {
            w.active.weak_bg_fill
        } else {
            w.hovered.weak_bg_fill
        };
        ui.painter().rect_filled(rect, 4.0, fill);
    }
    let color = if selected {
        ui.visuals().selection.stroke.color
    } else {
        ui.visuals().text_color()
    };
    with_icons(&ui.ctx().clone(), |icons| {
        icons.paint(ui, icon, rect.center(), SIZE - 5.0, color)
    });
    resp.on_hover_text(tooltip).clicked()
}

/// Button with a leading icon and a text label.
pub fn icon_text_button(ui: &mut Ui, icon: &str, text: &str) -> Response {
    let color = ui.visuals().text_color();
    match with_icons(&ui.ctx().clone(), |icons| {
        icons.texture_sized(ui.ctx(), icon, ICON)
    }) {
        Some(tex) => ui.add(egui::Button::image_and_text(
            egui::Image::new(&tex)
                .fit_to_exact_size(Vec2::splat(ICON))
                .tint(color),
            text,
        )),
        None => ui.button(text),
    }
}

/// A row that wraps between widgets, never inside a button's text.
pub fn button_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        add(ui)
    })
    .inner
}

/// Icon + text label (non-interactive), vertically centred.
pub fn icon_label(ui: &mut Ui, icon: &str, text: impl Into<egui::WidgetText>) -> Response {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = BADGE_ICON_GAP + 2.0;
        let (r, _) = ui.allocate_exact_size(Vec2::splat(ICON), Sense::hover());
        with_icons(&ui.ctx().clone(), |icons| {
            icons.paint(ui, icon, r.center(), ICON, ui.visuals().weak_text_color())
        });
        ui.label(text)
    })
    .inner
}

/// Readable text colour on `fill`.
pub fn on(fill: Color32) -> Color32 {
    let l = 0.299 * fill.r() as f32 + 0.587 * fill.g() as f32 + 0.114 * fill.b() as f32;
    if l > 150.0 {
        Color32::from_rgb(20, 20, 24)
    } else {
        Color32::WHITE
    }
}

/// Badge style.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeKind {
    /// Solid fill (local branches, HEAD).
    Solid,
    /// Tinted background with coloured text (tags, states).
    Soft,
    /// Outline only (remote branches, stash).
    Outline,
}

/// The one badge of the app: fixed height, icon + text, never colour-only.
fn badge_size(icon: bool, text_w: f32) -> f32 {
    let icon_w = if icon {
        ICON_SMALL + if text_w > 0.0 { BADGE_ICON_GAP } else { 0.0 }
    } else {
        0.0
    };
    (BADGE_PAD_X * 2.0 + icon_w + text_w).round()
}

/// Width [`badge`] takes for `text` (to lay badges out before drawing them).
pub fn badge_width(ui: &Ui, icon: bool, text: &str) -> f32 {
    if text.is_empty() {
        return badge_size(icon, 0.0);
    }
    let font = FontId::proportional(11.0);
    let w = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, Color32::WHITE)
        .size()
        .x;
    badge_size(icon, w)
}

/// Width [`badge_clamped`] takes, capped at `max_w`.
pub fn badge_width_clamped(ui: &Ui, icon: bool, text: &str, max_w: f32) -> f32 {
    badge_width(ui, icon, text).min(max_w)
}

pub fn badge(ui: &mut Ui, icon: Option<&str>, text: &str, color: Color32, kind: BadgeKind) -> Response {
    badge_clamped(ui, icon, text, text, f32::INFINITY, color, kind)
}

pub fn badge_clamped(
    ui: &mut Ui,
    icon: Option<&str>,
    text: &str,
    tip: &str,
    max_w: f32,
    color: Color32,
    kind: BadgeKind,
) -> Response {
    let font = FontId::proportional(11.0);
    let (fg, bg, stroke) = match kind {
        BadgeKind::Solid => (on(color), color, Stroke::NONE),
        BadgeKind::Soft => (
            readable(color, blend(ui.visuals().panel_fill, color, 0.18)),
            color.gamma_multiply(0.18),
            Stroke::new(1.0, color.gamma_multiply(0.45)),
        ),
        BadgeKind::Outline => (
            readable(color, ui.visuals().panel_fill),
            Color32::TRANSPARENT,
            Stroke::new(1.0, color),
        ),
    };
    let (size, galley, truncated) = if text.is_empty() {
        (Vec2::new(badge_size(icon.is_some(), 0.0), BADGE_H), None, true)
    } else {
        let full = ui.painter().layout_no_wrap(text.to_owned(), font.clone(), fg);
        let full_w = badge_size(icon.is_some(), full.size().x);
        if full_w <= max_w {
            (Vec2::new(full_w, BADGE_H), Some(full), false)
        } else {
            let overhead = badge_size(icon.is_some(), 1.0) - 1.0;
            let mut job =
                egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat::simple(font, fg));
            job.wrap = egui::text::TextWrapping::truncate_at_width((max_w - overhead).max(8.0));
            let g = ui.painter().layout_job(job);
            (
                Vec2::new(badge_size(icon.is_some(), g.size().x).min(max_w), BADGE_H),
                Some(g),
                true,
            )
        }
    };
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, tip));
    let rect = Rect::from_min_size(rect.min.round(), rect.size());
    ui.painter()
        .rect(rect, BADGE_RADIUS, bg, stroke, egui::StrokeKind::Inside);
    let mut x = rect.left() + BADGE_PAD_X;
    if let Some(icon) = icon {
        with_icons(&ui.ctx().clone(), |icons| {
            icons.paint(
                ui,
                icon,
                egui::pos2(x + ICON_SMALL / 2.0, rect.center().y),
                ICON_SMALL,
                fg,
            )
        });
        x += ICON_SMALL + BADGE_ICON_GAP;
    }
    if let Some(galley) = galley {
        // Text box from `x` to the right padding; centred optically inside it.
        let text_box = Rect::from_min_max(
            egui::pos2(x, rect.top()),
            egui::pos2(rect.right() - BADGE_PAD_X, rect.bottom()),
        );
        let pos = if truncated {
            egui::pos2(x, optical_text_pos(ui.painter(), text_box, &galley).y)
        } else {
            optical_text_pos(ui.painter(), text_box, &galley)
        };
        ui.painter().galley(pos, galley, fg);
    }
    if truncated || tip != text {
        resp.on_hover_text(tip)
    } else {
        resp
    }
}

/// A fixed-width right-aligned text cell (tables, graph columns).
pub fn cell(ui: &mut Ui, width: f32, text: RichText) {
    let h = ui.spacing().interact_size.y;
    ui.allocate_ui_with_layout(
        Vec2::new(width, h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_width(width);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

/// Horizontal strip that never wraps: scrolls sideways when narrower than its content.
pub fn strip<R>(
    ui: &mut Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let salt = ui.make_persistent_id(id);
    egui::ScrollArea::horizontal()
        .id_salt(salt)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| ui.horizontal(add).inner)
        .inner
}

fn icon_image(ui: &Ui, icon: &str, color: Color32) -> Option<egui::Image<'static>> {
    let tex = with_icons(&ui.ctx().clone(), |icons| {
        icons.texture_sized(ui.ctx(), icon, ICON)
    })?;
    Some(
        egui::Image::new(&tex)
            .fit_to_exact_size(Vec2::splat(ICON))
            .tint(color),
    )
}

/// Paints an icon of `size` centred on `center` (no layout, no interaction).
pub fn paint_icon(ui: &Ui, name: &str, center: egui::Pos2, size: f32, color: Color32) {
    with_icons(&ui.ctx().clone(), |icons| {
        icons.paint(ui, name, center, size, color);
    });
}

/// A tab / toggle with a leading icon.
pub fn icon_tab(ui: &mut Ui, icon: &str, text: &str, selected: bool) -> Response {
    let color = if selected {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    match icon_image(ui, icon, color) {
        Some(img) => ui.add(egui::Button::selectable(selected, (img, text))),
        None => ui.selectable_label(selected, text),
    }
}

/// Icon button that opens a menu.
pub fn icon_menu(ui: &mut Ui, icon: &str, tooltip: &str, add: impl FnOnce(&mut Ui)) {
    let color = ui.visuals().text_color();
    let resp = match icon_image(ui, icon, color) {
        Some(img) => ui.add(egui::Button::image(img)),
        None => ui.button("…"),
    }
    .on_hover_text(tooltip);
    egui::Popup::menu(&resp).show(add);
}

/// A non-interactive icon of the standard size, tinted with `color`.
pub fn icon(ui: &mut Ui, name: &str, color: Color32) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(ICON), Sense::hover());
    with_icons(&ui.ctx().clone(), |icons| {
        icons.paint(ui, name, r.center(), ICON, color)
    });
}

/// Lucide icon for a file, by extension.
pub fn file_icon(path: &str) -> &'static str {
    let ext = path
        .rsplit_once('.')
        .map(|x| x.1.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => "file-image",
        "json" => "file-json",
        "toml" | "yaml" | "yml" | "ini" | "cfg" | "lock" => "file-cog",
        "sh" | "bash" | "zsh" | "fish" | "ps1" => "file-terminal",
        "zip" | "gz" | "tar" | "xz" | "7z" => "file-archive",
        "md" | "txt" | "rst" => "file-text",
        "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "h" | "cpp" | "java" | "kt" | "cs"
        | "swift" | "rb" | "php" | "html" | "css" => "file-code",
        _ => "file",
    }
}

/// Give a control its accessible name (what a screen reader announces) when its visible
/// label is a separate widget or it has none (combo boxes, fields next to a label).
pub fn a11y_name(ctx: &egui::Context, id: egui::Id, name: &str) {
    ctx.accesskit_node_builder(id, |n| n.set_label(name.to_owned()));
}

/// Top-left position that centres `galley` optically in `rect`.
///
/// A galley's box includes the line's leading and descender space, so centring the box
/// leaves short labels (digits, capitals) visibly too high or too low inside pills and
/// rings. Vertically this centres the cap height of the galley's font (measured on
/// `"H0"`, the same for every label of that font so rows stay aligned); horizontally
/// it centres the ink of the label itself.
pub(crate) fn optical_text_pos(painter: &egui::Painter, rect: Rect, galley: &egui::Galley) -> egui::Pos2 {
    let font = galley
        .job
        .sections
        .first()
        .map_or_else(|| egui::FontId::proportional(12.0), |s| s.format.font_id.clone());
    let probe = painter.layout_no_wrap("H0".to_owned(), font, egui::Color32::WHITE);
    let cap_mid = probe.mesh_bounds.center().y;
    let ink = galley.mesh_bounds;
    let ink_mid_x = if ink.is_positive() {
        ink.center().x
    } else {
        galley.size().x / 2.0
    };
    let pos = egui::pos2(rect.center().x - ink_mid_x, rect.center().y - cap_mid);
    // Whole physical pixels keep the glyphs crisp.
    let ppp = painter.pixels_per_point();
    egui::pos2((pos.x * ppp).round() / ppp, (pos.y * ppp).round() / ppp)
}

/// A compact button whose label does not touch its frame.
///
/// egui's `Button::small` drops the top and bottom margin entirely, so the frame sits on
/// the label's cap height and descenders and the text looks off-centre. This keeps one
/// point above and below while staying as compact as the text around it.
pub struct SmallButton<'a>(pub egui::Button<'a>);

impl egui::Widget for SmallButton<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        // Not a `scope`: a row that wraps could not tell the button does not fit.
        let before = ui.spacing().clone();
        let spacing = ui.spacing_mut();
        spacing.button_padding.y = 1.0;
        spacing.interact_size.y = 0.0;
        let r = ui.add(self.0);
        *ui.spacing_mut() = before;
        r
    }
}

/// [`SmallButton`] with `atoms` as its content.
pub fn small_button<'a>(ui: &mut Ui, atoms: impl egui::IntoAtoms<'a>) -> Response {
    ui.add(SmallButton(egui::Button::new(atoms)))
}
