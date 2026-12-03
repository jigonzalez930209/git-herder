//! The status reader against `git status --porcelain=v2`, corner by corner: ignore
//! rules, nested repositories, empty and untracked directories, dirty submodules (and
//! their work tree diff), every unmerged stage mask, renames in the index (and with
//! renames off), unborn and detached HEAD, gone upstreams, operations in progress,
//! same-size edits racing the index, type changes. Equal to Git, or refused where noted.
#[allow(dead_code)]
mod equivalence;

use git_core::gixr::GixRepo;
use git_core::{CancelToken, Git, GitError, Repo, RepoRead};
use test_fixtures::{TestRepo, hermetic_env};

fn same(name: &str, path: &std::path::Path) {
    let rep = equivalence::compare(
        &Repo::new(Git::discover().unwrap(), path),
        &GixRepo::open(path).unwrap(),
    );
    assert!(
        rep.different.is_empty(),
        "[{name}] {}",
        equivalence::explain(&rep)
    );
    assert!(rep.refused.is_empty(), "[{name}] refused {:?}", rep.refused);
}

fn status_same(name: &str, path: &std::path::Path) {
    let c = CancelToken::new();
    let a = Repo::new(Git::discover().unwrap(), path).status(&c).unwrap();
    let b = GixRepo::open(path).unwrap().status(&c).unwrap();
    assert_eq!(a, b, "[{name}]");
}

#[test]
fn ignore_rules_and_untracked_shapes() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write(".gitignore", "*.log\n/build/\n!keep.log\nsub/**/tmp\n");
    r.write("a.txt", "a\n");
    r.commit_all("base");
    r.write("x.log", "")
        .write("keep.log", "")
        .write("build/out.o", "")
        .write("sub/d/tmp", "")
        .write("sub/d/real", "");
    r.write("deep/er/new.txt", "n\n").write("sp ace/ünï.txt", "u\n");
    std::fs::create_dir_all(r.path().join("empty/inner")).unwrap();
    std::fs::write(r.path().join(".git/info/exclude"), "excluded.txt\n").unwrap();
    r.write("excluded.txt", "e\n");
    // A nested repository: shown as `nested/`, not its files.
    test_fixtures::git(r.path(), &["init", "-q", "nested"]);
    std::fs::write(r.path().join("nested/f"), "f\n").unwrap();
    same("ignore", r.path());
    // core.excludesFile.
    let global = r.path().join("../global-ignore");
    std::fs::write(&global, "deep/\n").unwrap();
    r.git(&["config", "core.excludesFile", global.to_str().unwrap()]);
    same("excludesFile", r.path());
    // A tracked file that matches an ignore rule is still tracked.
    r.git(&["add", "-f", "x.log"]);
    r.write("x.log", "changed\n");
    same("tracked-ignored", r.path());
}

#[test]
fn renames_types_and_racy_edits() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write("a.txt", "one\ntwo\nthree\nfour\n")
        .write("b.txt", "bbbb\n")
        .write("l", "x\n")
        .write("d/f", "f\n");
    r.commit_all("base");
    r.git(&["mv", "a.txt", "moved.txt"]);
    r.write("moved.txt", "one\ntwo\nthree\nfour\nfive\n");
    // Same size, same second as the index: Git looks at the content.
    r.write("b.txt", "cccc\n");
    std::fs::remove_file(r.path().join("l")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("target", r.path().join("l")).unwrap();
    std::fs::remove_file(r.path().join("d/f")).unwrap();
    r.write("new.txt", "new\n");
    r.git(&["add", "new.txt"]);
    r.write("new.txt", "newer\n");
    r.write("ita.txt", "i\n");
    r.git(&["add", "-N", "ita.txt"]);
    same("renames", r.path());
    r.git(&["config", "status.renames", "false"]);
    same("renames-off", r.path());
    r.git(&["config", "status.renames", "copies"]);
    let g = GixRepo::open(r.path()).unwrap();
    assert!(matches!(
        g.status(&CancelToken::new()),
        Err(GitError::NeedsGit(_))
    ));
    r.git(&["config", "--unset", "status.renames"]);
    // Index written later than the edits: stat data trusted.
    let _ = std::process::Command::new("git")
        .current_dir(r.path())
        .args(["update-index", "-q", "--refresh"])
        .output();
    r.write("b.txt", "dddd\n");
    status_same("refreshed", r.path());
}

#[test]
fn every_unmerged_shape() {
    hermetic_env();
    let mut r = TestRepo::new();
    for f in ["uu", "ud", "du", "dd1"] {
        r.write(f, "base\n");
    }
    r.commit_all("base");
    r.checkout_new("theirs");
    r.write("uu", "theirs\n")
        .write("du", "theirs\n")
        .write("aa", "theirs\n")
        .write("ua", "theirs\n");
    std::fs::remove_file(r.path().join("ud")).unwrap();
    r.git(&["mv", "dd1", "dd-theirs"]);
    r.commit_all("theirs");
    r.checkout("main");
    r.write("uu", "ours\n")
        .write("ud", "ours\n")
        .write("aa", "ours\n")
        .write("au", "ours\n");
    std::fs::remove_file(r.path().join("du")).unwrap();
    r.git(&["mv", "dd1", "dd-ours"]);
    r.commit_all("ours");
    let _ = std::process::Command::new("git")
        .current_dir(r.path())
        .args(["merge", "-q", "theirs"])
        .output();
    same("merge", r.path());
    // A rebase stopped on the conflict.
    r.git(&["merge", "--abort"]);
    let _ = std::process::Command::new("git")
        .current_dir(r.path())
        .args(["rebase", "-q", "theirs"])
        .output();
    same("rebase", r.path());
}

#[test]
fn heads_and_upstreams() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write("a", "a\n");
    r.git(&["add", "a"]);
    same("unborn", r.path());
    r.git(&["config", "branch.main.remote", "origin"]);
    r.git(&["config", "branch.main.merge", "refs/heads/main"]);
    r.git(&["config", "remote.origin.url", "/nowhere"]);
    r.git(&[
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/remotes/origin/*",
    ]);
    same("unborn-upstream", r.path());
    r.commit_all("one");
    same("gone-upstream", r.path());
    r.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    r.commit_file("b", "b\n", "two");
    same("ahead", r.path());
    r.git(&["checkout", "-q", "--detach", "HEAD~1"]);
    same("detached", r.path());
    r.git(&["stash", "-q", "-u"]);
    r.write("c", "c\n");
    same("stash", r.path());
}

#[test]
fn dirty_submodules() {
    hermetic_env();
    let mut s = TestRepo::new();
    s.commit_file("s", "1\n", "s1");
    let mut r = TestRepo::new();
    r.commit_file("a", "a\n", "root");
    let url = format!("file://{}", s.path().display());
    r.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &url,
        "sub",
    ]);
    r.git(&[
        "-c",
        "protocol.file.allow=always",
        "submodule",
        "add",
        "-q",
        &url,
        "sub2",
    ]);
    r.commit_all("subs");
    same("clean", r.path());
    std::fs::write(r.path().join("sub/untracked"), "u\n").unwrap();
    same("untracked-in-sub", r.path());
    std::fs::write(r.path().join("sub2/s"), "changed\n").unwrap();
    same("modified-in-sub", r.path());
    test_fixtures::git(&r.path().join("sub2"), &["commit", "-q", "-am", "new"]);
    same("new-commits", r.path());
    std::fs::write(r.path().join("sub2/u"), "u\n").unwrap();
    same("new-commits-and-untracked", r.path());
    r.git(&["add", "sub2"]);
    same("staged-bump", r.path());
    std::fs::remove_dir_all(r.path().join("sub")).unwrap();
    same("removed", r.path());
    // An `ignore` setting changes what counts: refused.
    r.git(&["config", "submodule.sub2.ignore", "dirty"]);
    let g = GixRepo::open(r.path()).unwrap();
    assert!(matches!(
        g.status(&CancelToken::new()),
        Err(GitError::NeedsGit(_))
    ));
}

#[test]
fn large_tree_in_parallel() {
    hermetic_env();
    let mut r = TestRepo::new();
    for i in 0..3000 {
        r.write(&format!("d{}/f{i}.txt", i % 37), &format!("{i}\n"));
    }
    r.commit_all("many");
    same("committed", r.path());
    for i in (0..3000).step_by(211) {
        r.write(&format!("d{}/f{i}.txt", i % 37), "changed\n");
    }
    std::fs::remove_file(r.path().join("d1/f1.txt")).unwrap();
    r.write("d2/new.txt", "n\n");
    r.git(&["add", "d2/new.txt"]);
    r.write("d3/untracked.txt", "u\n");
    same("scattered", r.path());
}
