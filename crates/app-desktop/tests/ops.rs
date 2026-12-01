//! Phase 3 gate at the application level: every user operation goes through
//! `ops::run_op` (the same path the UI uses), is journaled, can be undone and leaves
//! the repository consistent (`git fsck`).
use std::collections::BTreeSet;

use git_core::diff::LineKind;
use git_core::{CancelToken, Git, MergeMode, Repo, ResetMode};
use git_herder::ops::{GitOp, OpOutcome, run_op};
use git_ops_journal::Journal;
use parking_lot::Mutex;
use test_fixtures::{TestRepo, hermetic_env};

struct Ctx {
    repo: Repo,
    journal: Mutex<Journal>,
    c: CancelToken,
}

impl Ctx {
    fn new(t: &TestRepo) -> Self {
        hermetic_env();
        Self {
            repo: Repo::new(Git::discover().unwrap(), t.path()),
            journal: Mutex::new(Journal::in_memory()),
            c: CancelToken::new(),
        }
    }
    fn run(&self, op: GitOp) -> OpOutcome {
        let out = run_op(&self.repo, &op, &self.journal, &self.c);
        assert!(out.ok, "{} failed: {}", out.label, out.message);
        out
    }
    fn undo(&self, out: &OpOutcome) {
        let id = out.journal_id.expect("operation was journaled");
        self.run(GitOp::Undo(id));
    }
    fn head(&self) -> String {
        self.repo.head_oid(&self.c).unwrap().unwrap()
    }
    fn fsck(&self) {
        self.repo.fsck(&self.c).expect("git fsck reports no corruption");
    }
}

fn commit(message: &str) -> GitOp {
    GitOp::Commit {
        message: message.into(),
        amend: false,
        signoff: false,
        no_verify: false,
        all: false,
    }
}

#[test]
fn full_cycle_with_line_staging_undo_and_fsck() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "one\ntwo\nthree\n", "init");
    let x = Ctx::new(&t);

    // Partial staging: only the first added line.
    t.write("a.txt", "one\nNEW-1\ntwo\nthree\nNEW-2\n");
    let file = x
        .repo
        .diff_worktree(Some("a.txt"), false, &x.c)
        .unwrap()
        .remove(0);
    let added: Vec<usize> = file.hunks[0]
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == LineKind::Added)
        .map(|(i, _)| i)
        .collect();
    let first: BTreeSet<usize> = added.iter().take(1).copied().collect();
    x.run(GitOp::StageLines {
        file: Box::new(file.clone()),
        hunk: 0,
        lines: first,
        reverse: false,
    });
    let staged = x.repo.diff_staged(None, false, &x.c).unwrap();
    let staged_text: String = staged[0]
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .map(|l| l.content.clone())
        .collect();
    assert!(staged_text.contains("NEW-1") && !staged_text.contains("NEW-2"));

    // Commit, amend, undo the amend.
    let base = x.head();
    x.run(commit("feat: first line"));
    let after_commit = x.head();
    assert_ne!(after_commit, base);
    let amend = x.run(GitOp::Commit {
        message: "feat: first line (amended)".into(),
        amend: true,
        signoff: false,
        no_verify: false,
        all: false,
    });
    assert_ne!(x.head(), after_commit);
    x.undo(&amend);
    assert_eq!(x.head(), after_commit, "undo amend restores the original commit");

    // Branch, commit there, merge back.
    x.run(GitOp::CreateBranch {
        name: "topic".into(),
        start: None,
        checkout: true,
    });
    t.write("b.txt", "b\n");
    x.run(GitOp::Stage(vec!["b.txt".into()]));
    x.run(commit("feat: b"));
    x.run(GitOp::Checkout {
        target: "main".into(),
        auto_stash: true,
    });
    x.run(GitOp::Merge {
        rev: "topic".into(),
        mode: MergeMode::NoFastForward,
    });
    assert!(t.path().join("b.txt").exists());

    // Stash the remaining change and pop it back.
    x.run(GitOp::StashPush {
        message: Some("wip".into()),
        include_untracked: true,
        paths: Vec::new(),
    });
    assert!(!x.repo.status(&x.c).unwrap().is_dirty());
    x.run(GitOp::StashApply { index: 0, pop: true });
    assert!(t.read("a.txt").contains("NEW-2"));
    x.fsck();
}

#[test]
fn destructive_operations_are_undoable() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.commit_file("a.txt", "b\n", "second");
    let x = Ctx::new(&t);

    // Discard keeps a backup and undo brings the edit back byte-for-byte.
    t.write("a.txt", "precious edit\n");
    t.write("new.txt", "untracked work\n");
    let discard = x.run(GitOp::Discard {
        tracked: vec!["a.txt".into()],
        untracked: vec!["new.txt".into()],
    });
    assert_eq!(t.read("a.txt"), "b\n");
    assert!(!t.path().join("new.txt").exists());
    x.undo(&discard);
    assert_eq!(t.read("a.txt"), "precious edit\n");
    assert_eq!(t.read("new.txt"), "untracked work\n");

    // Hard reset and branch deletion.
    x.run(GitOp::Stage(vec!["a.txt".into(), "new.txt".into()]));
    x.run(commit("third"));
    let before = x.head();
    let reset = x.run(GitOp::Reset {
        rev: "HEAD~2".into(),
        mode: ResetMode::Hard,
    });
    assert_ne!(x.head(), before);
    x.undo(&reset);
    assert_eq!(x.head(), before);

    x.run(GitOp::CreateBranch {
        name: "doomed".into(),
        start: None,
        checkout: false,
    });
    let del = x.run(GitOp::DeleteBranch {
        name: "doomed".into(),
        force: true,
    });
    assert!(!x.repo.branches(&x.c).unwrap().iter().any(|b| b.name == "doomed"));
    x.undo(&del);
    assert!(x.repo.branches(&x.c).unwrap().iter().any(|b| b.name == "doomed"));

    // Stash drop.
    t.write("a.txt", "stashed\n");
    x.run(GitOp::StashPush {
        message: None,
        include_untracked: false,
        paths: Vec::new(),
    });
    let drop = x.run(GitOp::StashDrop { index: 0 });
    assert!(x.repo.stashes(&x.c).unwrap().is_empty());
    x.undo(&drop);
    assert_eq!(x.repo.stashes(&x.c).unwrap().len(), 1);
    x.fsck();
}

#[test]
fn failures_are_reported_not_panicking() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let x = Ctx::new(&t);
    // Nothing staged: commit must fail cleanly with a classified error.
    let out = run_op(&x.repo, &commit("empty"), &x.journal, &x.c);
    assert!(!out.ok);
    // A stale index.lock is reported, not corrupted.
    std::fs::write(t.path().join(".git/index.lock"), b"").unwrap();
    t.write("a.txt", "changed\n");
    let out = run_op(&x.repo, &GitOp::Stage(vec!["a.txt".into()]), &x.journal, &x.c);
    assert!(!out.ok);
    assert_eq!(out.kind, Some(git_core::FailureKind::IndexLocked));
    std::fs::remove_file(t.path().join(".git/index.lock")).unwrap();
    x.run(GitOp::Stage(vec!["a.txt".into()]));
    // Unicode and spaces in paths.
    t.write("dír con espacios/ñandú.txt", "x\n");
    x.run(GitOp::Stage(vec!["dír con espacios/ñandú.txt".into()]));
    x.run(commit("unicode path"));
    x.fsck();
}

#[test]
fn rename_records_case_only_changes() {
    let mut t = TestRepo::new();
    t.commit_file("Readme.md", "keep\n", "init");
    let x = Ctx::new(&t);
    x.run(GitOp::Rename {
        from: "Readme.md".into(),
        to: "README.md".into(),
    });
    x.run(commit("rename readme"));
    let files = t.git(&["ls-files"]);
    assert_eq!(files.trim(), "README.md");
    assert_eq!(t.read("README.md"), "keep\n");
    x.fsck();
}
