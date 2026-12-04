//! The hash / author / date columns: which are shown, in which order and how wide (per
//! repository, saved), and the header above them — drag a column's left edge to resize,
//! right-click to move it or reset.
use crisol::egui::{self, Rect, Sense, Ui};
use repo_store::GraphPrefs;

use super::{COL_AUTHOR, COL_DATE, COL_HASH};
use crate::i18n::{t, tf};

/// Gap after each column.
pub(super) const GAP: f32 = 12.0;
pub(super) const HEADER_H: f32 = 20.0;
pub(super) const AUTO_HIDE_DATE_W: f32 = 620.0;
const MIN_W: f32 = 40.0;
const MAX_W: f32 = 400.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ColKind {
    Hash,
    Author,
    Date,
}

impl ColKind {
    const ALL: [ColKind; 3] = [ColKind::Hash, ColKind::Author, ColKind::Date];
    fn index(self) -> usize {
        self as usize
    }
    fn default_w(self) -> f32 {
        [COL_HASH, COL_AUTHOR, COL_DATE][self.index()]
    }
    pub(super) fn probe(self) -> &'static str {
        ["col-hash", "col-author", "col-date"][self.index()]
    }
    fn title(self) -> &'static str {
        t(["graph.col_hash", "graph.col_author", "graph.col_date"][self.index()])
    }
    fn hidden(self, p: &GraphPrefs) -> bool {
        p.compact || [p.hide_hash, p.hide_author, p.hide_date][self.index()]
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Col {
    pub kind: ColKind,
    pub w: f32,
}

fn order(p: &GraphPrefs) -> Vec<ColKind> {
    let mut o: Vec<ColKind> = Vec::new();
    for k in p
        .col_order
        .iter()
        .filter_map(|&i| ColKind::ALL.get(i as usize).copied())
    {
        if !o.contains(&k) {
            o.push(k);
        }
    }
    for k in ColKind::ALL {
        if !o.contains(&k) {
            o.push(k);
        }
    }
    o
}

fn width(p: &GraphPrefs, k: ColKind) -> f32 {
    match p.col_widths.get(k.index()) {
        Some(&w) if w > 0 => (w as f32).clamp(MIN_W, MAX_W),
        _ => k.default_w(),
    }
}

/// The visible columns, in order, with their widths.
pub(super) fn columns(p: &GraphPrefs) -> Vec<Col> {
    order(p)
        .into_iter()
        .filter(|k| !k.hidden(p))
        .map(|kind| Col {
            kind,
            w: width(p, kind),
        })
        .collect()
}

/// Visible columns adapted to the pane width: auto-hides `Date` below `AUTO_HIDE_DATE_W`
/// unless the user explicitly pinned column widths.
pub(super) fn columns_for_width(p: &GraphPrefs, avail_w: f32) -> Vec<Col> {
    let mut cols = columns(p);
    let pinned = p.col_widths.iter().any(|&w| w > 0);
    if avail_w < AUTO_HIDE_DATE_W && !pinned {
        cols.retain(|c| c.kind != ColKind::Date);
    }
    cols
}

pub(super) fn total(cols: &[Col]) -> f32 {
    cols.iter().map(|c| c.w + GAP).sum()
}

fn set_width(p: &mut GraphPrefs, k: ColKind, w: f32) {
    if p.col_widths.len() < 3 {
        p.col_widths.resize(3, 0);
    }
    p.col_widths[k.index()] = w.clamp(MIN_W, MAX_W).round() as u16;
}

fn move_col(p: &mut GraphPrefs, k: ColKind, delta: isize) {
    let mut o = order(p);
    let Some(i) = o.iter().position(|x| *x == k) else {
        return;
    };
    let j = i as isize + delta;
    if (0..o.len() as isize).contains(&j) {
        o.swap(i, j as usize);
        p.col_order = o.iter().map(|k| k.index() as u8).collect();
    }
}

/// Draws the header in `rect` (above the table), the columns starting at `cols_left`.
pub(super) fn show(ui: &mut Ui, rect: Rect, cols_left: f32, prefs: &mut GraphPrefs, avail_w: f32) {
    let cols = columns_for_width(prefs, avail_w);
    let painter = ui.painter_at(rect);
    let weak = ui.visuals().weak_text_color();
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    let mut x = cols_left;
    for c in cols {
        let r = Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(c.w, rect.height()));
        painter.text(
            r.left_center(),
            egui::Align2::LEFT_CENTER,
            c.kind.title(),
            egui::FontId::proportional(11.0),
            weak,
        );
        crate::ui::probe::record(ui.ctx(), "col-header", c.kind.probe(), r);
        // Resize handle on the column's left edge: the columns sit at the right, so
        // dragging left widens.
        let handle = Rect::from_center_size(
            r.left_center() - egui::vec2(GAP / 2.0, 0.0),
            egui::vec2(8.0, rect.height()),
        );
        let h = ui
            .interact(
                handle,
                egui::Id::unique(("graph-col-resize", c.kind.index())),
                Sense::drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(t("graph.col_resize"));
        painter.line_segment([handle.center_top(), handle.center_bottom()], line);
        if h.dragged() {
            set_width(prefs, c.kind, c.w - h.drag_delta().x);
        }
        crate::ui::probe::record(ui.ctx(), "col-handle", c.kind.probe(), handle);
        let menu = ui.interact(
            r,
            egui::Id::unique(("graph-col-head", c.kind.index())),
            Sense::click(),
        );
        // Painted header: give it a name (screen readers, tests).
        let name = tf("graph.col_header", &[&c.kind.title()]);
        menu.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        menu.context_menu(|ui| {
            if ui.button(t("graph.col_left")).clicked() {
                move_col(prefs, c.kind, -1);
                ui.close();
            }
            if ui.button(t("graph.col_right")).clicked() {
                move_col(prefs, c.kind, 1);
                ui.close();
            }
            if ui.button(t("graph.col_reset")).clicked() {
                prefs.col_order.clear();
                prefs.col_widths.clear();
                ui.close();
            }
        });
        x += c.w + GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_widths_and_moves() {
        let mut p = GraphPrefs::default();
        let kinds = |p: &GraphPrefs| columns(p).iter().map(|c| c.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&p), vec![ColKind::Hash, ColKind::Author, ColKind::Date]);
        move_col(&mut p, ColKind::Date, -1);
        assert_eq!(kinds(&p), vec![ColKind::Hash, ColKind::Date, ColKind::Author]);
        move_col(&mut p, ColKind::Hash, -1); // already first: unchanged
        assert_eq!(kinds(&p)[0], ColKind::Hash);
        set_width(&mut p, ColKind::Author, 1000.0);
        assert_eq!(width(&p, ColKind::Author), MAX_W);
        set_width(&mut p, ColKind::Author, 10.0);
        assert_eq!(width(&p, ColKind::Author), MIN_W);
        p.hide_date = true;
        assert_eq!(kinds(&p), vec![ColKind::Hash, ColKind::Author]);
        p.compact = true;
        assert!(columns(&p).is_empty());
        // Corrupt saved order: unknown and duplicate entries are ignored.
        let q = GraphPrefs {
            col_order: vec![2, 9, 2],
            ..Default::default()
        };
        assert_eq!(kinds(&q), vec![ColKind::Date, ColKind::Hash, ColKind::Author]);
    }

    #[test]
    fn responsive_date_column() {
        let mut p = GraphPrefs::default();
        let kinds =
            |p: &GraphPrefs, w: f32| columns_for_width(p, w).iter().map(|c| c.kind).collect::<Vec<_>>();
        assert_eq!(
            kinds(&p, AUTO_HIDE_DATE_W),
            vec![ColKind::Hash, ColKind::Author, ColKind::Date]
        );
        assert_eq!(
            kinds(&p, AUTO_HIDE_DATE_W - 1.0),
            vec![ColKind::Hash, ColKind::Author]
        );
        // Pinned widths keep Date even on narrow panes.
        set_width(&mut p, ColKind::Author, 120.0);
        assert_eq!(
            kinds(&p, AUTO_HIDE_DATE_W - 1.0),
            vec![ColKind::Hash, ColKind::Author, ColKind::Date]
        );
    }
}
