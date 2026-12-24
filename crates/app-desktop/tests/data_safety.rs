//! Operations must never lose or damage work the user did not ask to touch.
use std::collections::BTreeSet;
use std::path::Path;

use git_core::diff::LineKind;
use git_core::{CancelToken, Git, Repo, ResetMode};
use git_herder::ops::{GitOp, OpOutcome, run_op};
use git_ops_journal::Journal;
use parking_lot::Mutex;
use test_fixtures::{Scenario, TestRepo, build, git, git_raw, hermetic_env};

struct Ctx {
    repo: Repo,
    journal: Mutex<Journal>,
    c: CancelToken,
}

impl Ctx {
    fn new(path: &Path) -> Self {
        hermetic_env();
        Self {
            repo: Repo::new(Git::discover().unwrap(), path),
            journal: Mutex::new(Journal::in_memory()),
            c: CancelToken::new(),
        }
    }
    fn run(&self, op: GitOp) -> OpOutcome {
        run_op(&self.repo, &op, &self.journal, &self.c)
    }
    fn ok(&self, op: GitOp) -> OpOutcome {
        let o = self.run(op);
        assert!(o.ok, "{} failed: {}", o.label, o.message);
        o
    }
    fn undo(&self, o: &OpOutcome) -> OpOutcome {
        self.run(GitOp::Undo(o.journal_id.expect("journaled")))
    }
}

fn checkout(target: &str, auto_stash: bool) -> GitOp {
    GitOp::Checkout {
        target: target.into(),
        auto_stash,
    }
}

fn discard(path: &str) -> GitOp {
    GitOp::Discard {
        tracked: vec![path.into()],
        untracked: vec![],
    }
}

fn push(branch: &str, set_upstream: bool) -> GitOp {
    GitOp::Push {
        remote: None,
        branch: Some(branch.into()),
        set_upstream,
        force_with_lease: false,
        tags: false,
    }
}

/// `main` and `other` change `a.txt` differently; merging `other` conflicts.
fn conflicting() -> TestRepo {
    let mut t = TestRepo::new();
    t.commit_file("w.txt", "w\n", "w");
    t.commit_file("a.txt", "a\n", "init");
    t.checkout_new("other");
    t.commit_file("a.txt", "other\n", "other");
    t.checkout("main");
    t.commit_file("a.txt", "main\n", "main");
    t
}

#[test]
fn a_refused_checkout_leaves_the_users_stash_alone() {
    let t = conflicting();
    t.write("w.txt", "precious\n");
    t.git(&["stash"]);
    t.write("a.txt", "local edit\n");
    let x = Ctx::new(t.path());
    assert!(!x.run(checkout("other", false)).ok);
    assert_eq!(t.git(&["stash", "list"]).lines().count(), 1);
    assert_eq!(t.read("w.txt"), "w\n");
    assert_eq!(t.read("a.txt"), "local edit\n");
}

#[test]
fn auto_stash_without_anything_to_stash_keeps_older_stashes() {
    let b = build(Scenario::WithSubmodule);
    let t = &b.repo;
    let status = t.git(&["submodule", "status"]);
    let sub = status.split_whitespace().nth(1).expect("submodule path");
    t.write("old.txt", "precious\n");
    t.git(&["stash", "-u"]);
    t.write(&format!("{sub}/dirty.txt"), "x\n");
    t.branch("other");
    Ctx::new(t.path()).ok(checkout("other", true));
    assert_eq!(t.git(&["stash", "list"]).lines().count(), 1);
    assert!(!t.path().join("old.txt").exists());
}

#[test]
fn auto_stash_still_carries_the_changes_over() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.branch("other");
    t.write("a.txt", "edit\n");
    Ctx::new(t.path()).ok(checkout("other", true));
    assert_eq!(t.read("a.txt"), "edit\n");
    assert_eq!(t.git(&["stash", "list"]), "");
}

#[test]
fn file_names_are_never_patterns() {
    let mut t = TestRepo::new();
    t.write("[id].tsx", "x\n").write("d.tsx", "d\n");
    t.commit_all("init");
    t.write("[id].tsx", "x2\n").write("d.tsx", "unsaved\n");
    let x = Ctx::new(t.path());
    x.ok(discard("[id].tsx"));
    assert_eq!(
        (t.read("[id].tsx").as_str(), t.read("d.tsx").as_str()),
        ("x\n", "unsaved\n")
    );
    t.write("[id].tsx", "x3\n");
    x.ok(GitOp::Stage(vec!["[id].tsx".into()]));
    assert_eq!(t.git(&["diff", "--cached", "--name-only"]).trim(), "[id].tsx");
    x.ok(GitOp::Unstage(vec!["[id].tsx".into()]));
    t.write("[n]ew", "1").write("new", "2");
    x.ok(GitOp::Discard {
        tracked: vec![],
        untracked: vec!["[n]ew".into()],
    });
    assert!(t.path().join("new").exists() && !t.path().join("[n]ew").exists());
    x.ok(GitOp::StashPush {
        message: None,
        include_untracked: true,
        paths: vec!["[id].tsx".into()],
    });
    assert_eq!(t.read("d.tsx"), "unsaved\n");
}

#[test]
fn hard_reset_in_a_conflict_can_be_undone() {
    let t = conflicting();
    t.write("w.txt", "uncommitted\n");
    let _ = git_raw(t.path(), &["merge", "other"]);
    let x = Ctx::new(t.path());
    assert!(x.repo.status(&x.c).unwrap().conflicted() > 0);
    let o = x.ok(GitOp::Reset {
        rev: "HEAD".into(),
        mode: ResetMode::Hard,
    });
    assert_eq!(t.read("w.txt"), "w\n");
    let u = x.undo(&o);
    assert!(u.ok, "{}", u.message);
    assert_eq!(t.read("w.txt"), "uncommitted\n");
}

#[test]
fn undo_never_overwrites_newer_work() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.write("a.txt", "first\n");
    let x = Ctx::new(t.path());
    let o = x.ok(discard("a.txt"));
    t.write("a.txt", "newer\n");
    let u = x.undo(&o);
    assert!(!u.ok && u.message.contains("a.txt"), "{}", u.message);
    assert_eq!(t.read("a.txt"), "newer\n");
    // Without newer work it still restores, also after a refused attempt.
    t.write("a.txt", "a\n");
    assert!(x.undo(&o).ok);
    assert_eq!(t.read("a.txt"), "first\n");

    let o = x.ok(GitOp::Reset {
        rev: "HEAD".into(),
        mode: ResetMode::Hard,
    });
    t.write("a.txt", "newer\n");
    assert!(!x.undo(&o).ok);
    assert_eq!(t.read("a.txt"), "newer\n");
}

#[test]
fn pushing_a_branch_pushes_that_branch() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let remote = t.add_bare_remote();
    let refs = || {
        git(
            remote.path(),
            &["for-each-ref", "--format=%(refname:short) %(subject)"],
        )
    };
    let x = Ctx::new(t.path());
    // A new branch is published.
    t.checkout_new("topic");
    t.commit_file("b.txt", "b\n", "b");
    x.ok(push("topic", true));
    assert!(refs().contains("topic b"), "{}", refs());
    // Another branch: the checked-out one stays where it was.
    t.commit_file("c.txt", "c\n", "private");
    t.git(&["branch", "side", "main"]);
    x.ok(push("side", true));
    assert!(
        refs().contains("side init") && !refs().contains("private"),
        "{}",
        refs()
    );
    // The toolbar button pushes the current branch.
    x.ok(push("topic", false));
    assert!(refs().contains("topic private"));
}

#[test]
fn pushing_without_a_remote_explains_it() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let o = Ctx::new(t.path()).run(push("main", true));
    assert!(!o.ok && o.message.contains("no remote"), "{}", o.message);
}

#[test]
fn commit_all_refuses_unresolved_conflicts() {
    let t = conflicting();
    let _ = git_raw(t.path(), &["merge", "other"]);
    t.write("notes.txt", "n\n");
    let head = t.head();
    let o = Ctx::new(t.path()).run(GitOp::Commit {
        message: "wip".into(),
        amend: false,
        signoff: false,
        no_verify: false,
        all: true,
    });
    assert!(!o.ok && o.message.contains("conflict"), "{}", o.message);
    assert_eq!(t.head(), head);
    assert!(t.git(&["ls-files", "-u"]).contains("a.txt"));
}

#[test]
fn ignoring_keeps_a_gitignore_that_is_not_utf8() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.write_bytes(".gitignore", b"# caf\xe9\n.env");
    Ctx::new(t.path()).ok(GitOp::Ignore {
        pattern: "/x".into(),
        local: false,
    });
    let b = std::fs::read(t.path().join(".gitignore")).unwrap();
    assert_eq!(b, b"# caf\xe9\n.env\n/x\n");
}

#[test]
fn line_staging_refuses_text_it_would_damage() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "one\n", "init");
    t.write_bytes("a.txt", b"one\ncaf\xe9\n");
    let x = Ctx::new(t.path());
    let file = x
        .repo
        .diff_worktree(Some("a.txt"), false, &x.c)
        .unwrap()
        .remove(0);
    let lines: BTreeSet<usize> = (0..file.hunks[0].lines.len())
        .filter(|i| file.hunks[0].lines[*i].kind == LineKind::Added)
        .collect();
    let o = x.run(GitOp::StageLines {
        file: Box::new(file),
        hunk: 0,
        lines,
        reverse: false,
    });
    assert!(!o.ok && o.message.contains("UTF-8"), "{}", o.message);
    // The whole file is staged byte for byte.
    x.ok(GitOp::Stage(vec!["a.txt".into()]));
    assert_eq!(git_raw(t.path(), &["show", ":a.txt"]).stdout, b"one\ncaf\xe9\n");
}

#[test]
fn undo_is_only_promised_when_it_exists() {
    let force = GitOp::Push {
        remote: None,
        branch: None,
        set_upstream: false,
        force_with_lease: true,
        tags: false,
    };
    let text = |op: &GitOp| git_herder::ui::dialogs::confirm_text(op, false).1;
    git_herder::i18n::set_language("en");
    assert!(!text(&force).contains("undo"));
    assert!(!text(&GitOp::DeleteTag("v1".into())).contains("undo"));
    assert!(text(&discard("a")).contains("undo"));
}
