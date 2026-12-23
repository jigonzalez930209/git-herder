//! The lines of one hunk, unified or side by side. Every line has the same height and
//! only the visible ones are laid out, so a diff of many thousand lines stays fluid.
use super::*;

/// Runs `add` for the rows inside the clip rectangle, reserving the room of all `n`.
pub(crate) fn visible_rows(ui: &mut Ui, n: usize, row_h: f32, mut add: impl FnMut(&mut Ui, usize)) {
    let top = ui.cursor().top();
    let clip = ui.clip_rect();
    let first = (((clip.top() - top) / row_h).floor().max(0.0) as usize).min(n);
    let last = (((clip.bottom() - top) / row_h).ceil().max(0.0) as usize).min(n);
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.add_space(first as f32 * row_h);
    for i in first..last {
        let size = egui::vec2(ui.available_width(), row_h);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.set_min_height(row_h);
            add(ui, i);
        });
    }
    ui.add_space((n - last.max(first)) as f32 * row_h);
}

/// Height of a line of code.
pub(crate) fn code_row_h(ui: &Ui) -> f32 {
    (ui.text_style_height(&egui::TextStyle::Monospace) + 4.0).ceil()
}

/// Line pairs shown next to each other: unchanged lines on both sides, removed runs
/// beside the added run that follows.
pub(crate) fn side_rows(lines: &[git_core::diff::DiffLine]) -> Vec<(Option<usize>, Option<usize>)> {
    let mut rows = Vec::new();
    let mut li = 0;
    while li < lines.len() {
        if !matches!(lines[li].kind, LineKind::Added | LineKind::Removed) {
            rows.push((Some(li), Some(li)));
            li += 1;
            continue;
        }
        let rs = li;
        while li < lines.len() && lines[li].kind == LineKind::Removed {
            li += 1;
        }
        let added = li;
        while li < lines.len() && lines[li].kind == LineKind::Added {
            li += 1;
        }
        for k in 0..(added - rs).max(li - added) {
            rows.push((
                (rs + k < added).then_some(rs + k),
                (added + k < li).then_some(added + k),
            ));
        }
    }
    rows
}

pub(crate) fn hunk_rows(
    ui: &mut Ui,
    v: &mut RepoView,
    hi: usize,
    h: &git_core::diff::Hunk,
    selectable: bool,
    lang: Option<&crate::ui::highlight::Lang>,
) {
    let row_h = code_row_h(ui);
    if v.side_by_side {
        let rows = side_rows(&h.lines);
        // Half of the visible width each: the new version never falls outside the panel.
        let half = ((ui.clip_rect().width().min(ui.available_width()) - 16.0) / 2.0).max(80.0);
        visible_rows(ui, rows.len(), row_h, |ui, i| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (left, li) in [(true, rows[i].0), (false, rows[i].1)] {
                let size = egui::vec2(half, row_h);
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.set_min_size(size);
                    if let Some(li) = li {
                        side_cell(ui, h, li, left, lang);
                    }
                });
            }
        });
        return;
    }
    // Lines out of view do not widen the content: reserve the longest one.
    let longest = h.lines.iter().map(|l| l.content.len()).max().unwrap_or(0);
    ui.set_min_width((longest.min(2_000) + 14) as f32 * 7.3);
    visible_rows(ui, h.lines.len(), row_h, |ui, li| {
        unified_row(ui, v, (hi, li), h, selectable, lang)
    });
}

fn numbers(ui: &Ui, text: String) -> RichText {
    RichText::new(text)
        .monospace()
        .small()
        .color(ui.visuals().weak_text_color())
}

/// Colour of an added / removed line, `None` for the rest.
fn change_color(kind: LineKind) -> Option<Color32> {
    match kind {
        LineKind::Added => Some(ADD),
        LineKind::Removed => Some(DEL),
        LineKind::Context | LineKind::NoNewline => None,
    }
}

/// The whole row is tinted, so changed blocks read as one piece.
fn tint(ui: &Ui, color: Option<Color32>) {
    if let Some(c) = color {
        ui.painter()
            .rect_filled(ui.max_rect(), 0.0, c.gamma_multiply(0.12));
    }
}

fn side_cell(
    ui: &mut Ui,
    h: &git_core::diff::Hunk,
    li: usize,
    left: bool,
    lang: Option<&crate::ui::highlight::Lang>,
) {
    let l = &h.lines[li];
    let color = change_color(l.kind);
    tint(ui, color);
    ui.spacing_mut().item_spacing.x = 4.0;
    let no = if left { l.old_no } else { l.new_no };
    let no = no.map(|n| n.to_string()).unwrap_or_default();
    ui.label(numbers(ui, format!("{no:>5}")));
    let st = LineStyle {
        color: color.map_or(ui.visuals().weak_text_color(), |_| ui.visuals().text_color()),
        line_bg: Color32::TRANSPARENT,
        hl: highlight(&h.lines, li),
        hl_bg: color.unwrap_or(ADD).gamma_multiply(0.35),
        prefix: 0,
        prefix_color: ADD,
        lang,
    };
    ui.add(egui::Label::new(line_job(ui, &l.content, &st)).truncate());
}

fn unified_row(
    ui: &mut Ui,
    v: &mut RepoView,
    at: (usize, usize),
    h: &git_core::diff::Hunk,
    selectable: bool,
    lang: Option<&crate::ui::highlight::Lang>,
) {
    let l = &h.lines[at.1];
    let changed = change_color(l.kind);
    tint(ui, changed);
    ui.spacing_mut().item_spacing.x = 4.0;
    let (text, weak) = (ui.visuals().text_color(), ui.visuals().weak_text_color());
    let (prefix, color) = match l.kind {
        LineKind::Added => ("+", ADD),
        LineKind::Removed => ("-", DEL),
        LineKind::Context => (" ", text),
        LineKind::NoNewline => ("\\", weak),
    };
    let nums = format!(
        "{:>5} {:>5}",
        l.old_no.map(|n| n.to_string()).unwrap_or_default(),
        l.new_no.map(|n| n.to_string()).unwrap_or_default()
    );
    let selectable = selectable && changed.is_some();
    let sense = if selectable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let mut r = ui.add(egui::Label::new(numbers(ui, nums)).sense(sense));
    if selectable {
        r = r.on_hover_text(t("diff.pick_line"));
    }
    if selectable && r.clicked() && !v.line_sel.remove(&at) {
        v.line_sel.insert(at);
    }
    let st = LineStyle {
        color: if changed.is_some() { text } else { color },
        line_bg: Color32::TRANSPARENT,
        hl: highlight(&h.lines, at.1).map(|(s, e)| (s + 1, e + 1)),
        hl_bg: color.gamma_multiply(0.35),
        prefix: 1,
        prefix_color: color,
        lang,
    };
    let mut job = line_job(ui, &format!("{prefix}{}", l.content), &st);
    if v.line_sel.contains(&at) {
        job.sections
            .iter_mut()
            .for_each(|s| s.format.background = ui.visuals().selection.bg_fill);
    }
    ui.add(egui::Label::new(job).extend());
}

/// Word-level change of line `i`: a removed run is paired with the added run after it.
fn highlight(lines: &[git_core::diff::DiffLine], i: usize) -> Option<(usize, usize)> {
    let kind = lines[i].kind;
    if !matches!(kind, LineKind::Added | LineKind::Removed) {
        return None;
    }
    let start_of = |mut k: usize, kind: LineKind| {
        while k > 0 && lines[k - 1].kind == kind {
            k -= 1;
        }
        k
    };
    let (removed, added) = if kind == LineKind::Removed {
        let len = lines[i..]
            .iter()
            .take_while(|l| l.kind == LineKind::Removed)
            .count();
        let start = start_of(i, LineKind::Removed);
        (i, i + len + (i - start))
    } else {
        let start = start_of(i, LineKind::Added);
        (start_of(start, LineKind::Removed) + (i - start), i)
    };
    let pair = |k: usize, want: LineKind| lines.get(k).filter(|l| l.kind == want);
    let a = pair(removed, LineKind::Removed)?;
    let b = pair(added, LineKind::Added)?;
    let (x, y) = changed_span(&a.content, &b.content);
    Some(if kind == LineKind::Removed { x } else { y })
}

#[cfg(test)]
mod tests {
    use super::*;
    use git_core::diff::DiffLine;

    fn line(kind: LineKind, content: &str) -> DiffLine {
        DiffLine {
            kind,
            content: content.into(),
            old_no: None,
            new_no: None,
        }
    }

    #[test]
    fn runs_are_paired() {
        use LineKind::{Added as A, Context as C, Removed as R};
        let l = [
            line(C, "x"),
            line(R, "a1"),
            line(R, "b1"),
            line(A, "a2"),
            line(C, "y"),
            line(A, "new"),
        ];
        assert_eq!(
            side_rows(&l),
            [
                (Some(0), Some(0)),
                (Some(1), Some(3)),
                (Some(2), None),
                (Some(4), Some(4)),
                (None, Some(5))
            ]
        );
        let spans: Vec<_> = (0..l.len()).map(|i| highlight(&l, i)).collect();
        assert_eq!(spans, [None, Some((1, 2)), None, Some((1, 2)), None, None]);
    }
}
