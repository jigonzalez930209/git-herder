//! Operations do what their name says, also in the less common cases.
use std::path::Path;
use std::time::{Duration, Instant};

use git_core::{CancelToken, ConflictSide, Git, MergeMode, RebaseAction, Repo};
use git_herder::ops::sandbox::simulate;
use git_herder::ops::{GitOp, OpOutcome, ignore_pattern, run_op};
use git_herder::watcher::{Change, RepoWatcher};
use git_ops_journal::Journal;
use parking_lot::Mutex;
use test_fixtures::{TestRepo, git, git_raw, hermetic_env};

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
    fn undo(&self, o: &OpOutcome) {
        self.ok(GitOp::Undo(o.journal_id.expect("journaled")));
    }
}

fn commit(message: &str) -> GitOp {
    GitOp::Commit {
        message: message.into(),
        amend: false,
        signoff: false,
        no_verify: false,
        all: true,
    }
}

/// `main` with a commit, a merged side branch `o`, and the oid of the first commit.
fn with_merge() -> (TestRepo, String) {
    let mut t = TestRepo::new();
    let base = t.commit_file("a.txt", "a\n", "init");
    t.checkout_new("o");
    t.commit_file("o.txt", "o\n", "side work");
    t.checkout("main");
    t.commit_file("m.txt", "m\n", "main work");
    t.git(&["merge", "--no-ff", "-q", "-m", "merge o", "o"]);
    (t, base)
}

#[test]
fn a_side_that_deleted_the_file_can_be_taken() {
    for side in [ConflictSide::Ours, ConflictSide::Theirs] {
        let mut t = TestRepo::new();
        t.commit_file("d.txt", "d\n", "init");
        t.checkout_new("o");
        t.commit_file("d.txt", "changed\n", "change");
        t.checkout("main");
        t.git(&["rm", "-q", "d.txt"]);
        t.git(&["commit", "-qm", "delete"]);
        let _ = git_raw(t.path(), &["merge", "o"]);
        let x = Ctx::new(t.path());
        x.ok(GitOp::ResolveSide {
            path: "d.txt".into(),
            side,
        });
        assert_eq!(t.git(&["ls-files", "-u"]), "");
        assert_eq!(t.path().join("d.txt").exists(), side == ConflictSide::Theirs);
    }
}

#[test]
fn reword_changes_the_message() {
    let mut t = TestRepo::new();
    let base = t.commit_file("a.txt", "a\n", "init");
    t.commit_file("b.txt", "b\n", "old message");
    t.commit_file("c.txt", "c\n", "last");
    let x = Ctx::new(t.path());
    let mut todo = x.repo.rebase_plan(&base, &x.c).unwrap();
    todo[0].action = RebaseAction::Reword;
    todo[0].message = Some("#7 it's \"new\" $HOME\n\nbody".into());
    x.ok(GitOp::RebaseInteractive { base, todo });
    assert_eq!(
        t.git(&["log", "-1", "--skip=1", "--format=%B"]).trim(),
        "#7 it's \"new\" $HOME\n\nbody"
    );
    assert_eq!(t.git(&["log", "-1", "--format=%s"]).trim(), "last");
}

#[test]
fn a_rebase_plan_over_a_merge_runs() {
    let (t, base) = with_merge();
    let x = Ctx::new(t.path());
    let todo = x.repo.rebase_plan(&base, &x.c).unwrap();
    assert_eq!(todo.len(), 2, "{todo:?}");
    x.ok(GitOp::RebaseInteractive { base, todo });
    assert!(t.path().join("o.txt").exists() && t.path().join("m.txt").exists());
}

#[test]
fn merges_can_be_reverted() {
    let (t, _) = with_merge();
    Ctx::new(t.path()).ok(GitOp::Revert(t.head()));
    assert!(!t.path().join("o.txt").exists() && t.path().join("m.txt").exists());
}

#[test]
fn messages_may_start_with_a_hash() {
    let t = TestRepo::new();
    t.write("a", "a");
    Ctx::new(t.path()).ok(commit("#123 fix login\n\n# heading"));
    assert_eq!(
        t.git(&["log", "-1", "--format=%B"]).trim(),
        "#123 fix login\n\n# heading"
    );
}

#[test]
fn the_first_commit_can_be_undone() {
    let t = TestRepo::new();
    t.write("a", "a");
    let x = Ctx::new(t.path());
    let o = x.ok(commit("first"));
    x.undo(&o);
    let st = x.repo.status(&x.c).unwrap();
    assert!(st.unborn && st.staged() == 1);
}

#[test]
fn undoing_a_squash_removes_only_the_squash() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.checkout_new("o");
    t.commit_file("o.txt", "o\n", "o");
    t.checkout("main");
    let squash = || GitOp::Merge {
        rev: "o".into(),
        mode: MergeMode::Squash,
    };
    let x = Ctx::new(t.path());
    let o = x.ok(squash());
    x.undo(&o);
    assert_eq!(t.git(&["status", "--short"]), "");
    // Anything staged later is newer work.
    let o = x.ok(squash());
    t.write("mine.txt", "mine\n");
    t.git(&["add", "mine.txt"]);
    assert!(!x.run(GitOp::Undo(o.journal_id.unwrap())).ok);
    assert_eq!(t.read("mine.txt"), "mine\n");
}

#[test]
fn unstaging_a_rename_unstages_both_names() {
    let mut t = TestRepo::new();
    t.commit_file("old.txt", "one\ntwo\nthree\n", "init");
    t.git(&["mv", "old.txt", "new.txt"]);
    Ctx::new(t.path()).ok(GitOp::Unstage(vec!["new.txt".into()]));
    assert_eq!(t.git(&["diff", "--cached", "--name-only"]), "");
}

#[test]
fn an_existing_local_branch_is_opened() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let _remote = t.add_bare_remote();
    t.checkout_new("topic");
    t.git(&["push", "-q", "-u", "origin", "topic"]);
    t.checkout("main");
    Ctx::new(t.path()).ok(GitOp::CheckoutRemote {
        remote_branch: "origin/topic".into(),
        local: "topic".into(),
    });
    assert_eq!(t.git(&["branch", "--show-current"]).trim(), "topic");
}

#[test]
fn ignored_names_are_exact() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.write("[id].log", "x").write("i.log", "x");
    let x = Ctx::new(t.path());
    x.ok(GitOp::Ignore {
        pattern: ignore_pattern("[id].log"),
        local: true,
    });
    let st = x.repo.status(&x.c).unwrap();
    let left: Vec<&str> = st.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(left, ["i.log"]);
}

#[cfg(unix)]
#[test]
fn discarding_a_symlink_can_be_undone() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let link = t.path().join("lnk");
    std::os::unix::fs::symlink("a.txt", &link).unwrap();
    let x = Ctx::new(t.path());
    let o = x.ok(GitOp::Discard {
        tracked: vec![],
        untracked: vec!["lnk".into()],
    });
    assert!(std::fs::symlink_metadata(&link).is_err());
    x.undo(&o);
    assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("a.txt"));
}

#[test]
fn the_preview_knows_about_uncommitted_changes() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    t.commit_file("b.txt", "b\n", "b");
    t.checkout_new("o");
    t.commit_file("a.txt", "o\n", "o");
    t.checkout("main");
    let x = Ctx::new(t.path());
    let merge = GitOp::Merge {
        rev: "o".into(),
        mode: MergeMode::Default,
    };
    let error = || {
        simulate(&Git::discover().unwrap(), &x.repo, &merge, None, &x.c)
            .unwrap()
            .error
    };
    t.write("b.txt", "unrelated\n");
    assert_eq!(error(), None);
    t.write("a.txt", "local\n");
    assert!(error().is_some_and(|e| e.contains("a.txt")));
    assert!(!x.run(merge.clone()).ok, "the real merge fails too");
}

#[test]
fn commits_in_a_linked_worktree_are_noticed() {
    let mut t = TestRepo::new();
    t.commit_file("a.txt", "a\n", "init");
    let dir = tempfile::tempdir().unwrap();
    let wt = dir.path().join("wt");
    t.git(&["worktree", "add", "-q", "-b", "wt", wt.to_str().unwrap()]);
    let mut w = RepoWatcher::new(Duration::from_millis(100));
    assert!(w.watch(1, &wt));
    git(&wt, &["commit", "-q", "--allow-empty", "-m", "external"]);
    let start = Instant::now();
    let mut got = Vec::new();
    while got.is_empty() && start.elapsed() < Duration::from_secs(5) {
        got = w.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(got, vec![(1, Change::Git)]);
}

#[test]
fn sidebar_drops_land_before_the_target() {
    let mut st = repo_store::Store::in_memory();
    let repos: Vec<TestRepo> = (0..4).map(|_| TestRepo::new()).collect();
    let ids: Vec<u64> = repos.iter().map(|r| st.add_project(r.path()).unwrap()).collect();
    let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
    st.move_before(d, a).unwrap();
    st.move_before(c, a).unwrap();
    assert_eq!(st.data.sorted_ids(), [d, c, a, b]);
    st.move_before(d, b).unwrap();
    assert_eq!(st.data.sorted_ids(), [c, a, d, b]);
}
