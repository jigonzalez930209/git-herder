//! Terminal emulator view: colours, key mapping, rendering, search and input.
use super::*;

pub(crate) fn term_color(c: TColor, default: Color32) -> Color32 {
    match c {
        TColor::Default => default,
        TColor::Indexed(i) => {
            let (r, g, b) = term_pty::indexed_rgb(i);
            Color32::from_rgb(r, g, b)
        }
        TColor::Rgb(r, g, b) => Color32::from_rgb(r, g, b),
    }
}

/// Map egui keys to terminal byte sequences.
pub(crate) fn key_bytes(key: Key, mods: egui::Modifiers) -> Option<Vec<u8>> {
    if mods.ctrl && !mods.shift {
        let name = key.name();
        if name.len() == 1 {
            let c = name.as_bytes()[0].to_ascii_lowercase();
            if c.is_ascii_lowercase() {
                return Some(vec![c - b'a' + 1]);
            }
        }
    }
    Some(match key {
        Key::Enter => b"\r".to_vec(),
        Key::Backspace => vec![0x7f],
        Key::Tab => b"\t".to_vec(),
        Key::Escape => vec![0x1b],
        Key::ArrowUp => b"\x1b[A".to_vec(),
        Key::ArrowDown => b"\x1b[B".to_vec(),
        Key::ArrowRight => b"\x1b[C".to_vec(),
        Key::ArrowLeft => b"\x1b[D".to_vec(),
        Key::Home => b"\x1b[H".to_vec(),
        Key::End => b"\x1b[F".to_vec(),
        Key::Delete => b"\x1b[3~".to_vec(),
        Key::PageUp => b"\x1b[5~".to_vec(),
        Key::PageDown => b"\x1b[6~".to_vec(),
        _ => return None,
    })
}

pub(crate) fn draw_terminal(
    ui: &mut Ui,
    term: &Terminal,
    scroll: &mut usize,
    search: &str,
    salt: (ProjectId, usize),
) {
    let font = FontId::monospace(12.5);
    let (cw, ch) = {
        let g = ui
            .painter()
            .layout_no_wrap("W".into(), font.clone(), Color32::WHITE);
        (g.size().x.max(1.0), g.size().y.max(1.0))
    };
    let rect = ui.available_rect_before_wrap();
    let cols = ((rect.width() - 8.0) / cw).floor().max(10.0) as u16;
    let rows = ((rect.height() - 4.0) / ch).floor().max(3.0) as u16;
    if term.size() != (rows, cols) {
        let _ = term.resize(rows, cols);
    }
    let resp = ui.interact(rect, ui.scope_id().with(("term", salt)), egui::Sense::click());
    if resp.clicked() {
        resp.request_focus();
    }
    let focused = resp.has_focus();
    if focused {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                resp.id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let events = ui.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Text(s) => {
                    let _ = term.write(s.as_bytes());
                    *scroll = 0;
                }
                egui::Event::Paste(s) => {
                    let _ = term.paste(&s);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    if modifiers.ctrl && modifiers.shift && key == Key::C {
                        ui.ctx().copy_text(term.contents());
                    } else if let Some(b) = key_bytes(key, modifiers) {
                        let _ = term.write(&b);
                        *scroll = 0;
                    }
                }
                _ => {}
            }
        }
    }
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta.y);
        if dy.abs() > 0.5 {
            let lines = (dy / ch).round() as isize;
            *scroll = (*scroll as isize + lines).max(0) as usize;
            term.set_scrollback(*scroll);
        }
    }
    let snap = term.snapshot();
    let fg = ui.visuals().text_color();
    let bg = ui.visuals().extreme_bg_color;
    ui.painter().rect_filled(rect, 0.0, bg);
    let needle = search.trim().to_lowercase();
    for (r, row) in snap.rows.iter().enumerate() {
        let mut job = LayoutJob::default();
        for s in row {
            let (mut f, mut b) = (term_color(s.fg, fg), term_color(s.bg, Color32::TRANSPARENT));
            if s.inverse {
                std::mem::swap(&mut f, &mut b);
                if f == Color32::TRANSPARENT {
                    f = bg;
                }
                if b == Color32::TRANSPARENT {
                    b = fg;
                }
            }
            let fmt = egui::TextFormat {
                font_id: font.clone(),
                color: f,
                background: b,
                underline: if s.underline {
                    egui::Stroke::new(1.0, f)
                } else {
                    egui::Stroke::NONE
                },
                italics: s.italic,
                ..Default::default()
            };
            job.append(&s.text, 0.0, fmt);
        }
        let pos = rect.min + egui::vec2(4.0, 2.0 + r as f32 * ch);
        if !needle.is_empty() {
            let line: String = row.iter().map(|s| s.text.as_str()).collect();
            let lower = line.to_lowercase();
            for (byte_col, matched) in lower.match_indices(&needle) {
                let x0 = lower[..byte_col].chars().count() as f32 * cw;
                let w = matched.chars().count() as f32 * cw;
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(pos + egui::vec2(x0, 0.0), egui::vec2(w, ch)),
                    0.0,
                    Color32::from_rgba_unmultiplied(255, 200, 0, 90),
                );
            }
        }
        let galley = ui.painter().layout_job(job);
        ui.painter().galley(pos, galley, fg);
    }
    if snap.cursor_visible && *scroll == 0 {
        let (cr, cc) = snap.cursor;
        let c = rect.min + egui::vec2(4.0 + cc as f32 * cw, 2.0 + cr as f32 * ch);
        let cursor = egui::Rect::from_min_size(c, egui::vec2(cw, ch));
        if focused {
            ui.painter().rect_filled(cursor, 0.0, fg.gamma_multiply(0.6));
        } else {
            ui.painter()
                .rect_stroke(cursor, 0.0, egui::Stroke::new(1.0, fg), egui::StrokeKind::Inside);
        }
    }
    if focused {
        ui.painter()
            .rect_stroke(rect, 0.0, ui.visuals().selection.stroke, egui::StrokeKind::Inside);
    }
    if !term.is_alive() {
        let code = term
            .exit_code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "?".into());
        ui.painter().text(
            rect.right_bottom() - egui::vec2(8.0, 8.0),
            egui::Align2::RIGHT_BOTTOM,
            tf("console.exited", &[&code]),
            FontId::proportional(11.0),
            ui.visuals().warn_fg_color,
        );
    }
    ui.allocate_rect(rect, egui::Sense::hover());
}
