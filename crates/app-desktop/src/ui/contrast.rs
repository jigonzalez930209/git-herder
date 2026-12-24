//! Readable text colours: WCAG contrast on any theme.
use crisol::egui::Color32;

fn luminance(c: Color32) -> f32 {
    let f = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
}

/// WCAG contrast ratio of two opaque colours.
pub fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

pub fn blend(from: Color32, to: Color32, k: f32) -> Color32 {
    let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * k).round() as u8;
    Color32::from_rgb(m(from.r(), to.r()), m(from.g(), to.g()), m(from.b(), to.b()))
}

/// `color` moved towards white or black until small text in it reads well on `bg`.
pub fn readable(color: Color32, bg: Color32) -> Color32 {
    let to = if luminance(bg) < 0.18 {
        Color32::WHITE
    } else {
        Color32::BLACK
    };
    (0..=20)
        .map(|i| blend(color, to, i as f32 / 20.0))
        .find(|c| contrast(*c, bg) >= 4.5)
        .unwrap_or(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_colours_are_readable_on_any_theme() {
        let colours = [
            (9, 105, 218),
            (110, 119, 129),
            (191, 135, 0),
            (207, 34, 46),
            (46, 160, 67),
        ];
        for bg in [
            Color32::WHITE,
            Color32::BLACK,
            Color32::from_rgb(40, 42, 54),
            Color32::from_rgb(253, 246, 227),
        ] {
            for (r, g, b) in colours {
                let c = Color32::from_rgb(r, g, b);
                assert!(contrast(readable(c, bg), bg) >= 4.5, "{c:?} on {bg:?}");
            }
        }
        let ok = Color32::from_rgb(9, 105, 218);
        assert_eq!(
            readable(ok, Color32::WHITE),
            ok,
            "left alone when it already reads well"
        );
    }
}
