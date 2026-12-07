//! Phase 3 gate: every undoable operation restores the exact previous refs and content.
use git_core::repo::CommitOptions;
use git_core::{CancelToken, Git, MergeMode, Repo, ResetMode};
use git_ops_journal::{Journal, OpKind};
use test_fixtures::{TestRepo, hermetic_env};

fn setup() -> (TestRepo, Repo, Journal) {
    hermetic_env();
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "one\n", "init");
    let r = Repo::new(Git::discover().unwrap(), t.path());
    (t, r, Journal::in_memory())
}
fn c() -> CancelToken {
    CancelToken::new()
}
fn heads() -> Vec<String> {
    vec!["refs/heads/main".into()]
}

#[test]
fn undo_commit_and_amend() {
    let (t, r, mut j) = setup();
    let before = t.head();
    t.write("a.txt", "two\n");
    r.stage_all(&c()).unwrap();
    let id = j.begin(&r, OpKind::Commit, "commit", &heads(), &c()).unwrap();
    r.commit("second", &CommitOptions::default(), &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(t.head(), before);
    assert_eq!(r.status(&c()).unwrap().staged(), 1, "changes are kept staged");
    // amend
    r.commit("second", &CommitOptions::default(), &c()).unwrap();
    let pre_amend = t.head();
    let id = j.begin(&r, OpKind::Amend, "amend", &heads(), &c()).unwrap();
    r.commit(
        "second (amended)",
        &CommitOptions {
            amend: true,
            ..Default::default()
        },
        &c(),
    )
    .unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    assert_ne!(t.head(), pre_amend);
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(t.head(), pre_amend);
    assert!(j.undo(id, &r, &c()).is_err(), "cannot undo twice");
}

#[test]
fn undo_hard_reset_restores_worktree() {
    let (mut t, r, mut j) = setup();
    t.commit_file("a.txt", "two\n", "second");
    let before = t.head();
    t.write("a.txt", "uncommitted work\n");
    let id = j
        .begin(&r, OpKind::Reset, "reset --hard", &heads(), &c())
        .unwrap();
    r.reset("HEAD~1", ResetMode::Hard, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    assert_eq!(t.read("a.txt"), "one\n");
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(t.head(), before);
    assert_eq!(t.read("a.txt"), "uncommitted work\n");
}

#[test]
fn undo_discard_restores_tracked_and_untracked() {
    let (t, r, mut j) = setup();
    t.write("a.txt", "modified\n");
    t.write("new dir/ñ.txt", "untracked\n");
    let id = j.begin(&r, OpKind::Discard, "discard", &[], &c()).unwrap();
    j.backup_files(id, &r, &["a.txt", "new dir/ñ.txt"], &c()).unwrap();
    r.discard(&["a.txt"], &["new dir/ñ.txt"], &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    assert_eq!(t.read("a.txt"), "one\n");
    assert!(!t.path().join("new dir/ñ.txt").exists());
    let backup = j.entry(id).unwrap().backup_ref.clone().unwrap();
    assert!(
        r.read_ref(&backup, &c()).unwrap().is_some(),
        "blobs are kept reachable"
    );
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(t.read("a.txt"), "modified\n");
    assert_eq!(t.read("new dir/ñ.txt"), "untracked\n");
}

#[test]
fn undo_branch_delete_checkout_merge_and_stash_drop() {
    let (mut t, r, mut j) = setup();
    // branch delete
    t.checkout_new("feature");
    t.commit_file("f", "f", "feature work");
    let tip = t.head();
    t.checkout("main");
    let refs = vec!["refs/heads/feature".to_owned()];
    let id = j
        .begin(&r, OpKind::BranchDelete, "delete feature", &refs, &c())
        .unwrap();
    r.delete_branch("feature", true, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(r.read_ref("refs/heads/feature", &c()).unwrap(), Some(tip.clone()));
    // checkout
    let id = j
        .begin(&r, OpKind::Checkout, "checkout feature", &[], &c())
        .unwrap();
    r.checkout("feature", &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().branch.as_deref(), Some("main"));
    // merge
    let before = t.head();
    let id = j
        .begin(&r, OpKind::Merge, "merge feature", &heads(), &c())
        .unwrap();
    r.merge("feature", MergeMode::NoFastForward, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(t.head(), before);
    // stash drop
    t.write("a.txt", "stashed\n");
    r.stash_push(Some("keep me"), false, &[], &c()).unwrap();
    let s = r.stashes(&c()).unwrap().remove(0);
    let id = j.begin(&r, OpKind::StashDrop, "drop", &[], &c()).unwrap();
    j.record_stash(id, s.oid.clone(), s.message.clone());
    r.stash_drop(0, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    assert!(r.stashes(&c()).unwrap().is_empty());
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(r.stashes(&c()).unwrap()[0].oid, s.oid);
    assert!(r.fsck(&c()).is_ok());
}

#[test]
fn refuses_undo_after_newer_work_and_persists() {
    let (mut t, r, _) = setup();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.json");
    let mut j = Journal::open(&path).unwrap();
    t.write("a.txt", "x\n");
    r.stage_all(&c()).unwrap();
    let id = j.begin(&r, OpKind::Commit, "commit", &heads(), &c()).unwrap();
    r.commit("x", &CommitOptions::default(), &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    t.commit_file("b", "b", "newer");
    assert!(j.undo(id, &r, &c()).is_err());
    let reopened = Journal::open(&path).unwrap();
    assert_eq!(reopened.entries.len(), 1);
    // corrupted file recovery
    std::fs::write(&path, "{ not json").unwrap();
    let fresh = Journal::open(&path).unwrap();
    assert!(fresh.entries.is_empty());
    assert!(path.with_extension("corrupt").exists());
    assert_eq!(Journal::expire_backups(&r, 0, &c()).unwrap(), 0);
}

#[test]
fn undo_branch_create_checked_out_and_refuses_moved() {
    let (mut t, r, _) = setup();
    let dir = tempfile::tempdir().unwrap();
    let mut j = Journal::open(&dir.path().join("j.json")).unwrap();
    let refs = vec!["refs/heads/feat".to_owned()];
    let id = j
        .begin(&r, OpKind::BranchCreate, "new branch", &refs, &c())
        .unwrap();
    r.create_branch("feat", None, true, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().branch.as_deref(), Some("feat"));

    // Undoing a checked-out BranchCreate switches back to main first instead of leaving HEAD unborn.
    j.undo(id, &r, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().branch.as_deref(), Some("main"));
    assert!(r.read_ref("refs/heads/feat", &c()).unwrap().is_none());

    // If a new commit was made on the created branch, undo refuses instead of orphaning it.
    let id2 = j
        .begin(&r, OpKind::BranchCreate, "new branch 2", &refs, &c())
        .unwrap();
    r.create_branch("feat", None, true, &c()).unwrap();
    j.finish(id2, &r, true, None, &c()).unwrap();
    t.commit_file("c.txt", "c\n", "work on feat");
    assert!(j.undo(id2, &r, &c()).is_err());
}

#[test]
fn undo_reset_hard_on_clean_repo_restores_clean_tree() {
    let (mut t, r, _) = setup();
    let before = t.head();
    t.commit_file("second.txt", "2\n", "second");
    let dir = tempfile::tempdir().unwrap();
    let mut j = Journal::open(&dir.path().join("j.json")).unwrap();
    let id = j.begin(&r, OpKind::Reset, "reset hard", &heads(), &c()).unwrap();
    j.record_reset_mode(id, ResetMode::Hard);
    r.reset(&before, ResetMode::Hard, &c()).unwrap();
    j.finish(id, &r, true, None, &c()).unwrap();

    j.undo(id, &r, &c()).unwrap();
    assert!(!r.status(&c()).unwrap().is_dirty());
}
