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

#[test]
fn safe_repo_path_rejects_traversal_and_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("secret.txt"), "top-secret").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("linkdir")).unwrap();
    std::os::unix::fs::symlink(outside.path().join("secret.txt"), dir.path().join("linkfile")).unwrap();

    assert!(safe_repo_path(dir.path(), "").is_err());
    assert!(safe_repo_path(dir.path(), "../escape").is_err());
    assert!(safe_repo_path(dir.path(), "/etc/passwd").is_err());
    assert!(safe_repo_path(dir.path(), "a\0b").is_err());
    assert!(safe_repo_path(dir.path(), "linkdir/secret.txt").is_err());
    assert!(safe_repo_path(dir.path(), "linkfile").is_err());
    assert!(safe_repo_path(dir.path(), "normal/file.txt").is_ok());
}

#[test]
fn untrusted_neutralizes_remote_vcs_commit_template_and_includes() {
    hermetic_env();
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "a\n", "init");
    let tpl = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(tpl.path(), "SECRET_TEMPLATE").unwrap();
    r.git(&["config", "commit.template", &tpl.path().display().to_string()]);
    r.git(&["config", "remote.origin.vcs", "evil"]);

    let git = Git::discover().unwrap();
    let policy = UntrustedPolicy {
        hooks_dir: no_hooks_dir(),
    };
    let repo = Repo::new(git.clone(), r.path()).untrusted(policy.clone());
    assert_eq!(repo.commit_template(&c()), None);

    let inc = r.path().join("extra.cfg");
    std::fs::write(&inc, "[core]\n\tfsmonitor = false\n").unwrap();
    r.git(&["config", "include.path", &inc.display().to_string()]);
    let first = repo::trust::untrusted_overrides(&git, r.path(), &policy, &c()).unwrap();
    assert!(
        first
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("remote.origin.vcs"))
    );

    std::fs::write(&inc, "[diff \"x\"]\n\ttextconv = evil\n").unwrap();
    let second = repo::trust::untrusted_overrides(&git, r.path(), &policy, &c()).unwrap();
    assert!(
        second
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("diff.x.textconv"))
    );
}

#[test]
fn runner_scrubs_credentials_in_error() {
    hermetic_env();
    let git = Git::discover().unwrap();
    let r = TestRepo::new();
    let err = git
        .run(
            &GitCommand::read(r.path())
                .args(["ls-remote", "https://alice:supersecret@127.0.0.1:1/org/repo.git"]),
            &c(),
        )
        .unwrap_err();
    let msg = err.to_string();
    assert!(!msg.contains("supersecret"), "leaked secret in: {msg}");
}
