//! Read equivalence (design: `docs/design/gix-readonly.md` §3): every reader must answer
//! every read exactly like system Git on the whole corpus. Here the harness checks
//! itself: Git against Git (deterministic answers, every question answerable).
#[allow(dead_code)]
mod equivalence;

use git_core::{CancelToken, Git, GitError, Repo, RepoRead};
use test_fixtures::hermetic_env;

#[test]
fn the_harness_is_deterministic_and_covers_the_corpus() {
    hermetic_env();
    let git = Git::discover().expect("git");
    let mut questions = 0;
    for case in equivalence::corpus::all() {
        let a = Repo::new(git.clone(), case.repo.path());
        let b = Repo::new(git.clone(), case.repo.path());
        let rep = equivalence::compare(&a, &b);
        assert!(
            rep.different.is_empty(),
            "{}: {}",
            case.name,
            equivalence::explain(&rep)
        );
        assert!(
            rep.refused.is_empty(),
            "{}: system Git refuses nothing",
            case.name
        );
        assert_eq!(a.backend(), "git");
        questions += rep.asked;
    }
    assert!(questions > 150, "the corpus asks {questions} questions");
}

/// A reader with planted bugs: the harness must catch each one.
struct Mutant(Repo);

impl RepoRead for Mutant {
    fn log(&self, q: &git_core::log::LogQuery, c: &CancelToken) -> Result<Vec<git_core::Commit>, GitError> {
        // Bug: two commits with the same date swapped.
        let mut v = self.0.log(q, c)?;
        if v.len() > 2 {
            v.swap(1, 2);
        }
        Ok(v)
    }
    fn commit_details(&self, oid: &str, c: &CancelToken) -> Result<git_core::repo::CommitDetails, GitError> {
        self.0.commit_details(oid, c)
    }
    fn head_oid(&self, c: &CancelToken) -> Result<Option<String>, GitError> {
        self.0.head_oid(c)
    }
    fn rev_parse(&self, rev: &str, c: &CancelToken) -> Result<String, GitError> {
        self.0.rev_parse(rev, c)
    }
    fn branches(&self, c: &CancelToken) -> Result<Vec<git_core::Branch>, GitError> {
        self.0.branches(c)
    }
    fn tags(&self, c: &CancelToken) -> Result<Vec<git_core::Tag>, GitError> {
        self.0.tags(c)
    }
    fn remotes(&self, c: &CancelToken) -> Result<Vec<git_core::Remote>, GitError> {
        self.0.remotes(c)
    }
    fn stashes(&self, c: &CancelToken) -> Result<Vec<git_core::Stash>, GitError> {
        self.0.stashes(c)
    }
    fn show_file(&self, rev: &str, path: &str, c: &CancelToken) -> Result<Vec<u8>, GitError> {
        // Bug: CRLF normalised.
        Ok(String::from_utf8_lossy(&self.0.show_file(rev, path, c)?)
            .replace("\r\n", "\n")
            .into_bytes())
    }
    fn diff_commit(&self, oid: &str, c: &CancelToken) -> Result<Vec<git_core::diff::FileDiff>, GitError> {
        self.0.diff_commit(oid, c)
    }
    fn diff_staged(
        &self,
        p: Option<&str>,
        w: bool,
        c: &CancelToken,
    ) -> Result<Vec<git_core::diff::FileDiff>, GitError> {
        self.0.diff_staged(p, w, c)
    }
    fn diff_worktree(
        &self,
        p: Option<&str>,
        w: bool,
        c: &CancelToken,
    ) -> Result<Vec<git_core::diff::FileDiff>, GitError> {
        self.0.diff_worktree(p, w, c)
    }
    fn diff_untracked(&self, p: &str, c: &CancelToken) -> Result<Vec<git_core::diff::FileDiff>, GitError> {
        self.0.diff_untracked(p, c)
    }
    fn status(&self, _: &CancelToken) -> Result<git_core::RepoStatus, GitError> {
        Err(GitError::NeedsGit("status".into()))
    }
    fn backend(&self) -> &'static str {
        "mutant"
    }
}

#[test]
fn the_harness_catches_planted_bugs() {
    hermetic_env();
    let git = Git::discover().expect("git");
    let cases = equivalence::corpus::all();
    let find = |n: &str| cases.iter().find(|c| c.name == n).expect("case");
    let check = |name: &str| {
        let p = find(name).repo.path();
        equivalence::compare(&Repo::new(git.clone(), p), &Mutant(Repo::new(git.clone(), p)))
    };
    let dates = check("dates");
    assert!(dates.different.contains_key("log/all"), "{dates:?}");
    assert!(equivalence::explain(&dates).contains("log/all"));
    let files = check("files");
    assert!(
        files.different.contains_key("show/HEAD:crlf.txt"),
        "{:?}",
        files.different.keys()
    );
    assert!(
        files.refused.contains_key("status"),
        "refusals are reported, not passed"
    );
}

#[test]
fn the_corpus_has_the_hard_cases() {
    hermetic_env();
    let git = Git::discover().expect("git");
    let c = CancelToken::new();
    let cases = equivalence::corpus::all();
    let repo = |n: &str| {
        Repo::new(
            git.clone(),
            cases.iter().find(|x| x.name == n).expect("case").repo.path(),
        )
    };
    // Equal dates and a child older than its parent.
    let log = repo("dates")
        .log(&git_core::log::LogQuery::page(0, 0), &c)
        .unwrap();
    let times: Vec<i64> = log.iter().map(|x| x.committer_time).collect();
    assert!(times.windows(2).any(|w| w[0] == w[1]), "{times:?}");
    assert!(times.windows(2).any(|w| w[0] < w[1]), "{times:?}");
    // A rename, a mode change and a binary file in one commit.
    let files = repo("files");
    let head = files.head_oid(&c).unwrap().unwrap();
    let d = files.diff_commit(&head, &c).unwrap();
    use git_core::diff::FileStatus;
    assert!(d.iter().any(|f| f.status == FileStatus::Renamed), "{d:?}");
    assert!(d.iter().any(|f| f.binary));
    assert!(
        d.iter()
            .any(|f| f.old_mode != f.new_mode && f.status == FileStatus::Modified)
    );
    // Octopus merge with three parents; annotated and light tags.
    let o = repo("octopus")
        .log(&git_core::log::LogQuery::page(0, 1), &c)
        .unwrap();
    assert_eq!(o[0].parents.len(), 4);
    assert_eq!(repo("merges").tags(&c).unwrap().len(), 2);
    // Staged + unstaged on one file, untracked, a stash; a conflict.
    let st = repo("worktree").status(&c).unwrap();
    assert!(
        st.entries.iter().any(|e| e.is_staged() && e.is_unstaged()),
        "{st:?}"
    );
    assert_eq!(st.stash_count, 1);
    assert!(
        repo("conflict")
            .status(&c)
            .unwrap()
            .entries
            .iter()
            .any(|e| e.kind == git_core::EntryKind::Unmerged)
    );
}
