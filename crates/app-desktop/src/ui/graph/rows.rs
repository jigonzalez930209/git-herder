//! Row geometry of the graph: a commit with more ref badges than fit next to its summary
//! wraps them onto extra lines (the row grows taller) instead of widening the pane.
use crisol::egui::{self, Color32, Rect, Response, Ui};
use git_core::{Commit, RefLabel};
use repo_store::ProjectId;

use crate::app::Cmd;
use crate::ui::style::{BADGE_H, BadgeKind};

use super::ROW_H;

pub(super) const COMPACT_BADGE_W: f32 = 100.0;
pub(super) const COMPACT_MAX_LINES: usize = 5;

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
    pub tip: std::borrow::Cow<'a, str>,
    pub color: Color32,
    pub kind: BadgeKind,
    pub branch: Option<(String, bool)>,
}

pub(super) fn checkout_op(name: &str, remote: bool) -> crate::ops::GitOp {
    if remote {
        crate::ops::GitOp::CheckoutRemote {
            remote_branch: name.to_owned(),
            local: name.split_once('/').map(|x| x.1).unwrap_or(name).to_owned(),
        }
    } else {
        crate::ops::GitOp::Checkout {
            target: name.to_owned(),
            auto_stash: false,
        }
    }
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
    let b = |icon, text: &'a str, tip: &'a str, color, kind, branch| RefBadge {
        icon,
        text: text.into(),
        tip: tip.into(),
        color,
        kind,
        branch,
    };
    let mut locals: Vec<RefBadge<'a>> = Vec::new();
    let mut others: Vec<RefBadge<'a>> = Vec::new();
    for r in &c.refs {
        match r {
            RefLabel::HeadBranch(n) => locals.push(b(
                "git-branch",
                n.as_str(),
                n.as_str(),
                Color32::from_rgb(46, 160, 67),
                BadgeKind::Solid,
                None,
            )),
            RefLabel::Local(n) => locals.push(b(
                "git-branch",
                n.as_str(),
                n.as_str(),
                Color32::from_rgb(9, 105, 218),
                BadgeKind::Soft,
                Some((n.clone(), false)),
            )),
            RefLabel::Head => others.push(b(
                "crosshair",
                "HEAD",
                "HEAD",
                Color32::from_rgb(207, 34, 46),
                BadgeKind::Solid,
                None,
            )),
            RefLabel::Remote(n) if !hide_remotes => others.push(b(
                "cloud",
                n.as_str(),
                n.as_str(),
                Color32::from_rgb(110, 119, 129),
                BadgeKind::Outline,
                Some((n.clone(), true)),
            )),
            RefLabel::Tag(n) if !hide_tags => others.push(b(
                "tag",
                "",
                n.as_str(),
                Color32::from_rgb(191, 135, 0),
                BadgeKind::Soft,
                None,
            )),
            RefLabel::Stash => others.push(b(
                "archive",
                "",
                "stash",
                Color32::from_rgb(110, 119, 129),
                BadgeKind::Outline,
                None,
            )),
            _ => {}
        }
    }
    let mut out = locals;
    out.extend(others);
    // Conflict Radar: a branch the current one would conflict with.
    if let Some(r) = radar {
        for x in &c.refs {
            if let RefLabel::Local(n) | RefLabel::Remote(n) = x
                && r.risky(n)
            {
                out.push(RefBadge {
                    icon: "triangle-alert",
                    text: "".into(),
                    tip: crate::i18n::t("radar.badge").into(),
                    color: Color32::from_rgb(207, 34, 46),
                    kind: BadgeKind::Soft,
                    branch: None,
                });
            }
        }
    }
    // Plugin badges (Settings → Plugins): icon-only in graph, full text in tooltip & Commit view.
    for d in plugins.unwrap_or_default() {
        out.push(RefBadge {
            icon: "puzzle",
            text: "".into(),
            tip: d.badge.text.clone().into(),
            color: plugin_tone(d.badge.tone),
            kind: BadgeKind::Outline,
            branch: None,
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
                text: "".into(),
                tip: format!("#{}{sym}", p.number).into(),
                color: ci_color(ci),
                kind: BadgeKind::Outline,
                branch: None,
            });
            with_pr = true;
        }
    }
    if !with_pr && let Some(ci) = f.ci_for_commit(&c.oid) {
        out.push(RefBadge {
            icon: "circle-check",
            text: "".into(),
            tip: format!("CI {}", ci.symbol()).into(),
            color: ci_color(Some(ci)),
            kind: BadgeKind::Outline,
            branch: None,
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
pub(super) fn budget(text_w: f32, cols: f32, compact: bool) -> f32 {
    let b = (text_w - cols - MIN_SUMMARY - 8.0).max(60.0);
    if compact { b.min(COMPACT_BADGE_W) } else { b }
}

pub(super) fn row_height(lines: usize) -> f32 {
    ROW_H + lines.saturating_sub(1) as f32 * LINE_H
}

/// Widths of each badge of `c`, as drawn.
pub(super) fn widths(ui: &Ui, badges: &[RefBadge<'_>], max_w: f32) -> Vec<f32> {
    badges
        .iter()
        .map(|b| crate::ui::style::badge_width_clamped(ui, true, &b.text, max_w))
        .collect()
}

/// Draw `badges` into a strictly bounded box (`block_w` × `row_h`), scrolling in compact
/// mode when more than `COMPACT_MAX_LINES` lines are present.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_badges(
    ui: &mut Ui,
    row_resp: &Response,
    row_clip: Rect,
    badge_box: Rect,
    id: ProjectId,
    row: usize,
    oid: &str,
    compact: bool,
    per_line: &[usize],
    badges: &[RefBadge<'_>],
    cmds: &mut Vec<Cmd>,
) {
    let clip = badge_box.intersect(row_clip);
    let mut it = badges.iter();
    let mut paint_line = |lu: &mut Ui, count: usize, max_w: f32, clip_probe: Option<Rect>| {
        lu.spacing_mut().item_spacing.x = BADGE_GAP;
        for b in it.by_ref().take(count) {
            let r =
                crate::ui::style::badge_clamped(lu, Some(b.icon), &b.text, &b.tip, max_w, b.color, b.kind);
            let rect = match clip_probe {
                Some(box_r) if r.rect.intersects(box_r) => r.rect.intersect(box_r),
                Some(_) => continue,
                None => r.rect,
            };
            crate::ui::probe::record(lu.ctx(), "badge", oid, rect);
            if row_resp.double_clicked()
                && let Some((name, remote)) = &b.branch
                && lu.rect_contains_pointer(r.rect)
            {
                cmds.push(Cmd::Git(id, checkout_op(name, *remote)));
            }
        }
    };
    if compact && per_line.len() > COMPACT_MAX_LINES {
        let mut su = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(badge_box)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        su.set_clip_rect(clip);
        egui::ScrollArea::vertical()
            .id_salt(("row-badges", id, row))
            .max_height(badge_box.height())
            .auto_shrink([false, false])
            .show(&mut su, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for &count in per_line {
                    ui.horizontal(|ui| {
                        paint_line(ui, count, badge_box.width(), Some(badge_box));
                    });
                }
            });
    } else {
        for (i, &count) in per_line.iter().enumerate() {
            let y = badge_box.top() + i as f32 * LINE_H;
            let r = Rect::from_min_size(
                egui::pos2(badge_box.left(), y),
                egui::vec2(badge_box.width(), ROW_H),
            );
            let mut bu = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(r)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            bu.set_clip_rect(r.intersect(clip));
            paint_line(&mut bu, count, badge_box.width(), None);
        }
    }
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

    #[test]
    fn local_branches_first_tags_icon_only_and_compact_budget() {
        let c = Commit {
            oid: "0123456789abcdef".into(),
            parents: vec![],
            summary: "release".into(),
            author_name: "a".into(),
            author_email: "a@b".into(),
            author_time: 0,
            committer_name: "a".into(),
            committer_time: 0,
            refs: vec![
                RefLabel::Tag("v1.5.0".into()),
                RefLabel::Remote("origin/main".into()),
                RefLabel::Local("feat/x".into()),
                RefLabel::HeadBranch("main".into()),
            ],
        };
        let badges = ref_badges(&c, false, false, None, None, None);
        assert_eq!(badges[0].text, "feat/x");
        assert_eq!(badges[1].text, "main");
        assert_eq!(badges[2].icon, "tag");
        assert_eq!(badges[2].text, "");
        assert_eq!(badges[2].tip, "v1.5.0");
        assert_eq!(badges[3].text, "origin/main");
        assert_eq!(budget(400.0, 0.0, true), COMPACT_BADGE_W);
        assert!(budget(400.0, 0.0, false) > COMPACT_BADGE_W);
    }
}
