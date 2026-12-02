//! Git notes and range-diff on real repositories.
use git_core::repo::RangeDiffKind;
use git_core::*;
use test_fixtures::{TestRepo, hermetic_env};

fn repo(path: &std::path::Path) -> Repo {
    hermetic_env();
    Repo::new(Git::discover().unwrap(), path)
}

#[test]
fn note_round_trip_through_commit_details() {
    let mut r = TestRepo::new();
    let oid = r.commit_file("a.txt", "a\n", "first");
    let repo = repo(r.path());
    let c = CancelToken::new();
    assert_eq!(repo.commit_details(&oid, &c).unwrap().note, None);
    repo.note_set(&oid, "reviewed: ok\nsecond line\n", &c).unwrap();
    let d = repo.commit_details(&oid, &c).unwrap();
    assert_eq!(d.note.as_deref(), Some("reviewed: ok\nsecond line"));
    assert_eq!(d.message, "first");
    // Replacing keeps one note.
    repo.note_set(&oid, "replaced", &c).unwrap();
    assert_eq!(
        repo.commit_details(&oid, &c).unwrap().note.as_deref(),
        Some("replaced")
    );
    repo.note_remove(&oid, &c).unwrap();
    assert_eq!(repo.commit_details(&oid, &c).unwrap().note, None);
    // Removing again is not an error; option-looking revisions are refused.
    repo.note_remove(&oid, &c).unwrap();
    assert!(repo.note_set("--ref=x", "x", &c).is_err());
}

#[test]
fn range_diff_of_a_rewritten_series() {
    let mut r = TestRepo::new();
    r.commit_file("base.txt", "base\n", "base");
    r.git(&["tag", "base"]);
    r.commit_file("a.txt", "a\n", "keep a");
    r.commit_file("b.txt", "1\n2\n3\n4\n5\n6\nb\n", "change b");
    r.commit_file("c.txt", "c\n", "drop c");
    r.git(&["tag", "old"]);
    // Rewrite: keep a, change one line of b (a small change keeps the pair), drop c, add d.
    r.git(&["reset", "-q", "--hard", "HEAD~2"]);
    r.commit_file("b.txt", "1\n2\n3\n4\n5\n6\nb changed\n", "change b");
    r.commit_file("d.txt", "d\n", "add d");
    let repo = repo(r.path());
    let c = CancelToken::new();
    let rd = repo
        .range_diff(&["base..old".to_owned(), "base..HEAD".to_owned()], &c)
        .unwrap();
    let kind = |s: &str| rd.iter().find(|e| e.subject == s).map(|e| e.kind);
    assert_eq!(kind("keep a"), Some(RangeDiffKind::Same));
    assert_eq!(kind("change b"), Some(RangeDiffKind::Changed));
    assert_eq!(kind("drop c"), Some(RangeDiffKind::Removed));
    assert_eq!(kind("add d"), Some(RangeDiffKind::Added));
    let changed = rd.iter().find(|e| e.subject == "change b").unwrap();
    assert!(
        changed.diff.iter().any(|l| l.contains("b changed")),
        "{:?}",
        changed.diff
    );
    // Symmetric form: from the merge base, so the shared "keep a" is not listed.
    let sym = repo.range_diff(&["old...HEAD".to_owned()], &c).unwrap();
    assert_eq!(sym.len(), rd.len() - 1);
    assert!(sym.iter().all(|e| e.subject != "keep a"));
    assert!(repo.range_diff(&[], &c).is_err());
    assert!(repo.range_diff(&["-x".to_owned()], &c).is_err());
}
