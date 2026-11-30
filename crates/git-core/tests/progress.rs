//! Phase 6: network-style commands expose live progress through their cancel token.
use git_core::{CancelToken, Git, GitCommand};
use test_fixtures::{TestRepo, hermetic_env};

fn source() -> TestRepo {
    let r = TestRepo::new();
    r.fast_history(3_000, 50);
    r
}

#[test]
fn clone_reports_progress() {
    hermetic_env();
    let src = source();
    let dst = tempfile::tempdir().unwrap();
    let git = Git::discover().unwrap();
    let token = CancelToken::new();
    let url = format!("file://{}", src.path().display());
    let cmd = GitCommand::network(dst.path()).args(["clone", "--progress", "--no-local", &url, "copy"]);
    let out = git.run(&cmd, &token).unwrap();
    assert_eq!(out.code, 0, "{}", out.stderr);
    let p = token.progress().expect("progress line captured");
    assert!(
        p.contains('%') || p.contains("done"),
        "unexpected progress line: {p}"
    );
}
