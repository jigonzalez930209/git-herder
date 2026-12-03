//! The built-in reader (gix) against system Git on the whole corpus
//! (`docs/design/gix-readonly.md` §3). Every answer it gives must equal Git's; reads it
//! does not offer yet must be refused, never approximated.
#[allow(dead_code)]
mod equivalence;

use git_core::gixr::GixRepo;
use git_core::{Git, Repo, RepoRead};
use test_fixtures::hermetic_env;

/// Questions the reader may still refuse (later steps of the plan): status, and the work tree of a repository with a populated submodule (it may be
/// dirty, which only the status reader can tell).
fn not_yet(case: &str, q: &str) -> bool {
    q.starts_with("status") || (case == "submodule" && q.starts_with("worktree"))
}

#[test]
fn equals_git_on_the_corpus() {
    hermetic_env();
    let git = Git::discover().expect("git");
    let mut failures = Vec::new();
    let mut asked = 0;
    for case in equivalence::corpus::all() {
        let reference = Repo::new(git.clone(), case.repo.path());
        let gix = GixRepo::open(case.repo.path()).expect("open");
        assert_eq!(gix.backend(), "gix");
        let rep = equivalence::compare(&reference, &gix);
        asked += rep.asked;
        if !rep.different.is_empty() {
            failures.push(format!("[{}] {}", case.name, equivalence::explain(&rep)));
        }
        for q in rep.refused.keys().filter(|q| !not_yet(case.name, q)) {
            failures.push(format!("[{}] refused {q}: {}", case.name, rep.refused[q]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {asked} answers differ:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

fn assert_equal(name: &str, path: &std::path::Path) -> usize {
    let git = Git::discover().expect("git");
    let rep = equivalence::compare(&Repo::new(git, path), &GixRepo::open(path).expect("open"));
    assert!(
        rep.different.is_empty(),
        "[{name}] {}",
        equivalence::explain(&rep)
    );
    let unexpected: Vec<&String> = rep.refused.keys().filter(|q| !not_yet(name, q)).collect();
    assert!(unexpected.is_empty(), "[{name}] refused {unexpected:?}");
    rep.asked
}

/// Random histories, half of them with a commit-graph (some not covering every commit).
#[test]
fn equals_git_on_random_histories() {
    use equivalence::random::{Rng, add_commits, build, git};
    hermetic_env();
    let scale: u64 = std::env::var("GIX_RANDOM_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    for seed in 1..=60 * scale {
        let mut rng = Rng(seed.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1);
        let dir = tempfile::tempdir().unwrap();
        build(dir.path(), &mut rng);
        if seed % 2 == 0 {
            git(dir.path(), &["commit-graph", "write", "--reachable"]);
            add_commits(dir.path(), &mut rng);
        }
        assert_equal(&format!("seed {seed}"), dir.path());
    }
}

/// A larger history: 5 000 commits with side branches (pages, decorations at scale).
#[test]
fn equals_git_on_a_large_history() {
    hermetic_env();
    let r = test_fixtures::TestRepo::new();
    r.fast_history(5_000, 25);
    let git = Git::discover().expect("git");
    let (a, b) = (Repo::new(git, r.path()), GixRepo::open(r.path()).expect("open"));
    let c = git_core::CancelToken::new();
    for q in [
        git_core::log::LogQuery::page(0, 0),
        git_core::log::LogQuery::page(500, 500),
        git_core::log::LogQuery::page(4_900, 500),
        git_core::log::LogQuery {
            first_parent: true,
            ..git_core::log::LogQuery::page(0, 0)
        },
    ] {
        assert_eq!(b.log(&q, &c).unwrap(), a.log(&q, &c).unwrap(), "{q:?}");
    }
    assert_eq!(b.branches(&c).unwrap(), a.branches(&c).unwrap());
}

/// This project's own repository, when the tests run from a checkout (shallow in CI).
#[test]
fn equals_git_on_this_repository() {
    hermetic_env();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if !root.join(".git").exists() {
        return;
    }
    let git = Git::discover().expect("git");
    let (a, b) = (Repo::new(git, &root), GixRepo::open(&root).expect("open"));
    let c = git_core::CancelToken::new();
    let q = git_core::log::LogQuery::page(0, 0);
    let log = a.log(&q, &c).unwrap();
    assert_eq!(b.log(&q, &c).unwrap(), log);
    assert_eq!(b.branches(&c).unwrap(), a.branches(&c).unwrap());
    assert_eq!(b.tags(&c).unwrap(), a.tags(&c).unwrap());
    assert_eq!(b.remotes(&c).unwrap(), a.remotes(&c).unwrap());
    for commit in log.iter().take(40) {
        assert_eq!(
            b.commit_details(&commit.oid, &c).unwrap(),
            a.commit_details(&commit.oid, &c).unwrap()
        );
    }
}
