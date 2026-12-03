//! Repositories that cover what a second reader can get wrong: history order (equal and
//! skewed dates, merges, octopus), decorations (annotated / light tags, remotes, detached
//! HEAD, stash), diffs (renames, modes, binary, unicode, CRLF, no newline at end) and the
//! working tree (staged, unstaged, untracked, conflicts, submodule).
use test_fixtures::{Built, Scenario, TestRepo, build};

pub struct Case {
    pub name: &'static str,
    pub repo: TestRepo,
    /// Remotes / clones the repository refers to, kept alive.
    pub _keep: Vec<tempfile::TempDir>,
}

fn case(name: &'static str, repo: TestRepo) -> Case {
    Case {
        name,
        repo,
        _keep: Vec::new(),
    }
}

fn scenario(name: &'static str, s: Scenario) -> Case {
    let Built { repo, keep } = build(s);
    Case {
        name,
        repo,
        _keep: keep,
    }
}

/// main and feature forked, both with commits, merged with a merge commit; a tag of each
/// kind; a second branch never merged.
fn merges() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("a.txt", "1\n", "base");
    r.git(&["tag", "light"]);
    r.checkout_new("feature");
    r.commit_file("f.txt", "f1\n", "f1");
    r.commit_file("f.txt", "f2\n", "f2");
    r.checkout("main");
    r.commit_file("a.txt", "2\n", "m1");
    r.git(&["tag", "-a", "v1.0", "-m", "release 1.0"]);
    r.git(&["merge", "-q", "--no-ff", "-m", "merge feature", "feature"]);
    r.checkout_new("wip");
    r.commit_file("w.txt", "w\n", "wip work");
    r.checkout("main");
    r.commit_file("a.txt", "3\n", "m2");
    r
}

/// Three branches merged at once.
fn octopus() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("base.txt", "b\n", "base");
    for b in ["x", "y", "z"] {
        r.checkout_new(b);
        r.commit_file(&format!("{b}.txt"), "1\n", b);
        r.checkout("main");
    }
    // A commit of its own, or main would only be an ancestor and not a parent.
    r.commit_file("m.txt", "m\n", "main");
    r.git(&["merge", "-q", "-m", "octopus", "x", "y", "z"]);
    r
}

/// Several commits with the same second, and a child older than its parent (skewed
/// clocks): date order must still put children first.
fn dates() -> TestRepo {
    let mut r = TestRepo::new();
    r.set_clock(1_700_000_000);
    r.commit_file("a", "1", "one");
    r.checkout_new("side");
    r.set_clock(1_700_000_000);
    r.commit_file("b", "1", "side same second");
    r.checkout("main");
    r.set_clock(1_700_000_000);
    r.commit_file("c", "1", "main same second");
    r.set_clock(1_600_000_000);
    r.commit_file("d", "1", "child older than parent");
    r.git(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);
    r
}

/// Renames, mode change, binary, unicode and spaces in paths, CRLF, no final newline,
/// deletion, empty file.
fn files() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("old name.txt", "line 1\nline 2\nline 3\nline 4\n", "add");
    r.write("script.sh", "#!/bin/sh\necho hi\n");
    r.write_bytes("image.bin", &[0, 1, 2, 3, 255, 0, 7]);
    r.write("ünïcødé/файл.txt", "текст\n");
    r.write("crlf.txt", "a\r\nb\r\n");
    r.write("gone.txt", "bye\n");
    r.write("empty.txt", "");
    r.commit_all("more files");
    r.git(&["mv", "old name.txt", "new name.txt"]);
    r.write("new name.txt", "line 1\nline 2\nline 3 changed\nline 4\n");
    r.write_bytes("image.bin", &[0, 1, 2, 9, 255, 0, 7, 8]);
    r.write("crlf.txt", "a\r\nb changed\r\n");
    r.write("ünïcødé/файл.txt", "текст 2");
    std::fs::remove_file(r.path().join("gone.txt")).unwrap();
    r.git(&["add", "-A"]);
    // After `add -A`, which would take the mode from the file system again.
    r.git(&["update-index", "--chmod=+x", "script.sh"]);
    r.commit_staged("rename, chmod, binary, unicode, crlf, delete");
    r
}

/// Work in progress of every kind at once, plus a stash.
fn worktree() -> TestRepo {
    let mut r = TestRepo::new();
    r.commit_file("tracked.txt", "1\n2\n3\n", "base");
    r.commit_file("other.txt", "o\n", "other");
    r.write("tracked.txt", "1\nstashed\n3\n");
    r.git(&["stash", "push", "-q", "-m", "saved work"]);
    r.write("tracked.txt", "1\nstaged\n3\n");
    r.git(&["add", "tracked.txt"]);
    r.write("tracked.txt", "1\nstaged\n3\nunstaged\n");
    r.write("other.txt", "o changed\n");
    r.write("new dir/untracked.txt", "u\n");
    r.write(".gitignore", "*.log\n");
    r.write("ignored.log", "nope\n");
    r.write("staged-new.txt", "n\n");
    r.git(&["add", "staged-new.txt"]);
    r
}

pub fn all() -> Vec<Case> {
    let mut v = vec![
        case("merges", merges()),
        case("octopus", octopus()),
        case("dates", dates()),
        case("files", files()),
        case("worktree", worktree()),
    ];
    for (name, s) in [
        ("empty", Scenario::Empty),
        ("clean", Scenario::Clean),
        ("untracked", Scenario::Untracked),
        ("unstaged", Scenario::Unstaged),
        ("staged", Scenario::Staged),
        ("ahead", Scenario::Ahead),
        ("behind", Scenario::Behind),
        ("diverged", Scenario::Diverged),
        ("detached", Scenario::Detached),
        ("conflict", Scenario::Conflict),
        ("submodule", Scenario::WithSubmodule),
    ] {
        v.push(scenario(name, s));
    }
    v
}
