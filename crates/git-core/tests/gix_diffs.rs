//! The diff readers against Git on random file histories (`equivalence/random_files.rs`):
//! every commit's diff, the staged and unstaged changes, untracked files, and each of
//! them limited to one path. `GIX_DIFF_ROUNDS=N` multiplies the rounds.
#[allow(dead_code)]
mod equivalence;

use std::collections::BTreeMap;

use git_core::diff::{FileDiff, FileStatus, LineKind};
use git_core::gixr::GixRepo;
use git_core::{CancelToken, Git, Repo, RepoRead};
use test_fixtures::hermetic_env;

fn rounds(base: u64) -> u64 {
    base * std::env::var("GIX_DIFF_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

#[test]
fn diffs_equal_git_on_random_file_histories() {
    hermetic_env();
    let git = Git::discover().expect("git");
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    for seed in 1..=rounds(40) {
        let mut rng = equivalence::random::Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
        let dir = tempfile::tempdir().unwrap();
        let commits = 2 + rng.below(8);
        equivalence::random_files::build(dir.path(), &mut rng, commits);
        let rep = equivalence::compare(
            &Repo::new(git.clone(), dir.path()),
            &GixRepo::open(dir.path()).unwrap(),
        );
        assert!(
            rep.different.is_empty(),
            "seed {seed}: {}",
            equivalence::explain(&rep)
        );
        let refused: Vec<_> = rep.refused.iter().filter(|(q, _)| !q.is_empty()).collect();
        assert!(refused.is_empty(), "seed {seed}: refused {refused:?}");
        let repo = Repo::new(git.clone(), dir.path());
        let c = CancelToken::new();
        for commit in repo.log(&git_core::log::LogQuery::page(0, 0), &c).unwrap() {
            tally(&repo.diff_commit(&commit.oid, &c).unwrap(), &mut seen);
        }
        tally(&repo.diff_staged(None, false, &c).unwrap(), &mut seen);
        tally(&repo.diff_worktree(None, false, &c).unwrap(), &mut seen);
    }
    // The generator must reach every rule, or equality proves little.
    for kind in KINDS {
        assert!(
            seen.get(kind).copied().unwrap_or(0) > 0,
            "never produced: {kind} (seen {seen:?})"
        );
    }
}

const KINDS: &[&str] = &[
    "rename exact",
    "rename similar",
    "rename across dirs",
    "added",
    "deleted",
    "binary",
    #[cfg(unix)]
    "mode change",
    #[cfg(unix)]
    "symlink",
    "no final newline",
    "function context",
    // Windows forbids `"` in file names, so no generated path needs quoting there.
    #[cfg(unix)]
    "quoted path",
    "several hunks",
];

fn tally(diffs: &[FileDiff], seen: &mut BTreeMap<&'static str, usize>) {
    let mut hit = |k: &'static str| *seen.entry(k).or_insert(0) += 1;
    for d in diffs {
        match d.status {
            FileStatus::Renamed if d.similarity == Some(100) => hit("rename exact"),
            FileStatus::Renamed => hit("rename similar"),
            FileStatus::Added => hit("added"),
            FileStatus::Deleted => hit("deleted"),
            _ => {}
        }
        if d.status == FileStatus::Renamed
            && d.old_path.rsplit('/').next() == d.new_path.rsplit('/').next()
            && d.old_path != d.new_path
        {
            hit("rename across dirs");
        }
        if d.binary {
            hit("binary");
        }
        if d.old_mode.is_some() && d.new_mode.is_some() && d.old_mode != d.new_mode {
            hit("mode change");
        }
        if d.header.iter().any(|h| h.contains("120000")) {
            hit("symlink");
        }
        if d.header.iter().any(|h| h.contains('"')) {
            hit("quoted path");
        }
        if d.hunks.len() > 1 {
            hit("several hunks");
        }
        for h in &d.hunks {
            if h.header
                .trim_end()
                .rsplit_once("@@")
                .is_some_and(|(_, f)| !f.trim().is_empty())
            {
                hit("function context");
            }
            if h.lines.iter().any(|l| l.kind == LineKind::NoNewline) {
                hit("no final newline");
            }
        }
    }
}

/// Every commit of this project's own history (real renames, real code), when the tests
/// run from a checkout.
#[test]
fn commit_diffs_equal_git_on_this_repository() {
    hermetic_env();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join(".git").exists() {
        return;
    }
    let git = Git::discover().expect("git");
    let (a, b) = (Repo::new(git, &root), GixRepo::open(&root).expect("open"));
    let c = CancelToken::new();
    let limit = rounds(150) as usize;
    let log = a.log(&git_core::log::LogQuery::page(0, limit), &c).unwrap();
    for commit in &log {
        let theirs = a.diff_commit(&commit.oid, &c).unwrap();
        let ours = b.diff_commit(&commit.oid, &c).unwrap();
        if ours != theirs {
            let first = ours
                .iter()
                .zip(&theirs)
                .position(|(x, y)| x != y)
                .unwrap_or(ours.len().min(theirs.len()));
            panic!(
                "commit {} ({}): {} vs {} files, first difference at file {first}:\n git: {:#?}\n gix: {:#?}",
                commit.oid,
                commit.summary,
                theirs.len(),
                ours.len(),
                theirs.get(first).map(|d| (&d.header, d.hunks.first())),
                ours.get(first).map(|d| (&d.header, d.hunks.first())),
            );
        }
    }
}
