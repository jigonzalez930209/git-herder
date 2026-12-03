//! History: the commit graph, `git log --date-order` with decorations, and commit
//! details (message, note, branches containing it).
use std::collections::HashMap;

use gix::ObjectId;

use super::refs::{RefSnapshot, shorten};
use super::{GixRepo, fail, needs, subject};
use crate::log::LogQuery;
use crate::model::{Commit, RefLabel};
use crate::repo::{CommitDetails, SignatureStatus};
use crate::walk::{Node, date_order, has_commit_graph};
use crate::{CancelToken, GitError};

/// Every commit reachable from any ref, HEAD or worktree HEAD.
pub(super) struct Graph {
    /// What it was built from: reused while the refs point to the same objects.
    key: Vec<(String, ObjectId)>,
    pub oids: Vec<ObjectId>,
    pub index: HashMap<ObjectId, usize>,
    pub nodes: Vec<Node>,
}

/// Parents as Git reports them: none for the commits at a shallow clone's boundary.
pub(super) fn parents_of(c: &gix::Commit<'_>, shallow: &[ObjectId]) -> Vec<ObjectId> {
    if shallow.contains(&c.id) {
        Vec::new()
    } else {
        c.parent_ids().map(|p| p.detach()).collect()
    }
}

pub(super) fn shallow(r: &gix::Repository) -> Vec<ObjectId> {
    r.shallow_commits()
        .ok()
        .flatten()
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default()
}

/// The commit message as UTF-8, re-encoded from its `encoding` header like Git does.
pub(super) fn message(c: &gix::Commit<'_>) -> Result<String, GitError> {
    let raw = c.message_raw_sloppy();
    let enc = c
        .decode()
        .ok()
        .and_then(|d| d.encoding.map(|e| e.to_string().to_ascii_lowercase()));
    match enc.as_deref() {
        None | Some("utf-8" | "utf8") => Ok(String::from_utf8_lossy(raw).into_owned()),
        Some("iso-8859-1" | "latin1" | "latin-1" | "iso8859-1") => {
            Ok(raw.iter().map(|&b| b as char).collect())
        }
        Some(other) => Err(needs(&format!("commit messages in {other}"))),
    }
}

impl GixRepo {
    /// The graph for the current refs (built once per ref state).
    pub(super) fn graph_for<'a>(
        &self,
        snap: &RefSnapshot,
        cancel: &CancelToken,
        slot: &'a mut Option<Graph>,
    ) -> Result<&'a Graph, GitError> {
        let key = snap.key();
        if slot.as_ref().is_some_and(|g| g.key == key) {
            return Ok(slot.as_ref().expect("checked"));
        }
        let r = self.local();
        let mut g = Graph {
            key,
            oids: Vec::new(),
            index: HashMap::new(),
            nodes: Vec::new(),
        };
        let shallow = shallow(&r);
        let mut stack: Vec<ObjectId> = snap.all_commits();
        let mut pending: Vec<Vec<ObjectId>> = Vec::new();
        while let Some(id) = stack.pop() {
            if g.index.contains_key(&id) {
                continue;
            }
            if g.oids.len().is_multiple_of(4096) && cancel.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            let c = r.find_commit(id).map_err(fail)?;
            let time = c.committer().map_err(fail)?.seconds();
            let ps = parents_of(&c, &shallow);
            g.index.insert(id, g.oids.len());
            g.oids.push(id);
            g.nodes.push(Node {
                parents: Vec::new(),
                time,
            });
            stack.extend(ps.iter().copied());
            pending.push(ps);
        }
        for (i, ps) in pending.into_iter().enumerate() {
            // A parent missing from the object store (shallow clone) is not in the graph.
            g.nodes[i].parents = ps.iter().filter_map(|p| g.index.get(p).copied()).collect();
        }
        *slot = Some(g);
        Ok(slot.as_ref().expect("just built"))
    }

    pub(super) fn log_impl(&self, q: &LogQuery, cancel: &CancelToken) -> Result<Vec<Commit>, GitError> {
        // Filters Git applies while walking: not reproduced yet, so refused.
        if q.author.is_some()
            || q.grep.is_some()
            || q.path.is_some()
            || q.since.is_some()
            || q.until.is_some()
            || q.pickaxe.is_some()
            || q.collapse_merged
        {
            return Err(needs("filtering history"));
        }
        let r = self.local();
        {
            let config = r.config_snapshot();
            // Decoration settings that change `%D`: not reproduced, so refused.
            if config.string("log.excludeDecoration").is_some()
                || config.string("log.initialDecorationSet").is_some()
                || r.git_dir().join("info/grafts").exists()
            {
                return Err(needs("log decoration settings"));
            }
        }
        let snap = RefSnapshot::read(&r)?;
        // The start commits, in the order Git queues them.
        let starts: Vec<ObjectId> = if !q.revisions.is_empty() {
            let mut v = Vec::new();
            for rev in &q.revisions {
                if rev.contains("..") || rev.starts_with('^') {
                    return Err(needs("revision ranges"));
                }
                crate::refname::validate_revision(rev).map_err(GitError::InvalidArgument)?;
                let id = r
                    .rev_parse_single(format!("{rev}^{{commit}}").as_str())
                    .map_err(fail)?;
                v.push(id.detach());
            }
            v
        } else if q.current_branch_only {
            // `git log HEAD` on an unborn branch fails ("unknown revision").
            vec![
                snap.head
                    .ok_or_else(|| fail("ambiguous argument 'HEAD': unknown revision"))?,
            ]
        } else if q.hide_remotes {
            let mut v = snap.commits_under(&["refs/heads/"]);
            v.extend(snap.commits_under(&["refs/tags/"]));
            // `HEAD` is named explicitly: unborn, Git fails.
            v.push(
                snap.head
                    .ok_or_else(|| fail("ambiguous argument 'HEAD': unknown revision"))?,
            );
            v
        } else {
            let mut v: Vec<ObjectId> = snap
                .refs
                .iter()
                .filter(|x| q.include_stash || x.name != "refs/stash")
                .filter_map(|x| x.commit)
                .collect();
            v.extend(snap.head);
            v.extend(snap.worktree_heads.iter().copied());
            v
        };
        let mut slot = self.graph.lock();
        let g = self.graph_for(&snap, cancel, &mut slot)?;
        let start_idx: Vec<usize> = starts.iter().filter_map(|s| g.index.get(s).copied()).collect();
        let generations = has_commit_graph(r.objects.store_ref().path(), core_commit_graph(&r));
        let order = date_order(&g.nodes, &start_idx, q.first_parent, generations);
        let decorations = snap.decorations(&shallow(&r));
        let page = order
            .into_iter()
            .skip(q.skip)
            .take(if q.limit > 0 { q.limit } else { usize::MAX });
        let shallow = shallow(&r);
        let mut out = Vec::new();
        for i in page {
            let id = g.oids[i];
            let c = r.find_commit(id).map_err(fail)?;
            let (a, cm) = (c.author().map_err(fail)?, c.committer().map_err(fail)?);
            let message = message(&c)?;
            out.push(Commit {
                oid: id.to_string(),
                parents: parents_of(&c, &shallow).iter().map(|p| p.to_string()).collect(),
                author_name: a.name.to_string().trim().to_owned(),
                author_email: a.email.to_string().trim().to_owned(),
                author_time: a.seconds(),
                committer_name: cm.name.to_string().trim().to_owned(),
                committer_time: cm.seconds(),
                summary: subject(&message),
                refs: decorations.get(&id).cloned().unwrap_or_default(),
            });
        }
        Ok(out)
    }

    pub(super) fn details_impl(&self, oid: &str, cancel: &CancelToken) -> Result<CommitDetails, GitError> {
        let r = self.local();
        let id = r
            .rev_parse_single(format!("{oid}^{{commit}}").as_str())
            .map_err(fail)?
            .detach();
        let c = r.find_commit(id).map_err(fail)?;
        let (a, cm) = (c.author().map_err(fail)?, c.committer().map_err(fail)?);
        let decoded = c.decode().map_err(fail)?;
        let signed = decoded
            .extra_headers()
            .find("gpgsig")
            .or_else(|| decoded.extra_headers().find("gpgsig-sha256"))
            .is_some();
        let message = message(&c)?.trim_end().to_owned();
        let snap = RefSnapshot::read(&r)?;
        let contained_in = {
            let mut slot = self.graph.lock();
            let g = self.graph_for(&snap, cancel, &mut slot)?;
            contains(g, &snap, id)
        };
        Ok(CommitDetails {
            oid: id.to_string(),
            parents: parents_of(&c, &shallow(&r))
                .iter()
                .map(|p| p.to_string())
                .collect(),
            author_name: a.name.to_string().trim().to_owned(),
            author_email: a.email.to_string().trim().to_owned(),
            author_time: a.seconds(),
            committer_name: cm.name.to_string().trim().to_owned(),
            committer_email: cm.email.to_string().trim().to_owned(),
            committer_time: cm.seconds(),
            // Checking a signature needs gpg / ssh: the reader says it cannot.
            signature: if signed {
                SignatureStatus::CannotCheck
            } else {
                SignatureStatus::None
            },
            signer: None,
            message,
            contained_in,
            note: note(&r, id)?,
        })
    }
}

fn core_commit_graph(r: &gix::Repository) -> Option<bool> {
    r.config_snapshot().boolean("core.commitGraph")
}

/// `for-each-ref --contains`: short names of branches, remote branches and tags whose
/// commit reaches `target`, sorted by full name.
fn contains(g: &Graph, snap: &RefSnapshot, target: ObjectId) -> Vec<String> {
    let Some(&t) = g.index.get(&target) else {
        return Vec::new();
    };
    // reach[i]: 0 unknown, 1 reaches the target, 2 does not (memoised over all refs).
    let mut reach = vec![0u8; g.nodes.len()];
    reach[t] = 1;
    let mut reaches = |start: usize| -> bool {
        // Post-order without recursion: a commit is decided once its parents are.
        let mut stack = vec![start];
        while let Some(&n) = stack.last() {
            if reach[n] != 0 {
                stack.pop();
                continue;
            }
            let ps = &g.nodes[n].parents;
            if let Some(&p) = ps.iter().find(|&&p| reach[p] == 0) {
                stack.push(p);
                continue;
            }
            reach[n] = if ps.iter().any(|&p| reach[p] == 1) { 1 } else { 2 };
            stack.pop();
        }
        reach[start] == 1
    };
    let mut names = Vec::new();
    for x in &snap.refs {
        if !(x.name.starts_with("refs/heads/")
            || x.name.starts_with("refs/remotes/")
            || x.name.starts_with("refs/tags/"))
        {
            continue;
        }
        let Some(i) = x.commit.and_then(|c| g.index.get(&c).copied()) else {
            continue;
        };
        if reaches(i) {
            names.push(shorten(&x.name, &snap.names));
        }
    }
    names
}

/// `%N`: the note of `id` in the default notes ref.
fn note(r: &gix::Repository, id: ObjectId) -> Result<Option<String>, GitError> {
    let notes_ref = std::env::var("GIT_NOTES_REF")
        .ok()
        .or_else(|| r.config_snapshot().string("core.notesRef").map(|s| s.to_string()))
        .unwrap_or_else(|| "refs/notes/commits".into());
    let Ok(mut reference) = r.find_reference(notes_ref.as_str()) else {
        return Ok(None);
    };
    let Ok(tree) = reference.peel_to_commit().and_then(|c| c.tree()) else {
        return Ok(None);
    };
    let hex = id.to_string();
    // Notes trees fan out as the number of notes grows: ab/cdef…, ab/cd/ef…
    for split in [0usize, 1, 2, 3] {
        let mut path = String::new();
        let mut rest = hex.as_str();
        for _ in 0..split {
            path.push_str(&rest[..2]);
            path.push('/');
            rest = &rest[2..];
        }
        path.push_str(rest);
        if let Ok(Some(entry)) = tree.lookup_entry_by_path(&path) {
            let blob = entry.object().map_err(fail)?;
            let text = String::from_utf8_lossy(&blob.data).trim_end().to_owned();
            return Ok((!text.is_empty()).then_some(text));
        }
    }
    Ok(None)
}

/// Decorations as `git log --decorate=full` prints them, parsed like `%D`.
pub(super) fn labels(
    head: Option<(ObjectId, Option<&str>)>,
    commit: ObjectId,
    names: &mut Vec<&str>,
    grafted: bool,
) -> Vec<RefLabel> {
    names.sort_unstable_by(|a, b| b.cmp(a));
    // Git registers shallow boundaries after the refs, so "grafted" comes first.
    if grafted {
        names.insert(0, "grafted");
    }
    let mut out = Vec::new();
    if let Some((h, branch)) = head
        && h == commit
    {
        match branch {
            Some(b) if names.contains(&b) => {
                names.retain(|n| *n != b);
                out.push(RefLabel::HeadBranch(
                    b.trim_start_matches("refs/heads/").to_owned(),
                ));
            }
            _ => out.push(RefLabel::Head),
        }
    }
    let text: Vec<String> = names
        .iter()
        .map(|n| {
            if n.starts_with("refs/tags/") {
                format!("tag: {n}")
            } else if n.starts_with("refs/replace/") {
                "replaced".to_owned()
            } else {
                (*n).to_owned()
            }
        })
        .collect();
    out.extend(crate::log::parse_decorations(&text.join(", ")));
    out
}
