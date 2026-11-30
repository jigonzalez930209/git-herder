//! Diff viewer: word-level highlights, unified / side-by-side rendering, hunk and line staging.
use super::*;

// ------------------------------------------------------------------ pure helpers

/// Split two lines into (common prefix, changed middle, common suffix) byte ranges of
/// each line, for word-level highlighting. Ranges always fall on char boundaries.
pub fn changed_span(a: &str, b: &str) -> ((usize, usize), (usize, usize)) {
    let pre = a
        .char_indices()
        .zip(b.chars())
        .take_while(|((_, x), y)| x == y)
        .map(|((i, x), _)| i + x.len_utf8())
        .last()
        .unwrap_or(0);
    let (ra, rb) = (&a[pre..], &b[pre..]);
    let suf: usize = ra
        .chars()
        .rev()
        .zip(rb.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum();
    (
        (pre, a.len() - suf.min(ra.len())),
        (pre, b.len() - suf.min(rb.len())),
    )
}

/// Append `Co-authored-by` trailers (one per non-empty comma separated entry).
pub fn with_coauthors(message: &str, coauthors: &str) -> String {
    let list: Vec<&str> = coauthors
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() {
        return message.trim_end().to_owned();
    }
    let mut m = message.trim_end().to_owned();
    m.push_str("\n\n");
    m.push_str(
        &list
            .iter()
            .map(|c| format!("Co-authored-by: {c}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    m
}

/// Length of the subject line and the longest body line (50/72 counters).
pub fn message_metrics(message: &str) -> (usize, usize) {
    let mut lines = message.lines();
    let subject = lines.next().map(|l| l.chars().count()).unwrap_or(0);
    let body = lines.skip(1).map(|l| l.chars().count()).max().unwrap_or(0);
    (subject, body)
}

// ------------------------------------------------------------------ diff viewer

pub(crate) fn line_job(
    ui: &Ui,
    text: &str,
    color: Color32,
    hl: Option<(usize, usize)>,
    bg: Color32,
) -> LayoutJob {
    let font = egui::FontId::monospace(12.0);
    let mut job = LayoutJob::default();
    let fmt = |background| egui::TextFormat {
        font_id: font.clone(),
        color,
        background,
        ..Default::default()
    };
    match hl {
        Some((s, e)) if e > s && e <= text.len() => {
            job.append(&text[..s], 0.0, fmt(Color32::TRANSPARENT));
            job.append(&text[s..e], 0.0, fmt(bg));
            job.append(&text[e..], 0.0, fmt(Color32::TRANSPARENT));
        }
        _ => job.append(
            if text.is_empty() { " " } else { text },
            0.0,
            fmt(Color32::TRANSPARENT),
        ),
    }
    let _ = ui;
    job
}

/// Word-level highlight ranges for every line of a hunk (removed/added runs are paired).
pub(crate) fn hunk_highlights(lines: &[git_core::diff::DiffLine]) -> Vec<Option<(usize, usize)>> {
    let mut out = vec![None; lines.len()];
    let mut i = 0;
    while i < lines.len() {
        if lines[i].kind != LineKind::Removed {
            i += 1;
            continue;
        }
        let rs = i;
        while i < lines.len() && lines[i].kind == LineKind::Removed {
            i += 1;
        }
        let as_ = i;
        while i < lines.len() && lines[i].kind == LineKind::Added {
            i += 1;
        }
        for k in 0..(as_ - rs).min(i - as_) {
            let (a, b) = changed_span(&lines[rs + k].content, &lines[as_ + k].content);
            out[rs + k] = Some(a);
            out[as_ + k] = Some(b);
        }
    }
    out
}

/// Which line-level action the diff offers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Staging {
    None,
    Stage,
    Unstage,
}

pub(crate) fn file_diff(
    ui: &mut Ui,
    v: &mut RepoView,
    id: ProjectId,
    f: &FileDiff,
    staging: Staging,
    cmds: &mut Vec<Cmd>,
) {
    if f.binary {
        ui.label(crate::ui::muted(ui, t("diff.binary")));
        return;
    }
    if f.hunks.is_empty() {
        let msg = match (&f.old_mode, &f.new_mode) {
            (Some(a), Some(b)) if a != b => tf("diff.mode_change", &[a, b]),
            _ => t("diff.no_changes").to_owned(),
        };
        ui.label(crate::ui::muted(ui, msg));
        return;
    }
    let weak = ui.visuals().weak_text_color();
    let text = ui.visuals().text_color();
    for (hi, h) in f.hunks.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&h.header)
                    .monospace()
                    .color(ui.visuals().hyperlink_color),
            );
            if staging != Staging::None {
                let reverse = staging == Staging::Unstage;
                let all: BTreeSet<usize> = (0..h.lines.len())
                    .filter(|i| h.lines[*i].kind != LineKind::Context)
                    .collect();
                let picked: BTreeSet<usize> = v
                    .line_sel
                    .iter()
                    .filter(|(a, _)| *a == hi)
                    .map(|(_, l)| *l)
                    .collect();
                let label = if reverse {
                    t("diff.unstage_hunk")
                } else {
                    t("diff.stage_hunk")
                };
                if ui.small_button(label).clicked() {
                    cmds.push(Cmd::Git(
                        id,
                        GitOp::StageLines {
                            file: Box::new(f.clone()),
                            hunk: hi,
                            lines: all.clone(),
                            reverse,
                        },
                    ));
                }
                if !picked.is_empty() {
                    let label = if reverse {
                        t("diff.unstage_lines")
                    } else {
                        t("diff.stage_lines")
                    };
                    if ui.small_button(tf(label, &[&picked.len()])).clicked() {
                        cmds.push(Cmd::Git(
                            id,
                            GitOp::StageLines {
                                file: Box::new(f.clone()),
                                hunk: hi,
                                lines: picked.clone(),
                                reverse,
                            },
                        ));
                    }
                }
                if !reverse && ui.small_button(t("diff.discard_hunk")).clicked() {
                    let lines = if picked.is_empty() { all } else { picked };
                    cmds.push(Cmd::Git(
                        id,
                        GitOp::DiscardLines {
                            file: Box::new(f.clone()),
                            hunk: hi,
                            lines,
                        },
                    ));
                }
            }
        });
        let hl = hunk_highlights(&h.lines);
        if v.side_by_side {
            egui::Grid::new(("sbs", hi, f.path()))
                .num_columns(2)
                .spacing([6.0, 0.0])
                .show(ui, |ui| {
                    let mut li = 0;
                    while li < h.lines.len() {
                        let l = &h.lines[li];
                        match l.kind {
                            LineKind::Context | LineKind::NoNewline => {
                                ui.label(line_job(ui, &l.content, weak, None, Color32::TRANSPARENT));
                                ui.label(line_job(ui, &l.content, weak, None, Color32::TRANSPARENT));
                                ui.end_row();
                                li += 1;
                            }
                            _ => {
                                let rs = li;
                                while li < h.lines.len() && h.lines[li].kind == LineKind::Removed {
                                    li += 1;
                                }
                                let as_ = li;
                                while li < h.lines.len() && h.lines[li].kind == LineKind::Added {
                                    li += 1;
                                }
                                for k in 0..(as_ - rs).max(li - as_) {
                                    let left = (rs + k < as_).then(|| rs + k);
                                    let right = (as_ + k < li).then(|| as_ + k);
                                    match left {
                                        Some(i) => ui.label(line_job(
                                            ui,
                                            &h.lines[i].content,
                                            DEL,
                                            hl[i],
                                            DEL.gamma_multiply(0.35),
                                        )),
                                        None => ui.label(""),
                                    };
                                    match right {
                                        Some(i) => ui.label(line_job(
                                            ui,
                                            &h.lines[i].content,
                                            ADD,
                                            hl[i],
                                            ADD.gamma_multiply(0.35),
                                        )),
                                        None => ui.label(""),
                                    };
                                    ui.end_row();
                                }
                            }
                        }
                    }
                });
        } else {
            for (li, l) in h.lines.iter().enumerate() {
                let (prefix, color) = match l.kind {
                    LineKind::Added => ("+", ADD),
                    LineKind::Removed => ("-", DEL),
                    LineKind::Context => (" ", text),
                    LineKind::NoNewline => ("\\", weak),
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let nums = format!(
                        "{:>5} {:>5}",
                        l.old_no.map(|n| n.to_string()).unwrap_or_default(),
                        l.new_no.map(|n| n.to_string()).unwrap_or_default()
                    );
                    let selectable =
                        staging != Staging::None && matches!(l.kind, LineKind::Added | LineKind::Removed);
                    let selected = v.line_sel.contains(&(hi, li));
                    let r = ui.add(
                        egui::Label::new(RichText::new(nums).monospace().small().color(weak)).sense(
                            if selectable {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        ),
                    );
                    if selectable && r.clicked() && !v.line_sel.remove(&(hi, li)) {
                        v.line_sel.insert((hi, li));
                    }
                    let mut job = line_job(
                        ui,
                        &format!("{prefix}{}", l.content),
                        color,
                        hl[li].map(|(s, e)| (s + 1, e + 1)),
                        color.gamma_multiply(0.35),
                    );
                    if selected {
                        job.sections
                            .iter_mut()
                            .for_each(|s| s.format.background = ui.visuals().selection.bg_fill);
                    }
                    ui.label(job);
                });
            }
        }
    }
}

pub(crate) fn diff_panel(ui: &mut Ui, v: &mut RepoView, id: ProjectId, cmds: &mut Vec<Cmd>) {
    ui.horizontal(|ui| {
        ui.toggle_value(&mut v.side_by_side, t("diff.side_by_side"));
        if ui.toggle_value(&mut v.ignore_ws, t("diff.ignore_ws")).changed()
            && let Some((key, _)) = &v.diff
        {
            cmds.push(Cmd::LoadDiff(id, key.clone()));
        }
        if v.diff_loading {
            ui.spinner();
        }
    });
    let Some((key, files)) = v.diff.clone() else {
        return;
    };
    let staging = match key {
        DiffKey::Unstaged(_) | DiffKey::Untracked(_) => Staging::Stage,
        DiffKey::Staged(_) => Staging::Unstage,
        _ => Staging::None,
    };
    let only = v
        .selected_file
        .as_ref()
        .filter(|(k, _)| *k == key)
        .map(|(_, p)| p.clone());
    for f in files
        .iter()
        .filter(|f| only.as_deref().is_none_or(|p| f.path() == p))
    {
        let title = match (&f.similarity, f.old_path != f.new_path) {
            (Some(s), true) => format!("{} -> {} ({s}%)", f.old_path, f.new_path),
            _ => f.path().to_owned(),
        };
        egui::CollapsingHeader::new(RichText::new(title).monospace().strong())
            .id_salt(("df", f.path(), id))
            .default_open(true)
            .show(ui, |ui| {
                file_diff(ui, v, id, f, staging, cmds);
            });
    }
}
