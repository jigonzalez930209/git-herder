//! Unit tests of labels, commands and warnings.
use super::*;

#[test]
fn conventional() {
    assert_eq!(lint_conventional("feat(ui): add graph"), None);
    assert_eq!(lint_conventional("fix!: breaking"), None);
    assert!(lint_conventional("added stuff").is_some());
    assert!(lint_conventional("feet: x").is_some());
    assert!(lint_conventional("feat(ui: x").is_some());
    let s = "á".repeat(20);
    let oid = format!("{}01234567", "0123456789abcdef".repeat(2));
    assert_eq!((s.len(), short(&s), short(&oid)), (40, s.as_str(), "0123456"));
}

#[test]
fn warnings() {
    let d = git_core::diff::parse_diff(
        "diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1,3 @@\n+token = ghp_abcdefghijklmnopqrstuvwxyz0123\n+<<<<<<< HEAD\n+x\r\n",
    );
    let w = commit_warnings(&d, std::path::Path::new("/nonexistent"), 5);
    assert!(
        w.iter()
            .any(|x| matches!(x, CommitWarning::PossibleSecret(_, k) if k == "GitHub token"))
    );
    assert!(w.iter().any(|x| matches!(x, CommitWarning::ConflictMarkers(_))));
    assert!(w.iter().any(|x| matches!(x, CommitWarning::MixedLineEndings(_))));
    let clean =
        git_core::diff::parse_diff("diff --git a/k b/k\n--- a/k\n+++ b/k\n@@ -0,0 +1 @@\n+AKIA is a word\n");
    assert!(commit_warnings(&clean, std::path::Path::new("/x"), 5).is_empty());
}

#[test]
fn destructive_flags() {
    assert!(
        GitOp::Reset {
            rev: "HEAD".into(),
            mode: ResetMode::Hard
        }
        .is_destructive()
    );
    assert!(
        !GitOp::Reset {
            rev: "HEAD".into(),
            mode: ResetMode::Soft
        }
        .is_destructive()
    );
    assert!(
        GitOp::Push {
            remote: None,
            branch: None,
            set_upstream: false,
            force_with_lease: true,
            tags: false
        }
        .is_destructive()
    );
    assert_eq!(
        interactive_command(&GitOp::Push {
            remote: Some("origin".into()),
            branch: Some("main".into()),
            set_upstream: true,
            force_with_lease: false,
            tags: false
        }),
        "git push --set-upstream origin main"
    );
}

#[test]
fn preview_shows_the_real_command_or_none() {
    let reset = GitOp::Reset {
        rev: "v1.0.0".into(),
        mode: ResetMode::Hard,
    };
    assert_eq!(
        equivalent_command(&reset).as_deref(),
        Some("git reset --hard v1.0.0")
    );
    let merge = GitOp::Merge {
        rev: "feature/ui".into(),
        mode: MergeMode::NoFastForward,
    };
    assert_eq!(
        equivalent_command(&merge).as_deref(),
        Some("git merge --no-ff feature/ui")
    );
    assert_eq!(
        equivalent_command(&GitOp::CherryPick("abc123".into())).as_deref(),
        Some("git cherry-pick abc123")
    );
    assert_eq!(
        equivalent_command(&GitOp::Pull(PullStrategy::Rebase)).as_deref(),
        Some("git pull --rebase")
    );
    // No faithful one-liner: the preview hides the line instead of showing `git status`.
    assert_eq!(
        equivalent_command(&GitOp::MarkResolved("a".into())).as_deref(),
        Some("git add -- a")
    );
    assert_eq!(equivalent_command(&GitOp::Undo(1)), None);
}

#[test]
fn shell_quote_keeps_hostile_names_literal() {
    assert_eq!(shell_quote("main"), "main");
    assert_eq!(shell_quote("feature/ui-2"), "feature/ui-2");
    // cmd.exe takes double quotes; POSIX shells take single quotes.
    let q = |s: &str| {
        if cfg!(windows) {
            format!("\"{s}\"")
        } else {
            format!("'{s}'")
        }
    };
    assert_eq!(shell_quote("-n"), q("-n"));
    assert_eq!(shell_quote(""), q(""));
    let cmd = interactive_command(&GitOp::DeleteRemoteBranch {
        remote: "origin".into(),
        branch: "x;rm${IFS}-rf~".into(),
    });
    assert!(cmd.ends_with(&q("x;rm${IFS}-rf~")), "{cmd}");
    #[cfg(unix)]
    for hostile in [
        "a'b",
        "$(touch pwned)",
        "x;echo hi",
        "` id `",
        "tab\there",
        "ñandú dir/it's",
    ] {
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("printf %s {}", shell_quote(hostile))])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            hostile,
            "round-trip of {hostile:?}"
        );
    }
}
