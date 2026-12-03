//! `git log --date-order` without Git: the same order, from a commit graph.
//!
//! Git (`revision.c`, without generation numbers) does it in two passes, reproduced here
//! step by step because ties between equal dates are decided by the order things were
//! queued, and the graph's layout depends on that order:
//!
//! 1. **Walk** (`limit_list`): the starting commits, deduplicated in the order they were
//!    given and stably sorted newest first, are popped one by one; each newly seen parent
//!    is inserted after every queued commit that is not older (`commit_list_insert_by_date`).
//! 2. **Sort** (`sort_in_topological_order`, by commit date): commits no other walked
//!    commit has as parent are queued in walk order; the newest queued commit is output
//!    (equal dates: first queued first), and a parent is queued once all its walked
//!    children are out.
//!
//! The result: children always before parents, otherwise newest first.
//!
//! With a commit-graph file Git uses generation numbers and an incremental walk
//! (`init_topo_walk`) that orders the same way, except that with `--first-parent` it
//! counts only first-parent edges when deciding a commit is ready: pass
//! `generations = true` then (see [`has_commit_graph`]).
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};

/// A commit of the graph: parents as indexes into the same slice, committer time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub parents: Vec<usize>,
    pub time: i64,
}

/// The commits reachable from `starts` (indexes, in the order the refs were given) in
/// `git log --date-order` order. `first_parent` follows only first parents in the walk.
pub fn date_order(nodes: &[Node], starts: &[usize], first_parent: bool, generations: bool) -> Vec<usize> {
    // Edges that count in pass 2.
    let counted = |c: usize| -> &[usize] {
        let ps = &nodes[c].parents;
        if first_parent && generations {
            &ps[..ps.len().min(1)]
        } else {
            ps
        }
    };
    let mut seen = vec![false; nodes.len()];
    // Pass 1: the walk.
    let mut queue: VecDeque<usize> = VecDeque::new();
    for &s in starts {
        if !seen[s] {
            seen[s] = true;
            queue.push_back(s);
        }
    }
    // Stable sort, newest first (git's merge sort is stable).
    let mut sorted: Vec<usize> = queue.drain(..).collect();
    sorted.sort_by_key(|&i| Reverse(nodes[i].time));
    queue.extend(sorted);
    let mut walked: Vec<usize> = Vec::new();
    while let Some(c) = queue.pop_front() {
        let parents = &nodes[c].parents;
        let n = if first_parent {
            parents.len().min(1)
        } else {
            parents.len()
        };
        for &p in &parents[..n] {
            if seen[p] {
                continue;
            }
            seen[p] = true;
            let t = nodes[p].time;
            // After every queued commit that is not older.
            let at = queue.partition_point(|&q| nodes[q].time >= t);
            queue.insert(at, p);
        }
        walked.push(c);
    }
    // Pass 2: the sort. `children[i]` counts walked children of a walked commit.
    let mut in_set = vec![false; nodes.len()];
    for &c in &walked {
        in_set[c] = true;
    }
    let mut children = vec![0usize; nodes.len()];
    for &c in &walked {
        for &p in counted(c) {
            if in_set[p] {
                children[p] += 1;
            }
        }
    }
    let mut ctr = 0u64;
    let mut heap: BinaryHeap<(i64, Reverse<u64>, usize)> = BinaryHeap::new();
    for &c in &walked {
        if children[c] == 0 {
            heap.push((nodes[c].time, Reverse(ctr), c));
            ctr += 1;
        }
    }
    let mut out = Vec::with_capacity(walked.len());
    while let Some((_, _, c)) = heap.pop() {
        for &p in counted(c) {
            if !in_set[p] {
                continue;
            }
            children[p] -= 1;
            if children[p] == 0 {
                heap.push((nodes[p].time, Reverse(ctr), p));
                ctr += 1;
            }
        }
        in_set[c] = false;
        out.push(c);
    }
    out
}

/// Whether Git would use generation numbers for this repository: a commit-graph file
/// (single or split chain) exists and `core.commitGraph` is not off.
pub fn has_commit_graph(objects_dir: &std::path::Path, core_commit_graph: Option<bool>) -> bool {
    core_commit_graph != Some(false)
        && (objects_dir.join("info/commit-graph").is_file()
            || objects_dir
                .join("info/commit-graphs/commit-graph-chain")
                .is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(parents: &[usize], time: i64) -> Node {
        Node {
            parents: parents.to_vec(),
            time,
        }
    }

    #[test]
    fn children_before_parents_even_when_older() {
        // 0 (t=5) -> 1 (t=10) -> 2 (t=1): the child 0 is older than its parent 1.
        let g = [n(&[1], 5), n(&[2], 10), n(&[], 1)];
        assert_eq!(date_order(&g, &[0], false, false), [0, 1, 2]);
    }

    #[test]
    fn newest_first_between_branches_and_first_queued_on_ties() {
        // Two tips on a common root; equal dates keep the order the tips were given.
        let g = [n(&[2], 7), n(&[2], 7), n(&[], 1)];
        assert_eq!(date_order(&g, &[0, 1], false, false), [0, 1, 2]);
        assert_eq!(date_order(&g, &[1, 0], false, false), [1, 0, 2]);
        let g = [n(&[2], 7), n(&[2], 9), n(&[], 1)];
        assert_eq!(date_order(&g, &[0, 1], false, false), [1, 0, 2]);
    }

    #[test]
    fn first_parent_and_duplicates() {
        // 0 merges 1 and 2; both from 3.
        let g = [n(&[1, 2], 9), n(&[3], 5), n(&[3], 6), n(&[], 1)];
        assert_eq!(date_order(&g, &[0, 0], false, false), [0, 2, 1, 3]);
        assert_eq!(date_order(&g, &[0], true, false), [0, 1, 3]);
        assert!(date_order(&g, &[], false, false).is_empty());
    }
}
