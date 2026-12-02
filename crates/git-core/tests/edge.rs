//! Phase 8 hardening: unusual but real repositories must load without errors.
use git_core::log::LogQuery;
use git_core::*;
use test_fixtures::{TestRepo, hermetic_env};

fn repo(path: &std::path::Path) -> Repo {
    hermetic_env();
    Repo::new(Git::discover().unwrap(), path)
}

fn c() -> CancelToken {
    CancelToken::new()
}

fn log(r: &Repo) -> Vec<Commit> {
    r.log(
        &LogQuery {
            limit: 100,
            ..Default::default()
        },
        &c(),
    )
    .unwrap()
}

fn source(n: usize) -> TestRepo {
    let mut t = TestRepo::new();
    for i in 0..n {
        t.commit_file(&format!("f{i}.txt"), &format!("{i}\n"), &format!("c{i}"));
    }
    t
}

#[test]
fn empty_repository() {
    let t = TestRepo::new();
    let r = repo(t.path());
    let st = r.status(&c()).unwrap();
    assert!(st.unborn && st.head_oid.is_none());
    assert!(log(&r).is_empty());
    assert!(r.branches(&c()).unwrap().is_empty());
}

#[test]
fn shallow_and_partial_clones() {
    let src = source(5);
    let url = format!("file://{}", src.path().display());
    for (name, extra) in [
        ("shallow", vec!["--depth", "1"]),
        ("partial", vec!["--filter=blob:none"]),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut args = vec!["clone", "-q"];
        args.extend(extra);
        args.extend([url.as_str(), name]);
        test_fixtures::git(dir.path(), &args);
        let r = repo(&dir.path().join(name));
        assert!(!r.status(&c()).unwrap().is_dirty(), "{name}");
        let commits = log(&r);
        assert_eq!(commits.len(), if name == "shallow" { 1 } else { 5 }, "{name}");
        // A shallow boundary commit lists parents that are not present: no error.
        assert!(r.commit_details(&commits[0].oid, &c()).is_ok(), "{name}");
    }
}

#[test]
fn sparse_checkout() {
    let mut t = TestRepo::new();
    t.write("keep/a.txt", "a\n").write("drop/b.txt", "b\n");
    t.commit_all("init");
    t.git(&["sparse-checkout", "set", "keep"]);
    let r = repo(t.path());
    assert!(!r.status(&c()).unwrap().is_dirty());
    assert!(!t.path().join("drop/b.txt").exists());
    assert_eq!(log(&r).len(), 1);
}

#[test]
fn special_branch_and_file_names() {
    let mut t = source(1);
    for b in [
        "feature/ñandú",
        "fix/issue#42",
        "user@host",
        "release/v1.0.0-rc.1",
        "UPPER_case",
    ] {
        validate_branch_name(b).unwrap_or_else(|e| panic!("{b}: {e}"));
        t.git(&["branch", b]);
    }
    for f in [
        "con espacios.txt",
        "ünïcödé.txt",
        "quote'name.txt",
        "-dash.txt",
        "new\u{3000}line.txt",
    ] {
        t.write(f, "x\n");
    }
    let r = repo(t.path());
    let st = r.status(&c()).unwrap();
    assert_eq!(st.untracked(), 5, "{:?}", st.entries);
    let names: Vec<String> = r.branches(&c()).unwrap().into_iter().map(|b| b.name).collect();
    assert!(names.iter().any(|n| n == "feature/ñandú") && names.iter().any(|n| n == "user@host"));
    for e in &st.entries {
        assert!(r.diff_untracked(&e.path, &c()).is_ok(), "{}", e.path);
    }
    // Injection-shaped names are rejected before reaching Git.
    assert!(validate_branch_name("-b").is_err());
    assert!(validate_ref_name("--upload-pack=x").is_err());
    let _ = &mut t;
}

#[cfg(unix)]
#[test]
fn symlinks_are_reported_not_followed() {
    let mut t = source(1);
    std::os::unix::fs::symlink("f0.txt", t.path().join("link.txt")).unwrap();
    std::os::unix::fs::symlink("/nonexistent/target", t.path().join("dangling")).unwrap();
    let r = repo(t.path());
    let st = r.status(&c()).unwrap();
    assert_eq!(st.untracked(), 2);
    t.commit_all("links");
    let diff = r.diff_commit(&r.head_oid(&c()).unwrap().unwrap(), &c()).unwrap();
    assert_eq!(diff.len(), 2);
}

#[test]
fn moved_or_deleted_repository_fails_cleanly() {
    let t = source(1);
    let r = repo(t.path());
    let gone = t.path().to_path_buf();
    drop(t);
    assert!(!gone.exists());
    assert!(
        r.status(&c()).is_err(),
        "status of a deleted repository is an error, not a panic"
    );
}

#[test]
fn paths_longer_than_260_characters() {
    let t = source(1);
    // ~330 characters below the repository root.
    let deep: String = (0..11)
        .map(|i| format!("directory-level-{i:02}-xxxxxxxxx/"))
        .collect();
    let rel = format!("{deep}a-file-with-a-rather-long-name.txt");
    assert!(rel.len() > 300, "{}", rel.len());
    t.write(&rel, "deep\n");
    let r = repo(t.path());
    let st = r.status(&c()).unwrap();
    assert_eq!(st.untracked(), 1, "{:?}", st.entries);
    r.stage(&[rel.as_str()], &c()).unwrap();
    r.commit("deep file", &git_core::repo::CommitOptions::default(), &c())
        .unwrap();
    assert!(r.status(&c()).unwrap().entries.is_empty());
    t.write(&rel, "deeper\n");
    let d = r.diff_worktree(Some(&rel), false, &c()).unwrap();
    assert_eq!(d.len(), 1, "diff of the long path");
    assert!(r.blame(&rel, None, &c()).is_ok());
}

#[test]
fn case_only_rename_keeps_content() {
    let mut t = source(1);
    t.commit_file("Readme.md", "important\n", "readme");
    let r = repo(t.path());
    std::fs::rename(t.path().join("Readme.md"), t.path().join("README.md")).unwrap();
    let st = r.status(&c()).unwrap();
    // Case-insensitive file systems (macOS, Windows) see no change; case-sensitive ones
    // see a deletion and a new file. Both are consistent views of the same content.
    let insensitive = t.path().join("readme.md").exists();
    if insensitive {
        assert!(st.entries.is_empty(), "{:?}", st.entries);
    } else {
        assert_eq!(st.entries.len(), 2, "{:?}", st.entries);
    }
    // Recording the rename keeps the content under the new name, on every file system.
    r.rename_path("Readme.md", "README.md", &c()).unwrap();
    r.commit("rename", &git_core::repo::CommitOptions::default(), &c())
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(t.path().join("README.md")).unwrap(),
        "important\n"
    );
    let files = t.git(&["ls-files"]);
    assert!(files.lines().any(|l| l == "README.md"), "{files}");
    assert!(!files.lines().any(|l| l == "Readme.md"), "{files}");
}

#[test]
fn case_only_rename_from_the_app() {
    let mut t = source(1);
    t.commit_file("Notes.txt", "keep me\n", "notes");
    let r = repo(t.path());
    // Not renamed on disk yet: the app renames it and records it.
    r.rename_path("Notes.txt", "NOTES.txt", &c()).unwrap();
    r.commit("rename", &git_core::repo::CommitOptions::default(), &c())
        .unwrap();
    let names: Vec<String> = std::fs::read_dir(t.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains(&"NOTES.txt".to_owned()), "{names:?}");
    assert_eq!(
        std::fs::read_to_string(t.path().join("NOTES.txt")).unwrap(),
        "keep me\n"
    );
    let files = t.git(&["ls-files"]);
    assert!(
        files.lines().any(|l| l == "NOTES.txt") && !files.lines().any(|l| l == "Notes.txt"),
        "{files}"
    );
    assert!(r.status(&c()).unwrap().entries.is_empty());
}

#[test]
fn reflog_marks_commits_no_ref_reaches_and_ls_tree_browses_a_commit() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("src/a.rs", "a\n", "keep");
    let kept = r.head();
    r.commit_file("src/b.rs", "b\n", "lost work");
    let lost = r.head();
    r.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let repo = repo(r.path());
    let c = CancelToken::new();
    let log = repo.head_reflog(20, &c).unwrap();
    let e = log
        .iter()
        .find(|e| e.oid == lost)
        .expect("the reset-away commit is in the reflog");
    assert!(e.lost, "no ref reaches it");
    assert!(log.iter().filter(|e| e.oid == kept).all(|e| !e.lost));
    assert!(log[0].message.starts_with("reset:"));
    // Its tree is still browsable.
    let root = repo.ls_tree(&lost, "", &c).unwrap();
    assert_eq!(root.len(), 1);
    assert_eq!(
        (root[0].name.as_str(), root[0].kind),
        ("src", git_core::repo::TreeKind::Dir)
    );
    let src = repo.ls_tree(&lost, "src", &c).unwrap();
    let names: Vec<&str> = src.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["a.rs", "b.rs"]);
    assert!(repo.ls_tree(&lost, "../x", &c).is_err());
}
