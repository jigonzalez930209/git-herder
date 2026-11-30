//! Phase 1 gate: every repository state + Phase 3/6 operation cycles on real repositories.
use std::collections::BTreeSet;

use git_core::diff::build_partial_patch;
use git_core::log::LogQuery;
use git_core::repo::{CommitOptions, PushOptions, SequencerAction};
use git_core::*;
use test_fixtures::{Scenario, TestRepo, build, hermetic_env};

fn repo(path: &std::path::Path) -> Repo {
    hermetic_env();
    Repo::new(Git::discover().unwrap(), path)
}

fn c() -> CancelToken {
    CancelToken::new()
}

#[test]
fn every_state_is_detected() {
    for s in Scenario::ALL {
        let b = build(s);
        let r = repo(b.repo.path());
        let st = r.status(&c()).unwrap_or_else(|e| panic!("{s:?}: {e}"));
        match s {
            Scenario::Empty => assert!(st.unborn && !st.is_dirty()),
            Scenario::Clean => assert!(!st.is_dirty() && st.branch.as_deref() == Some("main")),
            Scenario::Untracked => assert_eq!(st.untracked(), 1),
            Scenario::Unstaged => assert_eq!((st.unstaged(), st.staged()), (1, 0)),
            Scenario::Staged => assert_eq!((st.unstaged(), st.staged()), (0, 1)),
            Scenario::Ahead => assert_eq!((st.ahead, st.behind), (2, 0)),
            Scenario::Behind => assert_eq!((st.ahead, st.behind), (0, 1)),
            Scenario::Diverged => assert_eq!((st.ahead, st.behind), (1, 1)),
            Scenario::Detached => assert!(st.detached && st.branch.is_none()),
            Scenario::Conflict => {
                assert_eq!(st.conflicted(), 1);
                assert_eq!(st.operation, Some(InProgressOp::Merge));
            }
            Scenario::WithWorktree => {
                let w = r.worktrees(&c()).unwrap();
                assert_eq!(w.len(), 2);
                assert_eq!(w[1].branch.as_deref(), Some("wt-branch"));
            }
            Scenario::WithSubmodule => {
                let subs = r.submodules(&c()).unwrap();
                assert_eq!(subs.len(), 1);
                assert_eq!(subs[0].path, "libs/sub");
                assert_eq!(subs[0].state, SubmoduleState::UpToDate);
            }
        }
    }
}

#[test]
fn empty_repo_log_is_empty_not_error() {
    let b = build(Scenario::Empty);
    let r = repo(b.repo.path());
    assert!(r.log(&LogQuery::page(0, 100), &c()).unwrap().is_empty());
    assert_eq!(r.head_oid(&c()).unwrap(), None);
    assert!(r.branches(&c()).unwrap().is_empty());
}

#[test]
fn full_e2e_cycle_with_fsck() {
    let mut t = TestRepo::new();
    t.commit_file(
        "file with spaces ñ.txt",
        "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n",
        "init",
    );
    let r = repo(t.path());
    // modify two distant lines, stage only the first hunk's change
    t.write("file with spaces ñ.txt", "ONE\n2\n3\n4\n5\n6\n7\n8\n9\nTEN\n");
    let diffs = r.diff_worktree(None, false, &c()).unwrap();
    assert_eq!(diffs.len(), 1);
    let f = &diffs[0];
    let hunk = &f.hunks[0];
    let sel: BTreeSet<usize> = hunk
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.content == "1" || l.content == "ONE")
        .map(|(i, _)| i)
        .collect();
    let patch = build_partial_patch(f, 0, &sel, false).unwrap();
    r.apply_cached(&patch, false, &c()).unwrap();
    let staged = r.diff_staged(None, false, &c()).unwrap();
    assert_eq!(staged[0].stats(), (1, 1));
    let unstaged = r.diff_worktree(None, false, &c()).unwrap();
    assert_eq!(unstaged[0].stats(), (1, 1));
    // commit, amend
    r.commit("feat: first", &CommitOptions::default(), &c()).unwrap();
    r.stage_all(&c()).unwrap();
    r.commit(
        "feat: first and last",
        &CommitOptions {
            amend: true,
            ..Default::default()
        },
        &c(),
    )
    .unwrap();
    assert_eq!(r.last_commit_message(&c()).unwrap(), "feat: first and last");
    assert_eq!(r.log(&LogQuery::page(0, 10), &c()).unwrap().len(), 2);
    // branch + merge
    r.create_branch("feature/x", None, true, &c()).unwrap();
    t.write("f.txt", "feature\n");
    r.stage(&["f.txt"], &c()).unwrap();
    r.commit("feature", &CommitOptions::default(), &c()).unwrap();
    r.checkout("main", &c()).unwrap();
    r.merge("feature/x", MergeMode::NoFastForward, &c()).unwrap();
    let head = r.log(&LogQuery::page(0, 1), &c()).unwrap();
    assert_eq!(head[0].parents.len(), 2);
    // stash & pop
    t.write("f.txt", "dirty\n");
    r.stash_push(Some("wip"), true, &[], &c()).unwrap();
    assert!(!r.status(&c()).unwrap().is_dirty());
    assert_eq!(r.stashes(&c()).unwrap().len(), 1);
    r.stash_apply(0, true, &c()).unwrap();
    assert_eq!(t.read("f.txt"), "dirty\n");
    // tags & branches
    r.create_tag("v1.0", "HEAD", Some("release"), &c()).unwrap();
    assert!(r.tags(&c()).unwrap()[0].annotated);
    r.delete_branch("feature/x", false, &c()).unwrap();
    // blame & history & details
    let blame = r.blame("f.txt", Some("HEAD"), &c()).unwrap();
    assert_eq!(blame[0].content, "feature");
    assert_eq!(r.file_history("f.txt", 10, &c()).unwrap().len(), 1);
    let d = r.commit_details("HEAD", &c()).unwrap();
    assert_eq!(d.parents.len(), 2);
    assert!(d.contained_in.iter().any(|b| b == "main"));
    assert!(r.fsck(&c()).is_ok());
}

#[test]
fn error_handling() {
    let mut t = TestRepo::new();
    t.commit_file("a", "a", "init");
    let r = repo(t.path());
    // empty commit
    let e = r.commit("nothing", &CommitOptions::default(), &c()).unwrap_err();
    assert_eq!(e.kind(), Some(FailureKind::NothingToCommit), "{e}");
    assert!(matches!(
        r.commit("  ", &CommitOptions::default(), &c()),
        Err(GitError::InvalidArgument(_))
    ));
    // pre-existing index.lock
    let lock = t.path().join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    t.write("a", "b");
    let e = r.stage(&["a"], &c()).unwrap_err();
    assert_eq!(e.kind(), Some(FailureKind::IndexLocked), "{e}");
    std::fs::remove_file(&lock).unwrap();
    r.stage(&["a"], &c()).unwrap();
    // failing hook
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let hook = t.path().join(".git/hooks/pre-commit");
        std::fs::write(&hook, "#!/bin/sh\necho 'pre-commit: lint failed' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = r.commit("x", &CommitOptions::default(), &c()).unwrap_err();
        assert!(e.to_string().contains("lint failed"), "{e}");
        std::fs::remove_file(hook).unwrap();
    }
    // binary file + unicode path
    t.write_bytes("bin ü.dat", &[0, 1, 2, 255, 0]);
    r.stage(&["bin ü.dat"], &c()).unwrap();
    let staged = r.diff_staged(None, false, &c()).unwrap();
    assert!(
        staged.iter().any(|f| f.binary && f.new_path == "bin ü.dat"),
        "{staged:?}"
    );
    // option injection is impossible
    assert!(matches!(
        r.checkout("--orphan=x", &c()),
        Err(GitError::InvalidArgument(_))
    ));
    assert!(matches!(
        r.create_branch("-D", None, false, &c()),
        Err(GitError::InvalidArgument(_))
    ));
    r.stage(&["--help"], &c()).unwrap_err();
}

#[test]
fn remote_cycle_with_bare_repo() {
    let mut t = TestRepo::new();
    t.commit_file("a", "1\n", "init");
    let bare = t.add_bare_remote();
    let r = repo(t.path());
    let mut other = TestRepo::clone_from(bare.path());
    other.commit_file("b", "b", "remote");
    other.git(&["push", "-q"]);
    // fetch + ff-only pull
    r.fetch(None, true, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().behind, 1);
    r.pull(PullStrategy::FastForwardOnly, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().behind, 0);
    // non-fast-forward rejection
    other.commit_file("c", "c", "remote 2");
    other.git(&["push", "-q"]);
    t.commit_file("d", "d", "local");
    let e = r.push(&PushOptions::default(), &c()).unwrap_err();
    assert_eq!(e.kind(), Some(FailureKind::NonFastForward), "{e}");
    // lease rejection: we expect the remote at an old oid
    let stale = t.git(&["rev-parse", "origin/main~0"]).trim().to_owned();
    let e = r
        .push(
            &PushOptions {
                remote: Some("origin".into()),
                branch: Some("main".into()),
                force_with_lease: true,
                expected_remote_oid: Some(stale),
                ..Default::default()
            },
            &c(),
        )
        .unwrap_err();
    assert_eq!(e.kind(), Some(FailureKind::StaleLease), "{e}");
    // pull --rebase resolves divergence
    r.pull(PullStrategy::Rebase, &c()).unwrap();
    r.push(&PushOptions::default(), &c()).unwrap();
    let st = r.status(&c()).unwrap();
    assert_eq!((st.ahead, st.behind), (0, 0));
    // real conflict through merge pull
    other.git(&["pull", "-q", "--rebase"]);
    other.commit_file("a", "theirs\n", "theirs");
    other.git(&["push", "-q"]);
    t.commit_file("a", "ours\n", "ours");
    let e = r.pull(PullStrategy::Merge, &c()).unwrap_err();
    assert_eq!(e.kind(), Some(FailureKind::Conflict), "{e}");
    let st = r.status(&c()).unwrap();
    assert_eq!(st.operation, Some(InProgressOp::Merge));
    let [_, ours, theirs] = r.conflict_versions("a", &c()).unwrap();
    assert_eq!(
        (ours.as_deref(), theirs.as_deref()),
        (Some("ours\n"), Some("theirs\n"))
    );
    r.checkout_side("a", ConflictSide::Theirs, &c()).unwrap();
    r.sequencer(InProgressOp::Merge, SequencerAction::Continue, &c())
        .unwrap();
    assert_eq!(t.read("a"), "theirs\n");
    assert!(r.status(&c()).unwrap().operation.is_none());
    // remotes management
    r.remote_add("backup", bare.path().to_str().unwrap(), &c())
        .unwrap();
    r.remote_rename("backup", "mirror", &c()).unwrap();
    assert_eq!(r.remotes(&c()).unwrap().len(), 2);
    r.remote_remove("mirror", &c()).unwrap();
    // clone
    let dest = test_fixtures::plain_dir();
    let cloned = Repo::clone_repo(
        &r.git,
        bare.path().to_str().unwrap(),
        &dest.path().join("c"),
        &Default::default(),
        &c(),
    )
    .unwrap();
    assert!(cloned.head_oid(&c()).unwrap().is_some());
    assert!(r.fsck(&c()).is_ok());
}

#[test]
fn interactive_rebase_and_bisect() {
    let mut t = TestRepo::new();
    let base = t.commit_file("f", "0\n", "base");
    t.commit_file("f", "1\n", "one");
    t.commit_file("g", "x\n", "two");
    t.commit_file("f", "3\n", "three");
    let r = repo(t.path());
    let mut plan = r.rebase_plan(&base, &c()).unwrap();
    assert_eq!(plan.len(), 3);
    plan[1].action = RebaseAction::Drop;
    plan[2].action = RebaseAction::Fixup;
    plan.swap(0, 1);
    r.rebase_interactive(&base, &plan, &c()).unwrap();
    let log = r.log(&LogQuery::page(0, 10), &c()).unwrap();
    assert_eq!(
        log.iter().map(|c| c.summary.as_str()).collect::<Vec<_>>(),
        vec!["one", "base"]
    );
    assert_eq!(t.read("f"), "3\n");
    assert!(!t.path().join("g").exists());
    assert!(r.fsck(&c()).is_ok());

    // bisect over a synthetic history: commit 6 introduces "bad"
    let mut b = TestRepo::new();
    let good = b.commit_file("v", "ok\n", "c0");
    for i in 1..10 {
        b.commit_file("v", if i >= 6 { "bad\n" } else { "ok\n" }, &format!("c{i}"));
    }
    let r = repo(b.path());
    r.bisect_start("HEAD", &good, &c()).unwrap();
    assert_eq!(r.status(&c()).unwrap().operation, Some(InProgressOp::Bisect));
    let mut found = String::new();
    for _ in 0..10 {
        let mark = if b.read("v") == "bad\n" {
            BisectMark::Bad
        } else {
            BisectMark::Good
        };
        let out = r.bisect_mark(mark, &c()).unwrap().stdout_str();
        if let Some(oid) = git_core::repo::parse_bisect_result(&out) {
            found = b.git(&["log", "-1", "--format=%s", &oid]);
            break;
        }
    }
    assert!(found.contains("c6"), "{found}");
    assert!(!r.bisect_refs(&c()).unwrap().is_empty());
    r.bisect_reset(&c()).unwrap();
    assert!(r.status(&c()).unwrap().operation.is_none());
}

#[test]
fn worktree_and_submodule_operations() {
    let mut t = TestRepo::new();
    t.commit_file("a", "a", "init");
    let r = repo(t.path());
    let d = test_fixtures::plain_dir();
    let wt = d.path().join("wt");
    r.worktree_add(&wt, None, Some("wt-b"), &c()).unwrap();
    assert_eq!(r.worktrees(&c()).unwrap().len(), 2);
    r.worktree_remove(&wt, false, &c()).unwrap();
    r.worktree_prune(&c()).unwrap();
    assert_eq!(r.worktrees(&c()).unwrap().len(), 1);

    let b = build(Scenario::WithSubmodule);
    let fresh = TestRepo::clone_from(b.repo.path());
    let r = repo(fresh.path());
    assert_eq!(
        r.submodules(&c()).unwrap()[0].state,
        SubmoduleState::NotInitialized
    );
    r.submodule_update(true, &c()).unwrap();
    assert_eq!(r.submodules(&c()).unwrap()[0].state, SubmoduleState::UpToDate);
    r.submodule_sync(&c()).unwrap();
}

#[test]
fn risky_config_is_reported() {
    let mut t = TestRepo::new();
    t.commit_file("a", "a", "init");
    t.git(&["config", "core.fsmonitor", "evil-script"]);
    t.git(&["config", "core.sshCommand", "ssh -i x"]);
    let r = repo(t.path());
    let risky = r.risky_local_config(&c()).unwrap();
    assert!(risky.iter().any(|(k, _)| k == "core.fsmonitor"));
    assert!(risky.iter().any(|(k, _)| k == "core.sshcommand"));
    // background reads disable fsmonitor: status works even though "evil-script" is missing
    assert!(r.status(&c()).is_ok());
}
