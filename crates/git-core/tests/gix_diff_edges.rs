//! Corners of the diff readers, each against Git: attributes (`-diff`, `binary`, a
//! driver, `filter`, `text=auto` with and without CR), `core.autocrlf`,
//! `core.fileMode = false`, the rename limit, `diff.algorithm`, intent-to-add /
//! skip-worktree / assume-unchanged entries, directory and glob pathspecs, root, merge
//! and shallow-boundary commits, a submodule bump, a packed repository (longer `index`
//! abbreviations). Equal to Git, or refused where noted — never different.
#[allow(dead_code)]
mod equivalence;

use git_core::gixr::GixRepo;
use git_core::{CancelToken, Git, GitError, Repo, RepoRead};
use test_fixtures::{TestRepo, hermetic_env};

/// Every read equal to Git, except those in `refused` which must say NeedsGit.
fn same(name: &str, path: &std::path::Path, refused: &[&str]) {
    let rep = equivalence::compare(
        &Repo::new(Git::discover().unwrap(), path),
        &GixRepo::open(path).unwrap(),
    );
    assert!(
        rep.different.is_empty(),
        "[{name}] {}",
        equivalence::explain(&rep)
    );
    let got: Vec<&str> = rep
        .refused
        .keys()
        .map(String::as_str)
        .filter(|q| !q.is_empty())
        .collect();
    for q in &got {
        assert!(
            refused.iter().any(|r| q.starts_with(r)),
            "[{name}] unexpectedly refused {q}: {:?}",
            rep.refused[*q]
        );
    }
    for r in refused {
        assert!(
            got.iter().any(|q| q.starts_with(r)),
            "[{name}] expected {r} to be refused, got {got:?}"
        );
    }
}

fn needs_git<T: std::fmt::Debug>(r: Result<T, GitError>) {
    assert!(matches!(r, Err(GitError::NeedsGit(_))), "{r:?}");
}

#[test]
fn attributes() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write(".gitattributes", "*.nodiff -diff\n*.bin binary\n*.txtd diff\n");
    r.write("a.nodiff", "one\n")
        .write("b.bin", "two\n")
        .write("c.txtd", "x\0y\n");
    r.commit_all("attrs");
    r.write("a.nodiff", "one more\n")
        .write("b.bin", "two more\n")
        .write("c.txtd", "x\0y z\n");
    r.commit_all("change");
    r.write("a.nodiff", "staged\n");
    r.git(&["add", "a.nodiff"]);
    r.write("b.bin", "unstaged\n");
    same("attributes", r.path(), &[]);
    // A named driver (funcname patterns, textconv) is not reproduced.
    r.write(".gitattributes", "*.rs diff=rust\n");
    r.write("m.rs", "fn main() {}\n");
    r.commit_all("driver");
    r.write("m.rs", "fn main() { x }\n");
    let g = GixRepo::open(r.path()).unwrap();
    needs_git(g.diff_worktree(None, false, &CancelToken::new()));
}

#[test]
fn line_endings_and_filters() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write(".gitattributes", "* text=auto\n*.lfs filter=lfs\n");
    r.write("lf.txt", "a\nb\n").write("big.lfs", "pointer\n");
    r.commit_all("base");
    // text=auto without CR in the file: conversion changes nothing — equal.
    r.write("lf.txt", "a\nb\nc\n");
    let g = GixRepo::open(r.path()).unwrap();
    let c = CancelToken::new();
    let a = Repo::new(Git::discover().unwrap(), r.path());
    assert_eq!(
        g.diff_worktree(Some("lf.txt"), false, &c).unwrap(),
        a.diff_worktree(Some("lf.txt"), false, &c).unwrap()
    );
    // With CR, or behind a filter: refused.
    r.write("lf.txt", "a\r\nb\r\n");
    needs_git(g.diff_worktree(Some("lf.txt"), false, &c));
    r.write("big.lfs", "changed\n");
    needs_git(g.diff_worktree(Some("big.lfs"), false, &c));
    // core.autocrlf with CR: refused; without the attribute file and CR: equal.
    r.write(".gitattributes", "");
    r.write("lf.txt", "a\nb\n");
    r.write("big.lfs", "pointer\n");
    r.git(&["config", "core.autocrlf", "true"]);
    r.write("crlf.txt", "x\r\n");
    needs_git(g.diff_untracked("crlf.txt", &c));
    r.git(&["config", "core.autocrlf", "false"]);
    assert_eq!(
        g.diff_untracked("crlf.txt", &c).unwrap(),
        a.diff_untracked("crlf.txt", &c).unwrap()
    );
}

#[test]
fn index_flags_modes_and_pathspecs() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.write("dir/a.txt", "a\n")
        .write("dir/b.txt", "b\n")
        .write("skip.txt", "s\n")
        .write("assume.txt", "u\n")
        .write("x.sh", "x\n");
    r.commit_all("base");
    r.git(&["update-index", "--skip-worktree", "skip.txt"]);
    r.git(&["update-index", "--assume-unchanged", "assume.txt"]);
    r.write("skip.txt", "changed\n")
        .write("assume.txt", "changed\n")
        .write("dir/a.txt", "a2\n");
    r.write("ita.txt", "new\n");
    r.git(&["add", "-N", "ita.txt"]);
    std::fs::remove_file(r.path().join("dir/b.txt")).unwrap();
    same("flags", r.path(), &[]);
    let (g, c) = (GixRepo::open(r.path()).unwrap(), CancelToken::new());
    let a = Repo::new(Git::discover().unwrap(), r.path());
    for spec in ["dir", "dir/", "dir/a.txt", "nothing"] {
        assert_eq!(
            g.diff_worktree(Some(spec), false, &c).unwrap(),
            a.diff_worktree(Some(spec), false, &c).unwrap(),
            "{spec}"
        );
    }
    needs_git(g.diff_worktree(Some("dir/*.txt"), false, &c));
    // core.fileMode = false: an exec bit flip is not a change.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(r.path().join("x.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        same("filemode", r.path(), &[]);
        r.git(&["config", "core.fileMode", "false"]);
        same("no-filemode", r.path(), &[]);
    }
    // File replaced by a directory in the work tree.
    std::fs::remove_file(r.path().join("x.sh")).unwrap();
    std::fs::create_dir(r.path().join("x.sh")).unwrap();
    std::fs::write(r.path().join("x.sh/inner"), "i\n").unwrap();
    same("file-to-dir", r.path(), &[]);
}

#[test]
fn rename_limit_and_settings() {
    hermetic_env();
    let mut r = TestRepo::new();
    for i in 0..12 {
        r.write(
            &format!("f{i}.txt"),
            &format!("content number {i}\nshared line\nmore {i}\n"),
        );
    }
    r.commit_all("base");
    for i in 0..12 {
        let from = format!("f{i}.txt");
        let data = std::fs::read_to_string(r.path().join(&from)).unwrap() + "edit\n";
        std::fs::remove_file(r.path().join(&from)).unwrap();
        r.write(&format!("renamed/g{i}.txt"), &data);
    }
    r.commit_all("renames");
    same("renames", r.path(), &[]);
    r.git(&["config", "diff.renameLimit", "3"]);
    same("rename-limit", r.path(), &[]);
    r.git(&["config", "diff.algorithm", "histogram"]);
    let g = GixRepo::open(r.path()).unwrap();
    needs_git(g.diff_commit("HEAD", &CancelToken::new()));
}

#[test]
fn special_commits() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a", "1\n", "root");
    r.checkout_new("side");
    r.commit_file("b", "side\n", "side");
    r.checkout("main");
    r.commit_file("a", "2\n", "main");
    r.git(&["merge", "-q", "--no-ff", "-m", "merge", "side"]);
    // A submodule bump.
    let sub = TestRepo::new();
    let mut s = sub;
    s.commit_file("s", "1\n", "s1");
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
    r.commit_all("add sub");
    s.commit_file("s", "2\n", "s2");
    r.git(&["-C", "sub", "-c", "protocol.file.allow=always", "pull", "-q"]);
    r.git(&["add", "sub"]);
    r.commit_all("bump sub");
    same("special", r.path(), &[]);
    // Shallow clone: the boundary commit is diffed against nothing.
    let d = tempfile::tempdir().unwrap();
    test_fixtures::git(
        d.path(),
        &[
            "clone",
            "-q",
            "--depth",
            "2",
            &format!("file://{}", r.path().display()),
            "s",
        ],
    );
    same("shallow", &d.path().join("s"), &[]);
}

#[test]
fn packed_repository_abbreviations() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.fast_history(9_000, 0);
    r.git(&["gc", "-q"]);
    r.commit_file("f0.txt", "changed\n", "after gc");
    let (g, c) = (GixRepo::open(r.path()).unwrap(), CancelToken::new());
    let a = Repo::new(Git::discover().unwrap(), r.path());
    let d = a.diff_commit("HEAD", &c).unwrap();
    assert!(
        d[0].header
            .iter()
            .any(|h| h.starts_with("index ") && h.split("..").next().unwrap().len() > "index ".len() + 7),
        "{:?}",
        d[0].header
    );
    assert_eq!(g.diff_commit("HEAD", &c).unwrap(), d);
    assert_eq!(
        g.diff_commit("HEAD~5", &c).unwrap(),
        a.diff_commit("HEAD~5", &c).unwrap()
    );
}

#[test]
fn core_symlinks_false_without_symlinks() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "one\n", "init");
    r.git(&["config", "core.symlinks", "false"]);
    r.write("a.txt", "two\n");
    r.write("new.txt", "three\n");
    same("core.symlinks=false", r.path(), &[]);
}
