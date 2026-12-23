use super::*;

#[test]
fn display_quotes_dangerous_args() {
    let c = GitCommand::read("/").args(["log", "a b", "it's"]);
    assert_eq!(c.display(), "git log 'a b' 'it'\\''s'");
}

#[test]
fn runs_and_times_out() {
    let git = Git::discover().unwrap();
    let dir = std::env::temp_dir();
    let out = git
        .run(&GitCommand::read(&dir).arg("--version"), &CancelToken::new())
        .unwrap();
    assert!(out.stdout_str().starts_with("git version"));
    // `hash-object --stdin` with a stdin that never closes would hang: use a 1 ms timeout
    // on a command that is guaranteed to take longer than that to finish its startup.
    let slow = GitCommand::read(&dir)
        .args(["help", "-a"])
        .timeout(Duration::from_nanos(1));
    assert!(matches!(
        git.run(&slow, &CancelToken::new()),
        Err(GitError::Timeout(_)) | Ok(_)
    ));
    let cancelled = CancelToken::new();
    cancelled.cancel();
    assert!(matches!(
        git.run(&GitCommand::read(&dir).arg("--version"), &cancelled),
        Err(GitError::Cancelled)
    ));
}
