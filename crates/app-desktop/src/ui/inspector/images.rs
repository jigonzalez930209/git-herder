//! Image diff: "before" and "after" side by side on a checkerboard, with dimensions.
use super::*;
use crate::engine::{DiffKey, is_image};

/// Checkerboard behind transparent images, aligned to whole pixels.
fn checkerboard(ui: &Ui, rect: egui::Rect) {
    let cell = 8.0;
    let (a, b) = if ui.visuals().dark_mode {
        (Color32::from_gray(48), Color32::from_gray(64))
    } else {
        (Color32::from_gray(236), Color32::from_gray(250))
    };
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 0.0, a);
    let (cols, rows) = (
        (rect.width() / cell).ceil() as i32,
        (rect.height() / cell).ceil() as i32,
    );
    for y in 0..rows {
        for x in (y % 2..cols).step_by(2) {
            let min = rect.min + egui::vec2(x as f32 * cell, y as f32 * cell);
            p.rect_filled(egui::Rect::from_min_size(min, egui::vec2(cell, cell)), 0.0, b);
        }
    }
}

fn side(ui: &mut Ui, title: &str, tex: Option<&egui::TextureHandle>, size: Option<usize>, max_w: f32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(title).strong());
        match (tex, size) {
            (Some(tex), _) => {
                let [w, h] = tex.size();
                // Fit, never upscale beyond 2x, keep whole pixels.
                let scale = (max_w / w as f32).min(240.0 / h as f32).min(2.0);
                let disp = egui::vec2(
                    (w as f32 * scale).round().max(1.0),
                    (h as f32 * scale).round().max(1.0),
                );
                let (rect, _) = ui.allocate_exact_size(disp, Sense::hover());
                checkerboard(ui, rect);
                ui.painter()
                    .image(tex.id(), rect, crisol::FULL_UV, Color32::WHITE);
                let bytes = size.map(|b| crate::ui::bytes(b as u64)).unwrap_or_default();
                ui.label(crate::ui::muted(ui, format!("{w} × {h} px · {bytes}")));
            }
            (None, Some(b)) => {
                ui.label(crate::ui::muted(
                    ui,
                    tf("diff.image_not_decoded", &[&crate::ui::bytes(b as u64)]),
                ));
            }
            (None, None) => {
                ui.label(crate::ui::muted(ui, t("diff.image_absent")));
            }
        }
    });
}

/// Show the image diff for `f` (requests it on first view). Returns false for non-images.
pub(crate) fn image_diff(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    key: &DiffKey,
    f: &FileDiff,
    cmds: &mut Vec<Cmd>,
) -> bool {
    let path = f.path().to_owned();
    if !is_image(&path) {
        return false;
    }
    let Some(pair) = v.images.get_mut(&path).filter(|p| p.key == *key) else {
        let pending = (key.clone(), path);
        if !v.images_loading.contains(&pending) {
            cmds.push(Cmd::LoadImages(id, pending.0, pending.1));
        }
        ui.spinner();
        return true;
    };
    let textures = pair.textures.get_or_insert_with(|| {
        let ctx = ui.ctx();
        let file = pair.path.clone();
        // Pixels move into the texture: the CPU copy is not kept.
        let up = |name: &str, img: &mut Option<egui::ColorImage>| {
            img.take().map(|img| {
                ctx.load_texture(
                    format!("imgdiff-{name}-{file}"),
                    img,
                    egui::TextureOptions::LINEAR,
                )
            })
        };
        [up("old", &mut pair.old), up("new", &mut pair.new)]
    });
    let half = ((ui.available_width() - 24.0) / 2.0).max(80.0);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 24.0;
        side(ui, t("diff.before"), textures[0].as_ref(), pair.sizes[0], half);
        side(ui, t("diff.after"), textures[1].as_ref(), pair.sizes[1], half);
    });
    true
}
