//! Conflict Radar: merges and rebases simulated with `git merge-tree --write-tree`
//! (Git 2.38+). Nothing touches refs, the index or the work tree — only objects are
//! written, unreachable, which `gc` prunes. Conflicting line ranges come from the
//! conflict markers in the simulated result.
use super::*;
use crate::GitVersion;

/// Git release that has `merge-tree --write-tree`.
pub const RADAR_MIN_GIT: GitVersion = GitVersion {
    major: 2,
    minor: 38,
    patch: 0,
};

/// A file that would conflict, with the conflicting line ranges of the merged result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictFile {
    pub path: String,
    /// 1-based inclusive line ranges of each conflict block.
    pub ranges: Vec<(u32, u32)>,
}

/// Result of a simulated merge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeSim {
    pub tree: String,
    pub conflicts: Vec<ConflictFile>,
}

impl MergeSim {
    pub fn clean(&self) -> bool {
        self.conflicts.is_empty()
    }
}

/// One step of a rehearsed rebase that would stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RehearsalStop {
    /// 1-based step and total steps.
    pub step: usize,
    pub total: usize,
    pub commit: String,
    pub summary: String,
    pub conflicts: Vec<ConflictFile>,
}

/// Line ranges between `<<<<<<<` and `>>>>>>>` markers.
pub fn marker_ranges(text: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, l) in text.lines().enumerate() {
        let n = i as u32 + 1;
        if l.starts_with("<<<<<<< ") && start.is_none() {
            start = Some(n);
        } else if l.starts_with(">>>>>>> ")
            && let Some(s) = start.take()
        {
            out.push((s, n));
        }
    }
    out
}

/// `merge-tree --write-tree --name-only --no-messages`: first line the tree, then the
/// conflicted paths (exit 1 when there are conflicts).
fn parse_merge_tree(out: &str) -> (String, Vec<String>) {
    let mut lines = out.lines();
    let tree = lines.next().unwrap_or("").trim().to_owned();
    let mut files: Vec<String> = lines
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect();
    files.dedup();
    (tree, files)
}

impl Repo {
    /// `true` when this Git can simulate merges.
    pub fn radar_supported(&self) -> bool {
        self.git.binary().version >= RADAR_MIN_GIT
    }

    /// Simulates merging `theirs` into `ours` (optionally with an explicit base).
    pub fn merge_tree(
        &self,
        ours: &str,
        theirs: &str,
        base: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<MergeSim, GitError> {
        validate_revision(ours).map_err(inv)?;
        validate_revision(theirs).map_err(inv)?;
        let mut args = vec![
            "merge-tree".to_owned(),
            "--write-tree".into(),
            "--name-only".into(),
            "--no-messages".into(),
        ];
        if let Some(b) = base {
            validate_revision(b).map_err(inv)?;
            args.push(format!("--merge-base={b}"));
        }
        args.push(ours.to_owned());
        args.push(theirs.to_owned());
        let o = self.git.run_unchecked(&self.read().args(args), cancel)?;
        if o.code > 1 {
            return Err(GitError::Failed {
                code: o.code,
                kind: crate::classify_failure(&o.stderr),
                stderr: o.stderr,
            });
        }
        let (tree, files) = parse_merge_tree(&o.stdout_str());
        let mut conflicts = Vec::new();
        for path in files {
            // The merged blob carries the markers (absent for delete/modify conflicts).
            let ranges = self
                .show_file(&tree, &path, cancel)
                .map(|b| marker_ranges(&String::from_utf8_lossy(&b)))
                .unwrap_or_default();
            conflicts.push(ConflictFile { path, ranges });
        }
        Ok(MergeSim { tree, conflicts })
    }

    /// Files `theirs` changed since its merge base with `ours`.
    pub fn changed_since_base(
        &self,
        ours: &str,
        theirs: &str,
        cancel: &CancelToken,
    ) -> Result<Vec<String>, GitError> {
        validate_revision(ours).map_err(inv)?;
        validate_revision(theirs).map_err(inv)?;
        let o = self.out(
            self.read().args([
                "diff",
                "--name-only",
                "--no-renames",
                &format!("{ours}...{theirs}"),
                "--",
            ]),
            cancel,
        )?;
        Ok(o.lines().map(str::to_owned).collect())
    }

    /// Replays `onto..branch` on `onto` commit by commit (in memory) and returns the
    /// first step that would stop, if any; `Ok(None)` = the rebase would go through.
    pub fn rehearse_rebase(
        &self,
        onto: &str,
        branch: &str,
        cancel: &CancelToken,
    ) -> Result<(usize, Option<RehearsalStop>), GitError> {
        validate_revision(onto).map_err(inv)?;
        validate_revision(branch).map_err(inv)?;
        let list = self.out(
            self.read().args([
                "rev-list",
                "--reverse",
                "--no-merges",
                &format!("{onto}..{branch}"),
            ]),
            cancel,
        )?;
        let commits: Vec<String> = list.lines().map(str::to_owned).collect();
        let total = commits.len();
        let mut base = self
            .out(
                self.read().args(["rev-parse", &format!("{onto}^{{commit}}")]),
                cancel,
            )?
            .trim()
            .to_owned();
        for (i, c) in commits.iter().enumerate() {
            if cancel.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            let parent = format!("{c}^");
            let sim = self.merge_tree(&base, c, Some(&parent), cancel)?;
            if !sim.clean() {
                let summary = self
                    .out(self.read().args(["log", "-1", "--format=%s", c]), cancel)?
                    .trim()
                    .to_owned();
                return Ok((
                    total,
                    Some(RehearsalStop {
                        step: i + 1,
                        total,
                        commit: c.clone(),
                        summary,
                        conflicts: sim.conflicts,
                    }),
                ));
            }
            // An unreferenced commit object holding the replayed tree: the next base.
            base = self
                .out(
                    self.read().args([
                        "commit-tree",
                        &sim.tree,
                        "-p",
                        &base,
                        "-m",
                        "git-herder rebase rehearsal",
                    ]),
                    cancel,
                )?
                .trim()
                .to_owned();
        }
        Ok((total, None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_line_ranges() {
        let t = "a\n<<<<<<< ours\nx\n=======\ny\n>>>>>>> theirs\nb\n<<<<<<< ours\n1\n=======\n2\n>>>>>>> theirs\n";
        assert_eq!(marker_ranges(t), vec![(2, 6), (8, 12)]);
        assert!(marker_ranges("no markers\n").is_empty());
    }

    #[test]
    fn merge_tree_output() {
        let (tree, files) = parse_merge_tree("abc123\nsrc/a.rs\nsrc/b.rs\n");
        assert_eq!(tree, "abc123");
        assert_eq!(files, vec!["src/a.rs", "src/b.rs"]);
        assert!(parse_merge_tree("abc123\n").1.is_empty());
    }
}
