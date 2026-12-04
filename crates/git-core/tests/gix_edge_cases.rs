//! Corners where a second reader can drift from Git ("leak points"), each checked
//! against Git: replace refs (on / off), shallow clones (grafted boundary), re-encoded
//! messages, CRLF, local upstreams, pushInsteadOf, push-only remotes, unicode refs, tags on
//! blobs, multi-line stash messages, refused decoration settings, config changed after
//! the reader was opened, and many branches with upstreams.
#[allow(dead_code)]
mod equivalence;
use git_core::gixr::GixRepo;
use git_core::{CancelToken, Git, Repo, RepoRead};
use test_fixtures::{TestRepo, hermetic_env};

fn cmp(name: &str, r: &std::path::Path, out: &mut Vec<String>) {
    let git = Git::discover().unwrap();
    let a = Repo::new(git, r);
    let b = match GixRepo::open(r) {
        Ok(b) => b,
        Err(e) => {
            out.push(format!("[{name}] open: {e}"));
            return;
        }
    };
    let rep = equivalence::compare(&a, &b);
    for q in rep.different.keys() {
        let (x, y) = (equivalence::ask(&a, q), equivalence::ask(&b, q));
        let mut lines = Vec::new();
        diff(&format!("{x:?}"), &format!("{y:?}"), &mut lines);
        out.push(format!("[{name}] {q}: {}", lines.join(" | ")));
    }
    let c = CancelToken::new();
    for rev in [
        "HEAD@{0}",
        "HEAD~1^0",
        ":/second",
        "main@{u}",
        "@",
        "HEAD^{/first}",
        "main@{1}",
    ] {
        let (x, y) = (a.rev_parse(rev, &c).ok(), b.rev_parse(rev, &c).ok());
        if x != y {
            out.push(format!("[{name}] rev_parse {rev}: git {x:?} gix {y:?}"));
        }
    }
}

#[test]
fn equals_git_on_edge_cases() {
    hermetic_env();
    let mut out = Vec::new();
    // replace refs
    let mut r = TestRepo::new();
    r.commit_file("a", "1", "first");
    r.commit_file("a", "2", "second");
    r.commit_file("a", "3", "third");
    let old = r.git(&["rev-parse", "HEAD~1"]).trim().to_owned();
    let new = r
        .git(&["commit-tree", "HEAD~1^{tree}", "-m", "replacement"])
        .trim()
        .to_owned();
    r.git(&["replace", &old, &new]);
    cmp("replace", r.path(), &mut out);
    // shallow clone
    let mut src = TestRepo::new();
    for i in 0..5 {
        src.commit_file("a", &i.to_string(), &format!("c{i}"));
    }
    let d = tempfile::tempdir().unwrap();
    let url = format!("file://{}", src.path().display());
    test_fixtures::git(d.path(), &["clone", "-q", "--depth", "2", &url, "s"]);
    cmp("shallow", &d.path().join("s"), &mut out);
    src.git(&["tag", "v1"]);
    src.git(&["tag", "-a", "-m", "x", "v2", "HEAD~1"]);
    let d1 = tempfile::tempdir().unwrap();
    test_fixtures::git(
        d1.path(),
        &["clone", "-q", "--depth", "1", "--no-single-branch", &url, "s"],
    );
    test_fixtures::git(&d1.path().join("s"), &["fetch", "-q", "--depth", "2", "--tags"]);
    cmp("shallow-refs", &d1.path().join("s"), &mut out);
    let d2 = tempfile::tempdir().unwrap();
    test_fixtures::git(d2.path(), &["clone", "-q", "--depth", "1", &url, "s"]);
    test_fixtures::git(&d2.path().join("s"), &["checkout", "-q", "--detach", "HEAD"]);
    cmp("shallow-depth1-detached", &d2.path().join("s"), &mut out);
    let mut r2 = TestRepo::new();
    r2.commit_file("a", "1", "one");
    r2.commit_file("a", "2", "two");
    let target = r2.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let other = r2
        .git(&["commit-tree", "HEAD^{tree}", "-m", "other"])
        .trim()
        .to_owned();
    r2.git(&["replace", &target, &other]);
    r2.git(&["tag", "zz"]);
    r2.git(&["tag", "aa"]);
    r2.git(&["branch", "x"]);
    r2.git(&["update-ref", "refs/remotes/o/m", "HEAD"]);
    cmp("replace-refs", r2.path(), &mut out);
    r2.git(&["config", "core.useReplaceRefs", "false"]);
    cmp("replace-off", r2.path(), &mut out);
    // encoding, CRLF, odd names, local upstream, pushInsteadOf, multiline stash, unicode refs, blob tag
    let mut r = TestRepo::new();
    r.git(&["config", "i18n.commitEncoding", "ISO-8859-1"]);
    r.write_bytes("m", b"x");
    r.git(&["add", "m"]);
    std::fs::write(r.path().join("msg"), b"caf\xe9 first\r\nmore\r\n\r\nbody\r\n").unwrap();
    r.git(&["commit", "-q", "-F", "msg"]);
    r.git(&["config", "--unset", "i18n.commitEncoding"]);
    r.git(&[
        "-c",
        "user.name=  Spaced   Name ",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "second",
    ]);
    r.git(&["branch", "ñandú"]);
    r.git(&["branch", "--track", "local-up", "main"]);
    r.commit_file("z", "1", "ahead");
    r.git(&["remote", "add", "o", "gh:x/y"]);
    r.git(&["config", "url.ssh://git@github.com/.pushInsteadOf", "gh:"]);
    r.git(&["config", "url.https://github.com/.insteadOf", "gh:"]);
    let blob = r.git(&["hash-object", "-w", "msg"]).trim().to_owned();
    r.git(&["tag", "blobtag", &blob]);
    r.git(&["tag", "-a", "-m", "", "emptymsg"]);
    r.write("z", "2");
    r.git(&["stash", "push", "-q", "-m", "line1\nline2"]);
    r.git(&["config", "log.showSignature", "true"]);
    r.git(&["config", "core.commitGraph", "false"]);
    cmp("misc", r.path(), &mut out);
    // remote only in legacy .git/remotes, and remote with pushurl only
    std::fs::create_dir_all(r.path().join(".git/remotes")).unwrap();
    std::fs::write(
        r.path().join(".git/remotes/legacy"),
        "URL: https://ex.com/l.git\n",
    )
    .unwrap();
    r.git(&["config", "remote.ponly.pushurl", "https://ex.com/p.git"]);
    cmp("remotes", r.path(), &mut out);
    r.git(&["config", "log.excludeDecoration", "refs/tags/*"]);
    let refused = GixRepo::open(r.path())
        .unwrap()
        .log(&git_core::log::LogQuery::page(0, 0), &CancelToken::new());
    assert!(
        matches!(refused, Err(git_core::GitError::NeedsGit(_))),
        "{refused:?}"
    );
    assert!(out.is_empty(), "{}", out.join("\n\n"));
}

fn diff(x: &str, y: &str, out: &mut Vec<String>) {
    let (a, b): (Vec<&str>, Vec<&str>) = (x.split(", ").collect(), y.split(", ").collect());
    let d = similar::TextDiff::from_slices(&a, &b);
    for c in d.iter_all_changes() {
        if c.tag() != similar::ChangeTag::Equal && out.len() < 6 {
            out.push(format!(
                "{}{}",
                c.tag(),
                c.value().chars().take(140).collect::<String>()
            ));
        }
    }
}

#[test]
fn many_branches_with_upstreams_and_config_changed_after_open() {
    hermetic_env();
    let r = TestRepo::new();
    r.fast_history(10_000, 150);
    let c = CancelToken::new();
    let a = Repo::new(Git::discover().unwrap(), r.path());
    let b = GixRepo::open(r.path()).unwrap();
    // Opened before the remote and upstreams are configured: the reader must notice.
    let early = r
        .git(&["rev-list", "--max-count=1", "--skip=6000", "HEAD"])
        .trim()
        .to_owned();
    r.git(&["update-ref", "refs/remotes/origin/main", &early]);
    r.git(&["remote", "add", "origin", "https://example.com/x.git"]);
    for b in a.branches(&c).unwrap().iter().filter(|b| !b.is_remote) {
        r.git(&["config", &format!("branch.{}.remote", b.name), "origin"]);
        r.git(&["config", &format!("branch.{}.merge", b.name), "refs/heads/main"]);
    }
    let x = a.branches(&c).unwrap();
    let y = b.branches(&c).unwrap();
    let q = git_core::log::LogQuery::page(0, 0);
    let l1 = a.log(&q, &c).unwrap();
    let l2 = b.log(&q, &c).unwrap();
    assert_eq!(x, y);
    assert_eq!(l1, l2);
}
