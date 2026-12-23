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

/// The message without the `#` help lines of the commit template. Other lines starting
/// with `#` ("#123 fix login") are the user's.
pub fn without_template(message: &str, template: Option<&str>) -> String {
    let help: Vec<&str> = template
        .unwrap_or_default()
        .lines()
        .filter(|l| l.starts_with('#'))
        .collect();
    let kept: Vec<&str> = message.lines().filter(|l| !help.contains(l)).collect();
    kept.join("\n")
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

/// How one diff line is painted.
pub(crate) struct LineStyle<'a> {
    /// Base text colour.
    pub color: Color32,
    /// Whole-line background (added / removed tint).
    pub line_bg: Color32,
    /// Word-level change range and its background.
    pub hl: Option<(usize, usize)>,
    pub hl_bg: Color32,
    /// Bytes at the start that are a diff prefix (`+`, `-`), painted in `prefix_color`.
    pub prefix: usize,
    pub prefix_color: Color32,
    pub lang: Option<&'a crate::ui::highlight::Lang>,
}

fn token_color(ui: &Ui, t: crate::ui::highlight::Token) -> Color32 {
    use crate::ui::highlight::Token;
    let dark = ui.visuals().dark_mode;
    match (t, dark) {
        (Token::Keyword, true) => Color32::from_rgb(198, 120, 221),
        (Token::Keyword, false) => Color32::from_rgb(160, 30, 150),
        (Token::String, true) => Color32::from_rgb(152, 195, 121),
        (Token::String, false) => Color32::from_rgb(10, 110, 40),
        (Token::Number, true) => Color32::from_rgb(209, 154, 102),
        (Token::Number, false) => Color32::from_rgb(150, 80, 0),
        (Token::Comment, _) => ui.visuals().weak_text_color(),
    }
}

pub(crate) fn line_job(ui: &Ui, text: &str, st: &LineStyle<'_>) -> LayoutJob {
    let font = egui::FontId::monospace(12.0);
    let mut job = LayoutJob::default();
    if text.is_empty() {
        job.append(
            " ",
            0.0,
            egui::TextFormat {
                font_id: font,
                background: st.line_bg,
                ..Default::default()
            },
        );
        return job;
    }
    let body = &text[st.prefix.min(text.len())..];
    let tokens: Vec<_> = st
        .lang
        .map(|l| crate::ui::highlight::tokens(body, l))
        .unwrap_or_default()
        .into_iter()
        .map(|(r, k)| (r.start + st.prefix..r.end + st.prefix, k))
        .collect();
    let hl = st.hl.filter(|(s, e)| e > s && *e <= text.len());
    let mut cuts = vec![0, text.len(), st.prefix.min(text.len())];
    cuts.extend(tokens.iter().flat_map(|(r, _)| [r.start, r.end]));
    if let Some((s, e)) = hl {
        cuts.extend([s, e]);
    }
    cuts.retain(|c| text.is_char_boundary(*c));
    cuts.sort_unstable();
    cuts.dedup();
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let token = tokens
            .iter()
            .find(|(r, _)| r.start <= a && b <= r.end)
            .map(|(_, k)| *k);
        let color = if a < st.prefix {
            st.prefix_color
        } else {
            token.map(|k| token_color(ui, k)).unwrap_or(st.color)
        };
        let in_hl = hl.is_some_and(|(s, e)| s <= a && b <= e);
        job.append(
            &text[a..b],
            0.0,
            egui::TextFormat {
                font_id: font.clone(),
                color,
                background: if in_hl { st.hl_bg } else { st.line_bg },
                italics: token == Some(crate::ui::highlight::Token::Comment),
                ..Default::default()
            },
        );
    }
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
    key: &DiffKey,
    f: &FileDiff,
    staging: Staging,
    cmds: &mut Vec<Cmd>,
) {
    if super::image_diff(ui, v, id, key, f, cmds) {
        return;
    }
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
    // An LFS pointer: the diff shows Git's stand-in, not the file.
    if f.hunks
        .iter()
        .flat_map(|h| &h.lines)
        .any(|l| git_core::repo::is_lfs_pointer(&l.content))
    {
        ui.colored_label(ui.visuals().warn_fg_color, t("lfs.pointer_diff"));
    }
    let weak = ui.visuals().weak_text_color();
    let text = ui.visuals().text_color();
    let lang_rules = crate::ui::highlight::lang_for(f.path());
    let lang = lang_rules.as_ref();
    // Code lines are contiguous; hunks get explicit space instead.
    ui.spacing_mut().item_spacing.y = 0.0;
    for (hi, h) in f.hunks.iter().enumerate() {
        ui.add_space(crate::ui::style::ITEM_Y);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&h.header)
                    .monospace()
                    .color(ui.visuals().hyperlink_color),
            );
            if staging != Staging::None && v.ignore_ws {
                // The patch would lack the hidden changes and not apply.
                ui.label(crate::ui::muted(ui, t("diff.ws_no_staging")));
            } else if staging != Staging::None {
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
                if crate::ui::read_only::git_small_button(ui, label).clicked() {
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
                    let text = crate::i18n::tn(label, picked.len(), &[&picked.len()]);
                    if crate::ui::read_only::git_small_button(ui, text).clicked() {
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
                if !reverse && crate::ui::read_only::git_small_button(ui, t("diff.discard_hunk")).clicked() {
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
                                let st = LineStyle {
                                    color: weak,
                                    line_bg: Color32::TRANSPARENT,
                                    hl: None,
                                    hl_bg: Color32::TRANSPARENT,
                                    prefix: 0,
                                    prefix_color: weak,
                                    lang,
                                };
                                ui.label(line_job(ui, &l.content, &st));
                                ui.label(line_job(ui, &l.content, &st));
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
                                            &LineStyle {
                                                color: text,
                                                line_bg: DEL.gamma_multiply(0.12),
                                                hl: hl[i],
                                                hl_bg: DEL.gamma_multiply(0.35),
                                                prefix: 0,
                                                prefix_color: DEL,
                                                lang,
                                            },
                                        )),
                                        None => ui.label(""),
                                    };
                                    match right {
                                        Some(i) => ui.label(line_job(
                                            ui,
                                            &h.lines[i].content,
                                            &LineStyle {
                                                color: text,
                                                line_bg: ADD.gamma_multiply(0.12),
                                                hl: hl[i],
                                                hl_bg: ADD.gamma_multiply(0.35),
                                                prefix: 0,
                                                prefix_color: ADD,
                                                lang,
                                            },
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
                    let changed = matches!(l.kind, LineKind::Added | LineKind::Removed);
                    let st = LineStyle {
                        color: if changed { text } else { color },
                        line_bg: if changed {
                            color.gamma_multiply(0.12)
                        } else {
                            Color32::TRANSPARENT
                        },
                        hl: hl[li].map(|(s, e)| (s + 1, e + 1)),
                        hl_bg: color.gamma_multiply(0.35),
                        prefix: 1,
                        prefix_color: color,
                        lang,
                    };
                    let mut job = line_job(ui, &format!("{prefix}{}", l.content), &st);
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
                file_diff(ui, v, id, &key, f, staging, cmds);
            });
    }
}
