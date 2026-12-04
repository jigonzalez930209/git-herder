//! The equivalence harness: every read a reader offers, on every corpus repository,
//! compared with system Git's answer. Shared by `read_equivalence.rs` (and the built-in
//! reader's tests when it exists).
pub mod corpus;
pub mod random;
pub mod random_files;

use std::collections::BTreeMap;

use git_core::log::LogQuery;
use git_core::{CancelToken, GitError, RepoRead};
use serde::Serialize;
use serde_json::Value;

/// One read's outcome, comparable across readers. Error texts differ between readers,
/// so only "it failed" is compared; `NeedsGit` is a refusal, not a failure.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Ok(Value),
    Failed,
    NeedsGit(String),
}

fn out<T: Serialize>(r: Result<T, GitError>) -> Outcome {
    match r {
        Ok(v) => Outcome::Ok(serde_json::to_value(v).expect("serializable")),
        Err(GitError::NeedsGit(why)) => Outcome::NeedsGit(why),
        Err(_) => Outcome::Failed,
    }
}

/// Every read, keyed `read/argument`. What is read depends only on the reference's
/// answers (the commits and files it reports), so both readers get the same questions.
pub fn questions(reference: &dyn RepoRead) -> Vec<String> {
    let c = CancelToken::new();
    let mut q: Vec<String> = [
        "log/all",
        "log/head",
        "log/page",
        "log/first-parent",
        "log/no-remotes",
        "log/stash",
        "head",
        "rev-parse/HEAD",
        "rev-parse/HEAD~1",
        "rev-parse/v1.0",
        "branches",
        "tags",
        "remotes",
        "stashes",
        "status",
        "staged",
        "staged-ws",
        "worktree",
        "worktree-ws",
    ]
    .map(str::to_owned)
    .to_vec();
    let commits = reference.log(&LogQuery::page(0, 0), &c).unwrap_or_default();
    for commit in &commits {
        q.push(format!("details/{}", commit.oid));
        q.push(format!("diff/{}", commit.oid));
    }
    if let Some(head) = commits.first() {
        // Files the last commit touched, and a path that does not exist.
        for f in reference.diff_commit(&head.oid, &c).unwrap_or_default() {
            if f.status != git_core::diff::FileStatus::Deleted {
                q.push(format!("show/HEAD:{}", f.new_path));
            }
        }
        q.push("show/HEAD:no/such/file".into());
    }
    let status = reference.status(&c).unwrap_or_default();
    for e in status.entries {
        if e.kind == git_core::EntryKind::Untracked {
            q.push(format!("untracked/{}", e.path));
        } else {
            q.push(format!("staged-path/{}", e.path));
            q.push(format!("worktree-path/{}", e.path));
        }
    }
    q
}

pub fn ask(r: &dyn RepoRead, question: &str) -> Outcome {
    let c = CancelToken::new();
    let (kind, arg) = question.split_once('/').unwrap_or((question, ""));
    let log = |q: LogQuery| out(r.log(&q, &c));
    match kind {
        "log" => match arg {
            "all" => log(LogQuery::page(0, 0)),
            "head" => log(LogQuery {
                current_branch_only: true,
                ..LogQuery::page(0, 0)
            }),
            "page" => log(LogQuery::page(2, 3)),
            "first-parent" => log(LogQuery {
                first_parent: true,
                ..LogQuery::page(0, 0)
            }),
            "no-remotes" => log(LogQuery {
                hide_remotes: true,
                ..LogQuery::page(0, 0)
            }),
            "stash" => log(LogQuery {
                include_stash: true,
                ..LogQuery::page(0, 0)
            }),
            _ => unreachable!(),
        },
        "head" => out(r.head_oid(&c)),
        "rev-parse" => out(r.rev_parse(arg, &c)),
        "branches" => out(r.branches(&c)),
        "tags" => out(r.tags(&c)),
        "remotes" => out(r.remotes(&c)),
        "stashes" => out(r.stashes(&c)),
        "status" => out(r.status(&c)),
        "staged" => out(r.diff_staged(None, false, &c)),
        "staged-ws" => out(r.diff_staged(None, true, &c)),
        "worktree" => out(r.diff_worktree(None, false, &c)),
        "worktree-ws" => out(r.diff_worktree(None, true, &c)),
        "staged-path" => out(r.diff_staged(Some(arg), false, &c)),
        "worktree-path" => out(r.diff_worktree(Some(arg), false, &c)),
        "untracked" => out(r.diff_untracked(arg, &c)),
        "details" => out(r.commit_details(arg, &c)),
        "diff" => out(r.diff_commit(arg, &c)),
        "show" => {
            let (rev, path) = arg.split_once(':').expect("rev:path");
            out(r.show_file(rev, path, &c))
        }
        other => panic!("unknown question {other}"),
    }
}

/// How a candidate reader compares with the reference on one repository.
#[derive(Debug, Default)]
pub struct Report {
    pub asked: usize,
    pub equal: usize,
    /// question → (reference, candidate), pretty-printed.
    pub different: BTreeMap<String, (String, String)>,
    pub refused: BTreeMap<String, String>,
}

pub fn compare(reference: &dyn RepoRead, candidate: &dyn RepoRead) -> Report {
    let mut rep = Report::default();
    for q in questions(reference) {
        rep.asked += 1;
        let (a, b) = (ask(reference, &q), ask(candidate, &q));
        match b {
            Outcome::NeedsGit(why) => {
                rep.refused.insert(q, why);
            }
            b if b == a => rep.equal += 1,
            b => {
                rep.different.insert(q, (format!("{a:#?}"), format!("{b:#?}")));
            }
        }
    }
    rep
}

/// The first difference as text: the two answers line by line from where they differ.
pub fn explain(rep: &Report) -> String {
    let Some((q, (a, b))) = rep.different.iter().next() else {
        return String::new();
    };
    let (al, bl): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let at = al
        .iter()
        .zip(&bl)
        .position(|(x, y)| x != y)
        .unwrap_or(al.len().min(bl.len()));
    let from = at.saturating_sub(6);
    let all: Vec<&String> = rep.different.keys().collect();
    format!(
        "{} reads differ: {all:?}\nfirst: {q}\n--- git (from line {from})\n{}\n--- candidate\n{}",
        rep.different.len(),
        al[from..(at + 6).min(al.len())].join("\n"),
        bl[from..(at + 6).min(bl.len())].join("\n"),
    )
}
