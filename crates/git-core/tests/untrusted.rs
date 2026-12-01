//! Security: a repository's own config must not run programs until it is trusted.
//! Reproduces the attack with harmless commands that only create marker files.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use git_core::repo::CommitOptions;
use git_core::repo::trust::UntrustedPolicy;
use git_core::*;
use test_fixtures::{TestRepo, hermetic_env};

fn c() -> CancelToken {
    CancelToken::new()
}

/// A repository whose `.git/config` runs a program from every hook Git offers: filter
/// process/clean, textconv, fsmonitor and a pre-commit hook.
fn booby_trapped(markers: &Path) -> TestRepo {
    let mut r = TestRepo::new();
    r.write(".gitattributes", "*.txt filter=evil diff=evil\n");
    r.commit_file("a.txt", "a\n", "init");
    let m = |name: &str| markers.join(name).display().to_string();
    r.git(&[
        "config",
        "filter.evil.clean",
        &format!("sh -c 'touch {}; cat'", m("clean")),
    ]);
    r.git(&[
        "config",
        "filter.evil.process",
        &format!("sh -c 'touch {}; exit 1'", m("process")),
    ]);
    r.git(&[
        "config",
        "diff.evil.textconv",
        &format!("sh -c 'touch {}; cat \"$0\"'", m("textconv")),
    ]);
    r.git(&[
        "config",
        "core.fsmonitor",
        &format!("sh -c 'touch {}'", m("fsmonitor")),
    ]);
    let hook = r.path().join(".git/hooks/pre-commit");
    std::fs::write(&hook, format!("#!/bin/sh\ntouch {}\n", m("hook"))).unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // Modified, with an old mtime so Git must re-read (and filter) the content.
    r.write("a.txt", "changed\n");
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(946_684_800);
    std::fs::File::options()
        .write(true)
        .open(r.path().join("a.txt"))
        .unwrap()
        .set_modified(old)
        .unwrap();
    r
}

fn fired(markers: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(markers)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

/// Status, diff, blame, log -p and a commit: what the app runs on an opened repository.
fn exercise(repo: &Repo) {
    let _ = repo.status(&c());
    let _ = repo.diff_worktree(None, false, &c());
    let _ = repo.blame("a.txt", None, &c());
    let _ = repo.diff_commit("HEAD", &c());
    let _ = repo.stage(&["a.txt"], &c());
    let _ = repo.commit("msg", &CommitOptions::default(), &c());
}

fn no_hooks_dir() -> PathBuf {
    let d = tempfile::tempdir().unwrap().keep();
    d.join("no-hooks")
}

#[test]
fn untrusted_repository_runs_nothing() {
    hermetic_env();
    let markers = tempfile::tempdir().unwrap();
    let r = booby_trapped(markers.path());
    let repo = Repo::new(Git::discover().unwrap(), r.path()).untrusted(UntrustedPolicy {
        hooks_dir: no_hooks_dir(),
    });
    exercise(&repo);
    assert_eq!(
        fired(markers.path()),
        Vec::<String>::new(),
        "untrusted config ran programs"
    );
    // The operations themselves still work: the change was committed.
    assert_eq!(repo.status(&c()).unwrap().entries.len(), 0);
}

#[test]
fn trusted_repository_keeps_its_configuration() {
    hermetic_env();
    let markers = tempfile::tempdir().unwrap();
    let r = booby_trapped(markers.path());
    let repo = Repo::new(Git::discover().unwrap(), r.path());
    exercise(&repo);
    let f = fired(markers.path());
    assert!(
        f.contains(&"fsmonitor".to_owned()) && f.contains(&"hook".to_owned()),
        "{f:?}"
    );
}
