//! Finding your way in a long history: branch focus (one branch's history highlighted,
//! the rest dimmed), "Go to" a tag, branch, hash or date, and the markers drawn on the
//! vertical scroll bar (HEAD, selection, search matches, tags) that jump when clicked.
use std::collections::{HashMap, HashSet};

use crisol::egui::{self, Color32, Rect, Sense, Ui};
use git_core::{Commit, RefLabel};

use crate::state::RepoView;

/// Commits (loaded) reachable from `branch`'s tip by following parents.
pub fn reachable(commits: &[Commit], branch: &str) -> HashSet<String> {
    let tips: Vec<&str> = commits
        .iter()
        .filter(|c| {
            c.refs.iter().any(|r| match r {
                RefLabel::Local(n) | RefLabel::HeadBranch(n) | RefLabel::Remote(n) => n == branch,
                _ => false,
            })
        })
        .map(|c| c.oid.as_str())
        .collect();
    reachable_from(commits, &tips)
}

/// Commits (loaded) reachable from `tips` by following parents.
pub fn reachable_from(commits: &[Commit], tips: &[&str]) -> HashSet<String> {
    let by_oid: HashMap<&str, &Commit> = commits.iter().map(|c| (c.oid.as_str(), c)).collect();
    let mut seen = HashSet::new();
    let mut stack: Vec<&str> = tips.to_vec();
    while let Some(oid) = stack.pop() {
        if !seen.insert(oid.to_owned()) {
            continue;
        }
        if let Some(c) = by_oid.get(oid) {
            stack.extend(c.parents.iter().map(String::as_str));
        }
    }
    seen
}

/// The focused branch's commits, cached per (branch, loaded count).
pub fn focus_set(v: &mut RepoView) -> Option<&HashSet<String>> {
    let branch = v.prefs.focus_branch.clone()?;
    let fresh = v
        .focus_cache
        .as_ref()
        .is_some_and(|(b, n, _)| *b == branch && *n == v.commits.len());
    if !fresh {
        let set = reachable(&v.commits, &branch);
        v.focus_cache = Some((branch, v.commits.len(), set));
    }
    v.focus_cache.as_ref().map(|(_, _, s)| s)
}

/// Row of "Go to" `query` among the loaded rows: a tag or branch name, a hash prefix
/// (4+ hex digits) or a date `YYYY-MM-DD` (the first commit of that day or before).
pub fn find(v: &RepoView, query: &str) -> Option<usize> {
    let q = query.trim();
    if q.is_empty() {
        return None;
    }
    let commit = |row: usize| v.rows[row].commit.and_then(|i| v.commits.get(i));
    let rows = 0..v.rows.len();
    if let Some(r) = rows
        .clone()
        .find(|&r| commit(r).is_some_and(|c| c.refs.iter().any(|x| x.name() == q)))
    {
        return Some(r);
    }
    if q.len() >= 4 && q.chars().all(|c| c.is_ascii_hexdigit()) {
        let q = q.to_ascii_lowercase();
        return rows
            .clone()
            .find(|&r| commit(r).is_some_and(|c| c.oid.starts_with(&q)));
    }
    let end_of_day = parse_day(q)? + 86_400;
    rows.into_iter()
        .find(|&r| commit(r).is_some_and(|c| c.committer_time < end_of_day))
}

/// `YYYY-MM-DD` → Unix time of that day's start (UTC).
pub fn parse_day(s: &str) -> Option<i64> {
    let mut it = s.split('-');
    let (y, m, d): (i64, i64, i64) = (
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
        it.next()?.parse().ok()?,
    );
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146_097 + doe - 719_468) * 86_400)
}

/// Markers on the vertical scroll bar at each row's share of the history; returns the
/// row of a clicked marker.
pub fn markers(
    ui: &mut Ui,
    bar: Rect,
    v: &RepoView,
    offsets: &[f32],
    total: f32,
    matches: bool,
) -> Option<usize> {
    if total <= 0.0 || v.rows.is_empty() {
        return None;
    }
    let mut marks: Vec<(usize, Color32)> = Vec::new();
    for (r, row) in v.rows.iter().enumerate() {
        let Some(c) = row.commit.and_then(|i| v.commits.get(i)) else {
            continue;
        };
        if c.refs
            .iter()
            .any(|x| matches!(x, RefLabel::HeadBranch(_) | RefLabel::Head))
        {
            marks.push((r, Color32::from_rgb(46, 160, 67)));
        } else if c.refs.iter().any(|x| matches!(x, RefLabel::Tag(_))) {
            marks.push((r, Color32::from_rgb(191, 135, 0)));
        }
        if matches && v.matches(r) {
            marks.push((r, Color32::from_rgb(220, 180, 40)));
        }
        if v.selected.as_deref() == Some(row.id.as_str()) {
            marks.push((r, ui.visuals().selection.stroke.color));
        }
    }
    let painter = ui.painter_at(bar);
    let mut clicked = None;
    for (r, color) in marks {
        let y = bar.top() + offsets[r] / total * bar.height();
        let m = Rect::from_min_max(
            egui::pos2(bar.left() + 1.0, y - 1.0),
            egui::pos2(bar.right() - 1.0, y + 2.0),
        );
        painter.rect_filled(m, 0.0, color);
        crate::ui::probe::record(ui.ctx(), "marker", &v.rows[r].id, m);
        let hit = ui.interact(
            m.expand2(egui::vec2(0.0, 2.0)),
            egui::Id::unique(("graph-marker", r)),
            Sense::click(),
        );
        if hit.clicked() {
            clicked = Some(r);
        }
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(oid: &str, parents: &[&str], refs: Vec<RefLabel>, t: i64) -> Commit {
        Commit {
            oid: oid.into(),
            parents: parents.iter().map(|p| (*p).into()).collect(),
            author_name: "A".into(),
            author_email: "a@x".into(),
            author_time: t,
            committer_name: "A".into(),
            committer_time: t,
            summary: oid.into(),
            refs,
        }
    }

    #[test]
    fn reachable_follows_parents_from_the_branch_tip() {
        // main: m2 -> m1 -> base ; feat: f1 -> base
        let commits = vec![
            c("m2", &["m1"], vec![RefLabel::HeadBranch("main".into())], 4),
            c("f1", &["base"], vec![RefLabel::Local("feat".into())], 3),
            c("m1", &["base"], vec![], 2),
            c("base", &[], vec![RefLabel::Tag("v1".into())], 1),
        ];
        let s = reachable(&commits, "feat");
        assert_eq!(s, ["f1", "base"].into_iter().map(String::from).collect());
        assert_eq!(reachable(&commits, "main").len(), 3);
        assert!(reachable(&commits, "nope").is_empty());
    }

    #[test]
    fn days_parse() {
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(parse_day("2023-11-14"), Some(1_699_920_000));
        assert_eq!(parse_day("2023-13-01"), None);
        assert_eq!(parse_day("v1.2.3"), None);
    }
}
