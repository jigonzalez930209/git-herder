//! Phase 13 gate: Conflict Radar on synthetic topologies with known outcomes — every
//! real conflict found (file and lines), no false positives, refs / index / work tree
//! untouched, rebase rehearsal stops at the right step, < 2 s per pair at 20k commits.
use std::time::{Duration, Instant};

use git_core::*;
use test_fixtures::{TestRepo, hermetic_env};

fn repo(path: &std::path::Path) -> Repo {
    Repo::new(Git::discover().unwrap(), path)
}

/// `lines` numbered lines, `edits` replaced as (line, text).
fn text(lines: usize, edits: &[(usize, &str)]) -> String {
    (1..=lines)
        .map(|i| {
            edits
                .iter()
                .find(|e| e.0 == i)
                .map_or(format!("line {i}"), |e| e.1.to_owned())
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

/// main + branches: `clash` edits line 10 like `main` does; `apart` edits line 40 of the
/// same file; `other` edits another file.
fn topology() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("src/parser.rs", &text(50, &[]), "init");
    r.commit_file("README.md", "readme\n", "readme");
    for (b, file, edits) in [
        ("clash", "src/parser.rs", vec![(10, "theirs ten")]),
        ("apart", "src/parser.rs", vec![(40, "theirs forty")]),
        ("other", "README.md", vec![]),
    ] {
        r.checkout_new(b);
        if file == "README.md" {
            r.commit_file(file, "readme v2\n", &format!("edit on {b}"));
        } else {
            r.commit_file(file, &text(50, &edits), &format!("edit on {b}"));
        }
        r.git(&["checkout", "-q", "main"]);
    }
    r.commit_file("src/parser.rs", &text(50, &[(10, "ours ten")]), "edit on main");
    r
}

#[test]
fn finds_every_conflict_and_nothing_else() {
    hermetic_env();
    let r = topology();
    let g = repo(r.path());
    if !g.radar_supported() {
        eprintln!("git older than 2.38: skipped");
        return;
    }
    let c = CancelToken::new();
    let refs = r.git(&["for-each-ref"]);
    let index = std::fs::read(r.path().join(".git/index")).unwrap();
    let status = r.git(&["status", "--porcelain"]);

    let clash = g.merge_tree("HEAD", "clash", None, &c).unwrap();
    assert_eq!(clash.conflicts.len(), 1);
    assert_eq!(clash.conflicts[0].path, "src/parser.rs");
    let (a, b) = clash.conflicts[0].ranges[0];
    assert!(a <= 10 && 10 <= b, "conflict lines {a}-{b} cover line 10");
    assert!(
        g.merge_tree("HEAD", "apart", None, &c).unwrap().clean(),
        "same file, other lines: clean"
    );
    assert!(
        g.merge_tree("HEAD", "other", None, &c).unwrap().clean(),
        "other file: clean"
    );
    assert_eq!(
        g.changed_since_base("HEAD", "other", &c).unwrap(),
        vec!["README.md"]
    );

    // Simulation only: refs, index and work tree are exactly as before.
    assert_eq!(r.git(&["for-each-ref"]), refs);
    assert_eq!(std::fs::read(r.path().join(".git/index")).unwrap(), index);
    assert_eq!(r.git(&["status", "--porcelain"]), status);
}

#[test]
fn rebase_rehearsal_stops_at_the_conflicting_step() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", &text(30, &[]), "init");
    r.checkout_new("feature");
    r.commit_file("b.txt", "one\n", "step 1: new file");
    r.commit_file("a.txt", &text(30, &[(5, "feature five")]), "step 2: touch line 5");
    r.commit_file("c.txt", "three\n", "step 3: another file");
    r.git(&["checkout", "-q", "main"]);
    r.commit_file("a.txt", &text(30, &[(5, "main five")]), "main edits line 5");
    let g = repo(r.path());
    if !g.radar_supported() {
        return;
    }
    let c = CancelToken::new();
    let head = r.head();
    let (total, stop) = g.rehearse_rebase("main", "feature", &c).unwrap();
    let stop = stop.expect("the rebase would stop");
    assert_eq!((total, stop.step), (3, 2));
    assert_eq!(stop.summary, "step 2: touch line 5");
    assert_eq!(stop.conflicts[0].path, "a.txt");
    assert_eq!(r.head(), head, "nothing moved");
    // Onto itself: goes through.
    assert!(g.rehearse_rebase("feature", "feature", &c).unwrap().1.is_none());
}

#[test]
fn a_pair_takes_under_two_seconds_on_20k_commits() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.fast_history(20_000, 0);
    r.git(&["checkout", "-q", "-f", "main"]);
    r.checkout_new("side");
    r.commit_file("x.txt", "side\n", "side work");
    r.git(&["checkout", "-q", "main"]);
    r.commit_file("x.txt", "main\n", "main work");
    let g = repo(r.path());
    if !g.radar_supported() {
        return;
    }
    let start = Instant::now();
    let sim = g.merge_tree("main", "side", None, &CancelToken::new()).unwrap();
    let took = start.elapsed();
    assert_eq!(sim.conflicts.len(), 1);
    assert!(took < Duration::from_secs(2), "took {took:?}");
}
