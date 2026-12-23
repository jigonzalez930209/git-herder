//! Built-in 3-way conflict view. [`hunks`] is a pure line-based diff3 so it can be
//! unit-tested; [`show`] lets the user pick ours / theirs / both per conflicting hunk.
use crisol::egui::{self, Color32, RichText, Ui};
use repo_store::ProjectId;

use crate::app::{App, Cmd};
use crate::i18n::{t, tf};
use crate::ops::GitOp;

/// One region of the merge result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hunk {
    /// Lines both sides agree on (or only one side changed: already resolved).
    Clean(Vec<String>),
    /// Both sides changed the same base region differently.
    Conflict {
        base: Vec<String>,
        ours: Vec<String>,
        theirs: Vec<String>,
    },
}

/// Choice for a conflicting hunk (stored as `u8` in the view state).
pub const OURS: u8 = 0;
pub const THEIRS: u8 = 1;
pub const BOTH: u8 = 2;

/// Matching line pairs `(a_index, b_index)` of the longest common subsequence.
fn lcs(a: &[&str], b: &[&str]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn owned(s: &[&str]) -> Vec<String> {
    s.iter().map(|x| (*x).to_owned()).collect()
}

/// Lines split like [`str::lines`], keeping the `\r` of CRLF files.
fn raw_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    s.strip_suffix('\n').unwrap_or(s).split('\n').collect()
}

/// diff3 merge of `ours` and `theirs` against `base`, split into clean and conflicting hunks.
pub fn hunks(base: &str, ours: &str, theirs: &str) -> Vec<Hunk> {
    // Compared without the line ending, but kept with it: a CRLF file stays CRLF.
    let (raw_a, raw_b) = (raw_lines(ours), raw_lines(theirs));
    let o: Vec<&str> = base.lines().collect();
    let a: Vec<&str> = ours.lines().collect();
    let b: Vec<&str> = theirs.lines().collect();
    // Base lines unchanged on both sides are stable anchors.
    let ma: std::collections::HashMap<usize, usize> = lcs(&o, &a).into_iter().collect();
    let mb: std::collections::HashMap<usize, usize> = lcs(&o, &b).into_iter().collect();
    let mut anchors: Vec<(usize, usize, usize)> = (0..o.len())
        .filter_map(|i| Some((i, *ma.get(&i)?, *mb.get(&i)?)))
        .collect();
    anchors.push((o.len(), a.len(), b.len()));

    let mut out: Vec<Hunk> = Vec::new();
    let push_clean = |out: &mut Vec<Hunk>, lines: Vec<String>| {
        if lines.is_empty() {
            return;
        }
        if let Some(Hunk::Clean(prev)) = out.last_mut() {
            prev.extend(lines);
        } else {
            out.push(Hunk::Clean(lines));
        }
    };
    let (mut po, mut pa, mut pb) = (0, 0, 0);
    for (io, ia, ib) in anchors {
        let (so, sa, sb) = (&o[po..io], &a[pa..ia], &b[pb..ib]);
        let (keep_a, keep_b) = (owned(&raw_a[pa..ia]), owned(&raw_b[pb..ib]));
        if sa == so {
            push_clean(&mut out, keep_b);
        } else if sb == so || sa == sb {
            push_clean(&mut out, keep_a);
        } else {
            out.push(Hunk::Conflict {
                base: owned(so),
                ours: keep_a,
                theirs: keep_b,
            });
        }
        if io < o.len() {
            push_clean(&mut out, vec![raw_a[ia].to_owned()]);
        }
        (po, pa, pb) = (io + 1, ia + 1, ib + 1);
    }
    out
}

/// Build the resolved file from hunks and one choice per conflict.
pub fn resolve(hunks: &[Hunk], choices: &[u8], trailing_newline: bool) -> String {
    let mut lines: Vec<&str> = Vec::new();
    let mut k = 0;
    for h in hunks {
        match h {
            Hunk::Clean(l) => lines.extend(l.iter().map(String::as_str)),
            Hunk::Conflict { ours, theirs, .. } => {
                match choices.get(k).copied().unwrap_or(OURS) {
                    THEIRS => lines.extend(theirs.iter().map(String::as_str)),
                    BOTH => {
                        lines.extend(ours.iter().map(String::as_str));
                        lines.extend(theirs.iter().map(String::as_str));
                    }
                    _ => lines.extend(ours.iter().map(String::as_str)),
                }
                k += 1;
            }
        }
    }
    let mut s = lines.join("\n");
    if trailing_newline && !s.is_empty() {
        s.push('\n');
    }
    s
}

fn code_lines(ui: &mut Ui, lines: &[String], color: Color32) {
    for l in lines {
        let l = l.trim_end_matches('\r');
        ui.label(
            RichText::new(if l.is_empty() { " " } else { l })
                .monospace()
                .color(color),
        );
    }
}

/// The conflict panel shown inside the inspector when a conflicted file is selected.
pub fn show(app: &mut App, ui: &mut Ui, id: ProjectId) -> Vec<Cmd> {
    let mut cmds = Vec::new();
    let ai = app.store.data.settings.ai.enabled;
    let v = app.view(id);
    let Some((path, sides)) = v.conflict.clone() else {
        return cmds;
    };
    if ai
        && crate::ui::style::small_button(ui, t("ai.explain_conflict"))
            .on_hover_text(t("ai.sends_hint"))
            .clicked()
    {
        cmds.push(Cmd::Ai(id, crate::ai::AiTask::ExplainConflict(path.clone())));
    }
    let base = sides[0].clone().unwrap_or_default();
    let (Some(ours), Some(theirs)) = (sides[1].clone(), sides[2].clone()) else {
        // Deleted on one side: only whole-file choices make sense.
        ui.label(tf("conflict.deleted_side", &[&path]));
        ui.horizontal(|ui| {
            if crate::ui::read_only::git_button(ui, t("conflict.take_ours")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::ResolveSide {
                        path: path.clone(),
                        side: git_core::ConflictSide::Ours,
                    },
                ));
            }
            if crate::ui::read_only::git_button(ui, t("conflict.take_theirs")).clicked() {
                cmds.push(Cmd::Git(
                    id,
                    GitOp::ResolveSide {
                        path: path.clone(),
                        side: git_core::ConflictSide::Theirs,
                    },
                ));
            }
        });
        return cmds;
    };
    // Refactor-aware help: one side moved / renamed what the other side edited.
    if v.assists.as_ref().is_none_or(|(p, _)| *p != path) {
        v.assists = Some((
            path.clone(),
            crate::ui::inspector::semantic::assists(&path, &base, &ours, &theirs),
        ));
    }
    if let Some((_, help)) = &v.assists {
        crate::ui::inspector::conflict_assist(ui, help, &mut cmds);
    }
    let hs = hunks(&base, &ours, &theirs);
    let n = hs.iter().filter(|h| matches!(h, Hunk::Conflict { .. })).count();
    if v.conflict_choice.len() != n {
        v.conflict_choice = vec![OURS; n];
    }
    ui.horizontal_wrapped(|ui| {
        ui.strong(&path);
        ui.label(crate::ui::muted(ui, crate::i18n::tn("conflict.count", n, &[&n])));
        if ui.button(t("conflict.close")).clicked() {
            v.conflict = None;
        }
        if crate::ui::read_only::git_button(ui, t("conflict.take_theirs")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::ResolveSide {
                    path: path.clone(),
                    side: git_core::ConflictSide::Theirs,
                },
            ));
        }
        if crate::ui::read_only::git_button(ui, t("conflict.take_ours")).clicked() {
            cmds.push(Cmd::Git(
                id,
                GitOp::ResolveSide {
                    path: path.clone(),
                    side: git_core::ConflictSide::Ours,
                },
            ));
        }
        if crate::ui::read_only::git_scope(ui, |ui| {
            crisol::primary_button(ui, t("conflict.save_resolved"), false).clicked()
        }) {
            let content = resolve(&hs, &v.conflict_choice, ours.ends_with('\n'));
            cmds.push(Cmd::Git(
                id,
                GitOp::ResolveWith {
                    path: path.clone(),
                    content,
                },
            ));
        }
    });
    ui.separator();
    let ours_c = Color32::from_rgb(80, 160, 230);
    let theirs_c = Color32::from_rgb(220, 140, 60);
    egui::ScrollArea::vertical()
        .id_salt(("conflict", id))
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut k = 0;
            for h in &hs {
                match h {
                    Hunk::Clean(lines) => code_lines(ui, lines, ui.visuals().weak_text_color()),
                    Hunk::Conflict {
                        ours: o, theirs: th, ..
                    } => {
                        let choice = &mut v.conflict_choice[k];
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(tf("conflict.hunk", &[&(k + 1)])).strong());
                                ui.radio_value(choice, OURS, t("conflict.ours"));
                                ui.radio_value(choice, THEIRS, t("conflict.theirs"));
                                ui.radio_value(choice, BOTH, t("conflict.both"));
                            });
                            ui.label(RichText::new(t("conflict.ours")).small().color(ours_c));
                            code_lines(ui, o, ours_c);
                            ui.label(RichText::new(t("conflict.theirs")).small().color(theirs_c));
                            code_lines(ui, th, theirs_c);
                        });
                        k += 1;
                    }
                }
            }
        });
    cmds
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_overlapping_changes_merge_cleanly() {
        let h = hunks("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n");
        assert!(h.iter().all(|h| matches!(h, Hunk::Clean(_))));
        assert_eq!(resolve(&h, &[], true), "A\nb\nC\n");
    }

    #[test]
    fn same_region_conflicts_and_resolves_by_choice() {
        let h = hunks("a\nb\nc\n", "a\nX\nc\n", "a\nY\nc\n");
        let conflicts: Vec<_> = h.iter().filter(|h| matches!(h, Hunk::Conflict { .. })).collect();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(resolve(&h, &[OURS], true), "a\nX\nc\n");
        let crlf = hunks("a\r\nb\r\nc\r\n", "a\r\nX\r\nc\r\n", "a\r\nY\r\nc\r\n");
        assert_eq!(resolve(&crlf, &[THEIRS], true), "a\r\nY\r\nc\r\n", "CRLF kept");
        assert_eq!(resolve(&h, &[THEIRS], true), "a\nY\nc\n");
        assert_eq!(resolve(&h, &[BOTH], false), "a\nX\nY\nc");
    }

    #[test]
    fn identical_changes_are_not_conflicts() {
        let h = hunks("a\n", "b\n", "b\n");
        assert_eq!(h, vec![Hunk::Clean(vec!["b".into()])]);
    }

    #[test]
    fn empty_base_with_different_sides_conflicts() {
        assert_eq!(hunks("", "x", "y").len(), 1);
    }
}
