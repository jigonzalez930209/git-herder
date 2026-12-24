//! Conflict Radar on the scheduler (P3, cancellable): simulate merging the current
//! branch with its upstream, the default branch and every remote branch that touches
//! the same files; count the files many branches edit (hot zones); rehearse a rebase.
use super::*;
use git_core::repo::{ConflictFile, RehearsalStop};

/// Remote branches looked at, at most.
const MAX_BRANCHES: usize = 40;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RadarHit {
    pub target: String,
    /// Author of the target's last commit (who to talk to).
    pub author: String,
    pub conflicts: Vec<ConflictFile>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RadarReport {
    /// Git too old for `merge-tree --write-tree`.
    pub unsupported: bool,
    /// Branches simulated.
    pub checked: usize,
    pub hits: Vec<RadarHit>,
    /// Branches that merge cleanly, in the suggested integration order.
    pub clean: Vec<String>,
    /// Files changed by several remote branches at once: (path, branches).
    pub hot: Vec<(String, usize)>,
}

impl RadarReport {
    pub fn risky(&self, branch: &str) -> bool {
        self.hits.iter().any(|h| h.target == branch)
    }
}

/// How the queue names this task; the app recognises it by this.
pub const RADAR_LABEL: &str = "conflict radar";

pub type Rehearsal = Result<(usize, Option<RehearsalStop>), String>;

impl Engine {
    pub fn radar(&self, id: ProjectId, path: &Path, upstream: Option<String>) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Radar(id, Err(e)));
        };
        self.submit(
            Some(id),
            Priority::P3,
            Some(format!("radar:{id}")),
            format!("{RADAR_LABEL} {}", short_name(path)),
            move |c| {
                let r: Result<RadarReport, String> = (|| {
                    if !repo.radar_supported() {
                        return Ok(RadarReport {
                            unsupported: true,
                            ..Default::default()
                        });
                    }
                    let refs = repo
                        .branches(c)
                        .map_err(err)?
                        .into_iter()
                        .filter(|b| b.is_remote && !b.name.ends_with("/HEAD"))
                        .map(|b| b.name)
                        .take(MAX_BRANCHES)
                        .collect::<Vec<_>>();
                    let default = ["origin/main", "origin/master"]
                        .into_iter()
                        .find(|d| refs.iter().any(|r| r == d))
                        .map(str::to_owned)
                        .or_else(|| upstream.clone());
                    let base = default.clone().unwrap_or_else(|| "HEAD".into());
                    let mine: std::collections::HashSet<String> = repo
                        .changed_since_base(&base, "HEAD", c)
                        .map_err(err)?
                        .into_iter()
                        .collect();
                    let mut report = RadarReport::default();
                    let mut counts: std::collections::HashMap<String, usize> = Default::default();
                    let mut targets: Vec<String> = upstream.iter().chain(default.iter()).cloned().collect();
                    for b in &refs {
                        if c.is_cancelled() {
                            return Err("cancelled".into());
                        }
                        let theirs = repo.changed_since_base("HEAD", b, c).map_err(err)?;
                        for f in &theirs {
                            *counts.entry(f.clone()).or_default() += 1;
                        }
                        if theirs.iter().any(|f| mine.contains(f)) && !targets.contains(b) {
                            targets.push(b.clone());
                        }
                    }
                    targets.dedup();
                    let mut clean: Vec<(usize, String)> = Vec::new();
                    for t in targets {
                        if c.is_cancelled() {
                            return Err("cancelled".into());
                        }
                        let Ok(sim) = repo.merge_tree("HEAD", &t, None, c) else {
                            continue;
                        };
                        report.checked += 1;
                        if sim.clean() {
                            let size = repo
                                .changed_since_base("HEAD", &t, c)
                                .map(|v| v.len())
                                .unwrap_or(0);
                            clean.push((size, t));
                        } else {
                            let author = repo
                                .log(
                                    &git_core::log::LogQuery {
                                        revisions: vec![t.clone()],
                                        ..git_core::log::LogQuery::page(0, 1)
                                    },
                                    c,
                                )
                                .ok()
                                .and_then(|v| v.into_iter().next())
                                .map(|c| c.author_name)
                                .unwrap_or_default();
                            report.hits.push(RadarHit {
                                target: t,
                                author,
                                conflicts: sim.conflicts,
                            });
                        }
                    }
                    // Interrupted in the last branch: its commands failed for that reason, and
                    // "no conflicts" would be wrong. The caller runs it again.
                    if c.is_cancelled() {
                        return Err("cancelled".into());
                    }
                    // Suggested order: smallest clean merges first, then the conflicting ones
                    // with the fewest conflicting files.
                    clean.sort();
                    report.clean = clean.into_iter().map(|(_, t)| t).collect();
                    report.hits.sort_by_key(|h| h.conflicts.len());
                    let mut hot: Vec<(String, usize)> = counts.into_iter().filter(|(_, n)| *n >= 2).collect();
                    hot.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                    hot.truncate(20);
                    report.hot = hot;
                    Ok(report)
                })();
                Job::Radar(id, r)
            },
        );
    }

    pub fn rehearse(&self, id: ProjectId, path: &Path, onto: String) {
        let Some(repo) = self.repo(path) else { return };
        self.submit(
            Some(id),
            Priority::P1,
            Some(format!("rehearse:{id}")),
            format!("rebase rehearsal onto {onto}"),
            move |c| {
                let r = repo.rehearse_rebase(&onto, "HEAD", c).map_err(err);
                Job::Rehearsal(id, onto, r)
            },
        );
    }
}
