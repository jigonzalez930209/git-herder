use std::collections::{BTreeMap, HashMap};

use git_core::{CancelToken, GitCommand, Repo};
use serde::{Deserialize, Serialize};

use crate::AnalyticsError;

const DAY: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorStats {
    pub name: String,
    pub email: String,
    pub commits: u64,
    pub added: u64,
    pub removed: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    /// Commits per UTC day (`unix_day -> count`).
    pub per_day: BTreeMap<i64, u32>,
    /// `[weekday Mon=0][hour]` in the author's local time.
    pub heatmap: Vec<Vec<u32>>,
    /// Lines added/removed per ISO-ish week (`unix_day of week start -> (added, removed)`).
    pub churn: BTreeMap<i64, (u64, u64)>,
    pub authors: Vec<AuthorStats>,
    pub total_commits: u64,
    pub first_commit: Option<i64>,
    pub last_commit: Option<i64>,
}

impl Activity {
    /// Daily counts for the last `days` days ending at `now` (oldest first).
    pub fn frequency(&self, now: i64, days: i64) -> Vec<(i64, u32)> {
        let today = now.div_euclid(DAY);
        (today - days + 1..=today)
            .map(|d| (d, self.per_day.get(&d).copied().unwrap_or(0)))
            .collect()
    }
    /// Weekly buckets for long ranges.
    pub fn weekly(&self, now: i64, weeks: i64) -> Vec<(i64, u32)> {
        let today = now.div_euclid(DAY);
        let start = today - weeks * 7 + 1;
        let mut v: Vec<(i64, u32)> = (0..weeks).map(|w| (start + w * 7, 0)).collect();
        for (d, c) in self.per_day.range(start..=today) {
            let idx = ((d - start) / 7) as usize;
            if let Some(slot) = v.get_mut(idx) {
                slot.1 += c;
            }
        }
        v
    }
}

fn tz_offset_secs(tz: &str) -> i64 {
    // "+0200" / "-0530"
    let sign = if tz.starts_with('-') { -1 } else { 1 };
    let digits: String = tz.chars().filter(char::is_ascii_digit).collect();
    if digits.len() != 4 {
        return 0;
    }
    let h: i64 = digits[..2].parse().unwrap_or(0);
    let m: i64 = digits[2..].parse().unwrap_or(0);
    sign * (h * 3600 + m * 60)
}

/// Parse `git log --use-mailmap --numstat --format=%x1e%at%x1f%ad%x1f%aN%x1f%aE --date=format:%z`.
pub fn parse_activity(text: &str) -> Activity {
    let mut a = Activity {
        heatmap: vec![vec![0; 24]; 7],
        ..Default::default()
    };
    let mut authors: HashMap<String, AuthorStats> = HashMap::new();
    for rec in text.split('\x1e').filter(|r| !r.trim().is_empty()) {
        let mut lines = rec.lines();
        let Some(head) = lines.next() else { continue };
        let f: Vec<&str> = head.split('\x1f').collect();
        if f.len() != 4 {
            continue;
        }
        let Ok(t) = f[0].parse::<i64>() else { continue };
        let local = t + tz_offset_secs(f[1]);
        let day = t.div_euclid(DAY);
        *a.per_day.entry(day).or_default() += 1;
        // 1970-01-01 was a Thursday (index 3 with Monday = 0).
        let wd = (local.div_euclid(DAY) + 3).rem_euclid(7) as usize;
        let hour = (local.rem_euclid(DAY) / 3600) as usize;
        a.heatmap[wd][hour] += 1;
        a.total_commits += 1;
        a.first_commit = Some(a.first_commit.map_or(t, |x| x.min(t)));
        a.last_commit = Some(a.last_commit.map_or(t, |x| x.max(t)));
        let key = f[3].to_lowercase();
        let au = authors.entry(key).or_insert_with(|| AuthorStats {
            name: f[2].to_owned(),
            email: f[3].to_owned(),
            ..Default::default()
        });
        au.commits += 1;
        let week = day - (day + 3).rem_euclid(7);
        for l in lines {
            let mut p = l.split('\t');
            let (Some(add), Some(del)) = (p.next(), p.next()) else {
                continue;
            };
            // binary files show "-"
            let add: u64 = add.parse().unwrap_or(0);
            let del: u64 = del.parse().unwrap_or(0);
            au.added += add;
            au.removed += del;
            let w = a.churn.entry(week).or_default();
            w.0 += add;
            w.1 += del;
        }
    }
    let mut v: Vec<AuthorStats> = authors.into_values().collect();
    v.sort_by(|x, y| y.commits.cmp(&x.commits).then(x.name.cmp(&y.name)));
    a.authors = v;
    a
}

/// Activity over all of HEAD's history (bounded by `max_commits`).
pub fn analyze_activity(
    repo: &Repo,
    max_commits: usize,
    cancel: &CancelToken,
) -> Result<Activity, AnalyticsError> {
    if repo.head_oid(cancel).map_err(AnalyticsError::from_git)?.is_none() {
        return Ok(Activity {
            heatmap: vec![vec![0; 24]; 7],
            ..Default::default()
        });
    }
    let out = repo
        .git
        .run(
            &GitCommand::read(&repo.root).args([
                "log",
                "--use-mailmap",
                "--no-merges",
                "--numstat",
                "--date=format:%z",
                "--format=%x1e%at%x1f%ad%x1f%aN%x1f%aE",
                &format!("--max-count={max_commits}"),
                "HEAD",
                "--",
            ]),
            cancel,
        )
        .map_err(AnalyticsError::from_git)?;
    Ok(parse_activity(&out.stdout_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_and_buckets() {
        // 2024-01-01 00:30 UTC is a Monday; +0200 => 02:30 local.
        let t = 1_704_069_000;
        let text = format!(
            "\x1e{t}\x1f+0200\x1fAna\x1fANA@x\n\n3\t1\tsrc/a.rs\n-\t-\tbin\n\x1e{}\x1f-0500\x1fana\x1fana@x\n\n1\t0\tb\n",
            t + DAY
        );
        let a = parse_activity(&text);
        assert_eq!(a.total_commits, 2);
        assert_eq!(a.heatmap[0][2], 1);
        // second commit: Tue 00:30 UTC -> Mon 19:30 at -0500
        assert_eq!(a.heatmap[0][19], 1);
        assert_eq!(a.authors.len(), 1, "emails are case-insensitive");
        assert_eq!((a.authors[0].added, a.authors[0].removed), (4, 1));
        let f = a.frequency(t + DAY, 7);
        assert_eq!(f.len(), 7);
        assert_eq!(f.iter().map(|x| x.1).sum::<u32>(), 2);
        assert_eq!(a.weekly(t + DAY, 4).iter().map(|x| x.1).sum::<u32>(), 2);
        assert_eq!(tz_offset_secs("-0530"), -(5 * 3600 + 30 * 60));
    }
}
