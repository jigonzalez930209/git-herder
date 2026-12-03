//! Row geometry of the graph: a commit with more ref badges than fit next to its summary
//! wraps them onto extra lines (the row grows taller) instead of widening the pane.
use crisol::egui::{Color32, Ui};
use git_core::{Commit, RefLabel};

use crate::ui::style::{BADGE_H, BadgeKind};

use super::ROW_H;

/// What a screen reader says for a row: summary, refs, short hash, author (or the
/// uncommitted changes).
pub(super) fn a11y(c: Option<&Commit>, uncommitted: usize) -> String {
    match c {
        Some(c) => {
            let refs: Vec<&str> = c.refs.iter().map(|r| r.name()).collect();
            let refs = if refs.is_empty() {
                String::new()
            } else {
                format!(" [{}]", refs.join(", "))
            };
            format!("{}{refs}, {}, {}", c.summary, c.short(), c.author_name)
        }
        None => crate::i18n::tf("graph.uncommitted", &[&uncommitted]),
    }
}

/// Ghost commit on the uncommitted-changes row: the commit being written.
pub(super) fn ghost(ui: &mut Ui, v: &crate::state::RepoView) {
    let staged = v.status.as_ref().map(|s| s.staged()).unwrap_or(0);
    let subject = v.commit_box.message.lines().next().unwrap_or("").trim();
    if staged > 0 && !subject.is_empty() {
        ui.label(
            crisol::egui::RichText::new(crate::i18n::tf("graph.ghost", &[&subject, &staged]))
                .italics()
                .weak(),
        );
    }
}

/// Height of each extra badge line.
pub(super) const LINE_H: f32 = BADGE_H + 4.0;
/// Gap between badges on a line.
pub(super) const BADGE_GAP: f32 = 4.0;
/// The summary keeps at least this much room next to the badges.
const MIN_SUMMARY: f32 = 120.0;

pub(super) struct RefBadge<'a> {
    pub icon: &'static str,
    pub text: std::borrow::Cow<'a, str>,
    pub color: Color32,
    pub kind: BadgeKind,
}

/// Ref badges of a commit: icon + name, colour never the only signal. With forge data,
/// a branch with a pull request gets a `#N ✓` badge (CI state) and a commit with a CI
/// run its state.
pub(super) fn ref_badges<'a>(
    c: &'a Commit,
    hide_tags: bool,
    hide_remotes: bool,
    forge: Option<&crate::forge::ForgeData>,
    radar: Option<&crate::engine::radar::RadarReport>,
    plugins: Option<&[plugin_host::Decoration]>,
) -> Vec<RefBadge<'a>> {
    let b = |icon, text: &'a str, color, kind| RefBadge {
        icon,
        text: text.into(),
        color,
        kind,
    };
    let mut out: Vec<RefBadge<'a>> = c
        .refs
        .iter()
        .filter_map(|r| match r {
            RefLabel::HeadBranch(n) => Some(b(
                "git-branch",
                n.as_str(),
                Color32::from_rgb(46, 160, 67),
                BadgeKind::Solid,
            )),
            RefLabel::Head => Some(b(
                "crosshair",
                "HEAD",
                Color32::from_rgb(207, 34, 46),
                BadgeKind::Solid,
            )),
            RefLabel::Local(n) => Some(b(
                "git-branch",
                n.as_str(),
                Color32::from_rgb(9, 105, 218),
                BadgeKind::Soft,
            )),
            RefLabel::Remote(n) if !hide_remotes => Some(b(
                "cloud",
                n.as_str(),
                Color32::from_rgb(110, 119, 129),
                BadgeKind::Outline,
            )),
            RefLabel::Tag(n) if !hide_tags => Some(b(
                "tag",
                n.as_str(),
                Color32::from_rgb(191, 135, 0),
                BadgeKind::Soft,
            )),
            RefLabel::Stash => Some(b(
                "archive",
                "stash",
                Color32::from_rgb(110, 119, 129),
                BadgeKind::Outline,
            )),
            _ => None,
        })
        .collect();
    // Conflict Radar: a branch the current one would conflict with.
    if let Some(r) = radar {
        for x in &c.refs {
            if let RefLabel::Local(n) | RefLabel::Remote(n) = x
                && r.risky(n)
            {
                out.push(RefBadge {
                    icon: "triangle-alert",
                    text: crate::i18n::t("radar.badge").into(),
                    color: Color32::from_rgb(207, 34, 46),
                    kind: BadgeKind::Soft,
                });
            }
        }
    }
    // Plugin badges (Settings → Plugins): plain text, the plugin named in the Commit view.
    for d in plugins.unwrap_or_default() {
        out.push(RefBadge {
            icon: "puzzle",
            text: d.badge.text.clone().into(),
            color: plugin_tone(d.badge.tone),
            kind: BadgeKind::Outline,
        });
    }
    let Some(f) = forge else { return out };
    let ci_color = |s: Option<crate::forge::CiState>| match s {
        Some(crate::forge::CiState::Success) => Color32::from_rgb(46, 160, 67),
        Some(crate::forge::CiState::Failure) => Color32::from_rgb(207, 34, 46),
        Some(crate::forge::CiState::Running) => Color32::from_rgb(191, 135, 0),
        None => Color32::from_rgb(110, 119, 129),
    };
    let mut with_pr = false;
    for r in &c.refs {
        if let RefLabel::Local(n) | RefLabel::HeadBranch(n) = r
            && let Some(p) = f.pr_for(n)
        {
            let ci = f.ci_for_branch(n);
            let sym = ci.map(|s| format!(" {}", s.symbol())).unwrap_or_default();
            out.push(RefBadge {
                icon: "git-pull-request",
                text: format!("#{}{sym}", p.number).into(),
                color: ci_color(ci),
                kind: BadgeKind::Outline,
            });
            with_pr = true;
        }
    }
    if !with_pr && let Some(ci) = f.ci_for_commit(&c.oid) {
        out.push(RefBadge {
            icon: "circle-check",
            text: format!("CI {}", ci.symbol()).into(),
            color: ci_color(Some(ci)),
            kind: BadgeKind::Outline,
        });
    }
    out
}

pub(crate) fn plugin_tone(t: plugin_host::Tone) -> Color32 {
    match t {
        plugin_host::Tone::Info => Color32::from_rgb(9, 105, 218),
        plugin_host::Tone::Ok => Color32::from_rgb(46, 160, 67),
        plugin_host::Tone::Warn => Color32::from_rgb(191, 135, 0),
        plugin_host::Tone::Error => Color32::from_rgb(207, 34, 46),
    }
}

/// Splits badges of the given widths into lines no wider than `budget` (a badge wider
/// than the budget gets a line of its own and is clipped). Returns the number of badges
/// on each line and the widest line.
pub(super) fn wrap(widths: &[f32], budget: f32) -> (Vec<usize>, f32) {
    let mut lines: Vec<usize> = Vec::new();
    let (mut line_w, mut widest) = (0.0_f32, 0.0_f32);
    for &w in widths {
        match lines.last_mut() {
            Some(n) if line_w + BADGE_GAP + w <= budget => {
                *n += 1;
                line_w += BADGE_GAP + w;
            }
            _ => {
                lines.push(1);
                line_w = w;
            }
        }
        widest = widest.max(line_w.min(budget));
    }
    (lines, widest)
}

/// Room for the badges of a row whose text area is `text_w` wide with `cols` taken by
/// the right-hand columns.
pub(super) fn budget(text_w: f32, cols: f32) -> f32 {
    (text_w - cols - MIN_SUMMARY).max(60.0)
}

pub(super) fn row_height(lines: usize) -> f32 {
    ROW_H + lines.saturating_sub(1) as f32 * LINE_H
}

/// Widths of each badge of `c`, as drawn.
pub(super) fn widths(ui: &Ui, badges: &[RefBadge<'_>]) -> Vec<f32> {
    badges
        .iter()
        .map(|b| crate::ui::style::badge_width(ui, true, &b.text))
        .collect()
}

/// Top of each row (plus the total height at the end) for `heights`.
pub(super) fn offsets(heights: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut out = vec![0.0];
    let mut y = 0.0;
    for h in heights {
        y += h;
        out.push(y);
    }
    out
}

/// Row under the vertical position `y` (clamped to the last row).
pub(super) fn row_at(offsets: &[f32], y: f32) -> usize {
    offsets[1..]
        .partition_point(|&end| end <= y)
        .min(offsets.len().saturating_sub(2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_wrap_to_the_budget() {
        let (lines, widest) = wrap(&[50.0, 50.0, 50.0], 110.0);
        assert_eq!(lines, vec![2, 1]);
        assert_eq!(widest, 104.0);
        assert_eq!(wrap(&[50.0, 50.0], 200.0).0, vec![2]);
        // A badge wider than the budget is alone on its line and does not widen the block.
        let (lines, widest) = wrap(&[300.0, 20.0], 100.0);
        assert_eq!(lines, vec![1, 1]);
        assert_eq!(widest, 100.0);
        assert!(wrap(&[], 100.0).0.is_empty());
    }

    #[test]
    fn offsets_and_row_lookup() {
        let off = offsets([26.0, 48.0, 26.0].into_iter());
        assert_eq!(off, vec![0.0, 26.0, 74.0, 100.0]);
        assert_eq!(row_at(&off, 0.0), 0);
        assert_eq!(row_at(&off, 25.9), 0);
        assert_eq!(row_at(&off, 26.0), 1);
        assert_eq!(row_at(&off, 99.0), 2);
        assert_eq!(row_at(&off, 500.0), 2);
        assert_eq!(row_height(1), ROW_H);
        assert_eq!(row_height(3), ROW_H + 2.0 * LINE_H);
    }
}
