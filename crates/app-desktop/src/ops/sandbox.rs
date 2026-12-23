//! Simulate before you act: a risky operation (merge, rebase, cherry-pick, revert,
//! reset, interactive rebase) is first run — with the very same code — in a throw-away
//! `git clone --shared` of the repository, so its exact result can be shown before
//! anything real changes. The clone has its own refs, index and work tree (objects are
//! shared read-only through alternates); it is deleted on drop, and stale ones left by
//! a crash are removed at the next start.
use std::path::Path;
use std::time::Duration;

use git_core::{CancelToken, Git, Repo};
use parking_lot::Mutex;

use super::{GitOp, run_op};

const PREFIX: &str = "gh-sandbox-";
/// Commits compared before / after.
const DEPTH: usize = 60;

/// A throw-away copy of a repository's current branch.
pub struct Sandbox {
    _dir: tempfile::TempDir,
    pub repo: Repo,
}

fn git_cmd(git: &Git, dir: &Path, args: &[&str], c: &CancelToken) -> Result<String, String> {
    let r = Repo::new(git.clone(), dir);
    r.raw(args, c)
}

impl Sandbox {
    pub fn new(git: &Git, real: &Repo, c: &CancelToken) -> Result<Sandbox, String> {
        let prefix = format!("{PREFIX}{}-", std::process::id());
        let tmp = tempfile::Builder::new()
            .prefix(&prefix)
            .tempdir()
            .map_err(|e| e.to_string())?;
        let dir = tmp.path().to_path_buf();
        let sb = Sandbox {
            _dir: tmp,
            repo: Repo::new(git.clone(), &dir),
        };
        let src = real.root.to_string_lossy().into_owned();
        git_cmd(
            git,
            &std::env::temp_dir(),
            &[
                "clone",
                "--shared",
                "--no-checkout",
                "--quiet",
                &src,
                &dir.to_string_lossy(),
            ],
            c,
        )?;
        // The same refs as the real repository (local branches, tags, its remote-tracking
        // branches), so names in the operation resolve exactly as they do there.
        git_cmd(
            git,
            &dir,
            &[
                "fetch",
                "-q",
                "--update-head-ok",
                "--no-tags",
                "origin",
                "+refs/heads/*:refs/heads/*",
                "+refs/tags/*:refs/tags/*",
                "+refs/remotes/*:refs/remotes/*",
            ],
            c,
        )?;
        let st = real.status(c).map_err(|e| e.to_string())?;
        let head = st.head_oid.clone().ok_or("no commits yet")?;
        match &st.branch {
            Some(b) => git_cmd(git, &dir, &["checkout", "-q", "-B", b, &head], c)?,
            None => git_cmd(git, &dir, &["checkout", "-q", "--detach", &head], c)?,
        };
        // Same identity as the real repository; no hooks, no signing prompts.
        for key in ["user.name", "user.email"] {
            if let Ok(Some(v)) = real.config_get(key, c) {
                git_cmd(git, &dir, &["config", "--", key, &v], c)?;
            }
        }
        git_cmd(git, &dir, &["config", "commit.gpgsign", "false"], c)?;
        git_cmd(
            git,
            &dir,
            &[
                "config",
                "core.hooksPath",
                &dir.join(".no-hooks").to_string_lossy(),
            ],
            c,
        )?;
        Ok(sb)
    }
}

/// Removes sandboxes older than `age` left behind by a crash — never one of this
/// process (its name carries the process id), which may be in use right now.
pub fn cleanup_stale(age: Duration) -> usize {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else {
        return 0;
    };
    let mine = format!("{PREFIX}{}-", std::process::id());
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().unwrap_or_default() > age);
        if name.starts_with(PREFIX)
            && !name.starts_with(&mine)
            && old
            && std::fs::remove_dir_all(e.path()).is_ok()
        {
            n += 1;
        }
    }
    n
}

/// One commit in the before / after lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimCommit {
    pub oid: String,
    pub summary: String,
    pub tree: String,
}

/// Commits with what happens to them.
pub type Marked = Vec<(SimCommit, Mark)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Kept,
    /// Same change, new commit (rebase, amend…).
    Rewritten,
    Dropped,
    New,
}

/// The exact result of a simulated operation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SimReport {
    pub before: Vec<(SimCommit, Mark)>,
    pub after: Vec<(SimCommit, Mark)>,
    /// Files that would conflict (the operation would stop there).
    pub conflicts: Vec<String>,
    /// The operation's own error, other than conflicts.
    pub error: Option<String>,
    /// Rewritten or dropped commits already on the upstream (teammates affected).
    pub pushed_affected: usize,
    /// The commit is a merge: the command needs `-m 1`.
    pub mainline: bool,
}

impl SimReport {
    pub fn count(&self, m: Mark) -> usize {
        match m {
            Mark::New | Mark::Kept => self.after.iter().filter(|c| c.1 == m).count(),
            _ => self.before.iter().filter(|c| c.1 == m).count(),
        }
    }
}

fn history(repo: &Repo, c: &CancelToken) -> Result<Vec<SimCommit>, String> {
    Ok(repo
        .raw(
            &["log", &format!("-n{DEPTH}"), "--format=%H%x1f%s%x1f%T", "HEAD"],
            c,
        )?
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.trim_end_matches('\r').split('\x1f').collect();
            (f.len() == 3).then(|| SimCommit {
                oid: f[0].into(),
                summary: f[1].into(),
                tree: f[2].into(),
            })
        })
        .collect())
}

/// Marks of before / after: kept (same oid), rewritten (same subject, new oid), dropped,
/// new.
pub fn compare(before: Vec<SimCommit>, after: Vec<SimCommit>) -> (Marked, Marked) {
    let in_after = |oid: &str| after.iter().any(|c| c.oid == oid);
    let in_before = |oid: &str| before.iter().any(|c| c.oid == oid);
    let b: Vec<(SimCommit, Mark)> = before
        .iter()
        .map(|c| {
            let m = if in_after(&c.oid) {
                Mark::Kept
            } else if after.iter().any(|a| a.summary == c.summary && !in_before(&a.oid)) {
                Mark::Rewritten
            } else {
                Mark::Dropped
            };
            (c.clone(), m)
        })
        .collect();
    let a = after
        .iter()
        .map(|c| {
            let m = if in_before(&c.oid) {
                Mark::Kept
            } else if before.iter().any(|x| x.summary == c.summary && !in_after(&x.oid)) {
                Mark::Rewritten
            } else {
                Mark::New
            };
            (c.clone(), m)
        })
        .collect();
    (b, a)
}

/// Runs `op` in a sandbox of `real` and reports what it would do. `real` is only read.
pub fn simulate(
    git: &Git,
    real: &Repo,
    op: &GitOp,
    upstream: Option<&str>,
    c: &CancelToken,
) -> Result<SimReport, String> {
    let sb = Sandbox::new(git, real, c)?;
    let before = history(real, c).map_err(|e| format!("log: {e}"))?;
    let journal = Mutex::new(git_ops_journal::Journal::in_memory());
    let o = run_op(&sb.repo, op, &journal, c);
    let conflicts: Vec<String> = sb
        .repo
        .status(c)
        .map(|s| {
            s.entries
                .iter()
                .filter(|e| e.is_conflicted())
                .map(|e| e.path.clone())
                .collect()
        })
        .unwrap_or_default();
    let after = history(&sb.repo, c).map_err(|e| format!("sandbox log: {e}"))?;
    let (b, a) = compare(before, after);
    let pushed_affected = match upstream {
        Some(u) => b
            .iter()
            .filter(|(x, m)| {
                matches!(m, Mark::Rewritten | Mark::Dropped)
                    && real.raw(&["merge-base", "--is-ancestor", &x.oid, u], c).is_ok()
            })
            .count(),
        None => 0,
    };
    let error = (!o.ok && conflicts.is_empty())
        .then(|| o.message.lines().next().unwrap_or("").to_owned())
        .or_else(|| blocked_by_local_changes(&sb.repo, real, op, c));
    let mainline = match op {
        GitOp::CherryPick(r) | GitOp::Revert(r) => real.mainline(r, c).is_ok_and(|m| !m.is_empty()),
        _ => false,
    };
    Ok(SimReport {
        before: b,
        after: a,
        conflicts,
        error,
        pushed_affected,
        mainline,
    })
}

/// The sandbox starts clean, the real work tree may not be: Git refuses to touch files
/// with uncommitted changes, and picks / reverts with anything staged.
fn blocked_by_local_changes(sandbox: &Repo, real: &Repo, op: &GitOp, c: &CancelToken) -> Option<String> {
    let needs_clean_index = matches!(op, GitOp::CherryPick(_) | GitOp::Revert(_));
    if !needs_clean_index && !matches!(op, GitOp::Merge { .. }) {
        return None;
    }
    let st = real.status(c).ok()?;
    if needs_clean_index && st.staged() > 0 {
        return Some(crate::i18n::t("sim.staged_changes").to_owned());
    }
    let head = st.head_oid.as_deref()?;
    let _ = sandbox.raw(&["add", "-A"], c);
    let touched = sandbox
        .raw(
            &[
                "diff",
                "--cached",
                "--name-only",
                "--no-renames",
                "-z",
                head,
                "--",
            ],
            c,
        )
        .ok()?;
    let touched: std::collections::HashSet<&str> = touched.split('\0').filter(|p| !p.is_empty()).collect();
    let mine: Vec<&str> = st
        .entries
        .iter()
        .map(|e| e.path.as_str())
        .filter(|p| touched.contains(p) || (p.ends_with('/') && touched.iter().any(|t| t.starts_with(p))))
        .collect();
    (!mine.is_empty()).then(|| crate::i18n::tf("sim.local_changes", &[&mine.join(", ")]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(oid: &str, s: &str) -> SimCommit {
        SimCommit {
            oid: oid.into(),
            summary: s.into(),
            tree: String::new(),
        }
    }

    #[test]
    fn marks() {
        let before = vec![c("3", "feat c"), c("2", "feat b"), c("1", "base")];
        // Rebase onto a new base: b and c rewritten, base kept, m new.
        let after = vec![
            c("3x", "feat c"),
            c("2x", "feat b"),
            c("m", "main work"),
            c("1", "base"),
        ];
        let (b, a) = compare(before.clone(), after);
        assert_eq!(
            b.iter().map(|x| x.1).collect::<Vec<_>>(),
            vec![Mark::Rewritten, Mark::Rewritten, Mark::Kept]
        );
        assert_eq!(
            a.iter().map(|x| x.1).collect::<Vec<_>>(),
            vec![Mark::Rewritten, Mark::Rewritten, Mark::New, Mark::Kept]
        );
        // Reset: the top commit dropped.
        let (b, _) = compare(before, vec![c("2", "feat b"), c("1", "base")]);
        assert_eq!(b[0].1, Mark::Dropped);
    }
}
