//! `walk::date_order` against `git log --date-order` on hundreds of random histories
//! with many equal dates (where order is decided by tie-breaking), several roots,
//! octopus merges, annotated tags and a detached or attached HEAD; with and without a
//! commit-graph file (Git then uses generation numbers and another algorithm).
use std::collections::HashMap;
use std::path::Path;

use git_core::walk::{Node, date_order};
#[allow(dead_code)]
mod equivalence;
use equivalence::random::{Rng, add_commits, build, git};
use test_fixtures::hermetic_env;

/// The graph as `date_order` wants it, and the start commits for each query.
fn ours(dir: &Path, query: &str) -> Vec<String> {
    let mut idx: HashMap<String, usize> = HashMap::new();
    let mut raw: Vec<(String, i64, Vec<String>)> = Vec::new();
    for l in git(dir, &["log", "--all", "--format=%H %ct %P"]).lines() {
        let mut f = l.split(' ');
        let oid = f.next().unwrap().to_owned();
        let t = f.next().unwrap().parse().unwrap();
        idx.insert(oid.clone(), raw.len());
        raw.push((oid, t, f.filter(|p| !p.is_empty()).map(str::to_owned).collect()));
    }
    let nodes: Vec<Node> = raw
        .iter()
        .map(|(_, t, ps)| Node {
            parents: ps.iter().map(|p| idx[p]).collect(),
            time: *t,
        })
        .collect();
    // Refs sorted by name (git's order), peeled to commits; then HEAD.
    let refs = |patterns: &[&str]| -> Vec<usize> {
        let mut args = vec!["for-each-ref", "--format=%(objectname) %(*objectname)"];
        args.extend(patterns);
        git(dir, &args)
            .lines()
            .filter_map(|l| {
                let mut f = l.split(' ');
                let (o, peeled) = (f.next().unwrap(), f.next().unwrap_or(""));
                idx.get(if peeled.is_empty() { o } else { peeled }).copied()
            })
            .collect()
    };
    let head = idx[git(dir, &["rev-parse", "HEAD"]).trim()];
    let (starts, fp) = match query {
        "all" | "first-parent" => (refs(&[]), query == "first-parent"),
        "branches-tags" => {
            let mut s = refs(&["refs/heads"]);
            s.extend(refs(&["refs/tags"]));
            (s, false)
        }
        _ => (Vec::new(), false),
    };
    let mut starts = starts;
    starts.push(head);
    date_order(&nodes, &starts, fp, generations(dir))
        .into_iter()
        .map(|i| raw[i].0.clone())
        .collect()
}

fn generations(dir: &Path) -> bool {
    git_core::walk::has_commit_graph(&dir.join(".git/objects"), None)
}

fn theirs(dir: &Path, query: &str) -> Vec<String> {
    let mut args = vec!["log", "--date-order", "--format=%H"];
    match query {
        "all" => args.push("--all"),
        "first-parent" => args.extend(["--first-parent", "--all"]),
        "branches-tags" => args.extend(["--branches", "--tags", "HEAD"]),
        _ => args.push("HEAD"),
    }
    git(dir, &args).lines().map(str::to_owned).collect()
}

/// `DATE_ORDER_ROUNDS=N` multiplies the rounds (a long local run).
fn check(rounds: u64, commit_graph: bool) {
    hermetic_env();
    let scale: u64 = std::env::var("DATE_ORDER_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let offset = if commit_graph { 1_000_000 } else { 0 };
    for seed in (1 + offset)..=(rounds * scale + offset) {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let dir = tempfile::tempdir().unwrap();
        build(dir.path(), &mut rng);
        if commit_graph {
            git(dir.path(), &["commit-graph", "write", "--reachable"]);
            // Half the time, commits newer than the graph file (not covered by it).
            if rng.below(2) == 0 {
                let mut more = Rng(rng.next());
                add_commits(dir.path(), &mut more);
            }
        }
        for q in queries(commit_graph) {
            let (a, b) = (theirs(dir.path(), q), ours(dir.path(), q));
            assert_eq!(b, a, "seed {seed}, query {q}, commit-graph {commit_graph}");
        }
    }
}

#[test]
fn equals_git_on_random_histories() {
    check(250, false);
}

#[test]
fn equals_git_with_a_commit_graph() {
    check(150, true);
}

fn queries(_commit_graph: bool) -> &'static [&'static str] {
    &["all", "first-parent", "branches-tags", "head"]
}
