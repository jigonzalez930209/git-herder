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
