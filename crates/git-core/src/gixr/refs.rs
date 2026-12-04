//! Refs: one snapshot per read (names, targets, peeled commits, HEAD), decorations,
//! branches with upstream and ahead / behind, tags, stashes, remotes — as `for-each-ref`,
//! `stash list` and `remote -v` print them.
use std::collections::{HashMap, HashSet};

use gix::ObjectId;
use gix::bstr::ByteSlice;

use super::history::labels;
use super::{GixRepo, fail, subject};
use crate::model::{Branch, RefLabel, Remote, Stash, Tag};
use crate::{CancelToken, GitError};

pub(super) struct RefEntry {
    pub name: String,
    /// The object the ref points to (symbolic refs followed).
    pub target: ObjectId,
    /// Every object met peeling `target` (tags of tags… down to a non-tag).
    pub peeled: Vec<ObjectId>,
    /// The commit at the end of the peeling, if it is one.
    pub commit: Option<ObjectId>,
}

pub(super) struct RefSnapshot {
    /// Every ref, sorted by full name (Git's order).
    pub refs: Vec<RefEntry>,
    pub names: HashSet<String>,
    pub head: Option<ObjectId>,
    /// The branch HEAD is attached to (`refs/heads/…`).
    pub head_branch: Option<String>,
    /// HEADs of the other worktrees (`--all` includes them).
    pub worktree_heads: Vec<ObjectId>,
    /// Replace refs are in use (`core.useReplaceRefs`, `GIT_NO_REPLACE_OBJECTS`).
    pub replace_on: bool,
}

/// Peels `id` through tags; returns every object met and the final one's kind.
fn peel(r: &gix::Repository, id: ObjectId) -> Result<(Vec<ObjectId>, Option<ObjectId>), GitError> {
    let mut met = vec![id];
    let mut cur = id;
    loop {
        let Ok(obj) = r.find_object(cur) else {
            return Ok((met, None));
        };
        match obj.kind {
            gix::object::Kind::Tag => {
                let tag = obj.into_tag();
                let next = tag.target_id().map_err(fail)?.detach();
                met.push(next);
                cur = next;
            }
            gix::object::Kind::Commit => return Ok((met, Some(cur))),
            _ => return Ok((met, None)),
        }
    }
}

impl RefSnapshot {
    pub fn read(r: &gix::Repository) -> Result<Self, GitError> {
        let mut refs = Vec::new();
        let platform = r.references().map_err(fail)?;
        for reference in platform.all().map_err(fail)? {
            let mut reference = reference.map_err(fail)?;
            let name = reference.name().as_bstr().to_string();
            // Symbolic refs are followed (an `origin/HEAD` pointing nowhere is skipped).
            let Ok(target) = reference.follow_to_object() else {
                continue;
            };
            let (peeled, commit) = peel(r, target.detach())?;
            refs.push(RefEntry {
                name,
                target: target.detach(),
                peeled,
                commit,
            });
        }
        refs.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        let names = refs.iter().map(|x| x.name.clone()).collect();
        let head_ref = r.head().map_err(fail)?;
        let head_branch = head_ref.referent_name().map(|n| n.as_bstr().to_string());
        let head = r.head_id().ok().map(|i| i.detach());
        let mut worktree_heads = Vec::new();
        for wt in r.worktrees().map_err(fail)? {
            if let Ok(repo) = wt.into_repo_with_possibly_inaccessible_worktree()
                && let Ok(id) = repo.head_id()
            {
                worktree_heads.push(id.detach());
            }
        }
        let replace_on = std::env::var_os("GIT_NO_REPLACE_OBJECTS").is_none()
            && r.config_snapshot().boolean("core.useReplaceRefs") != Some(false);
        Ok(Self {
            replace_on,
            refs,
            names,
            head,
            head_branch,
            worktree_heads,
        })
    }

    pub fn key(&self) -> Vec<(String, ObjectId)> {
        let mut k: Vec<(String, ObjectId)> = self.refs.iter().map(|x| (x.name.clone(), x.target)).collect();
        k.extend(self.head.map(|h| ("HEAD".to_owned(), h)));
        k.extend(self.worktree_heads.iter().map(|h| ("worktree".to_owned(), *h)));
        k
    }

    /// Every commit a walk may start from.
    pub fn all_commits(&self) -> Vec<ObjectId> {
        let mut v: Vec<ObjectId> = self.refs.iter().filter_map(|x| x.commit).collect();
        v.extend(self.head);
        v.extend(self.worktree_heads.iter().copied());
        v
    }

    pub fn commits_under(&self, prefixes: &[&str]) -> Vec<ObjectId> {
        self.refs
            .iter()
            .filter(|x| prefixes.iter().any(|p| x.name.starts_with(p)))
            .filter_map(|x| x.commit)
            .collect()
    }

    /// Commit → its decorations, as `git log --decorate=full` shows them: branches,
    /// remote branches, tags (on every object they peel through) and the stash; HEAD first.
    pub fn decorations(&self, grafted: &[ObjectId]) -> HashMap<ObjectId, Vec<RefLabel>> {
        let mut by: HashMap<ObjectId, Vec<&str>> = HashMap::new();
        for x in &self.refs {
            let shown = ["refs/heads/", "refs/remotes/", "refs/tags/"]
                .iter()
                .any(|p| x.name.starts_with(p))
                || x.name == "refs/stash";
            if shown {
                for o in &x.peeled {
                    by.entry(*o).or_default().push(&x.name);
                }
            }
            // `git replace`: the replaced object shows "replaced".
            if self.replace_on
                && let Some(hex) = x.name.strip_prefix("refs/replace/")
                && let Ok(o) = ObjectId::from_hex(hex.as_bytes())
            {
                by.entry(o).or_default().push(&x.name);
            }
        }
        for g in grafted {
            by.entry(*g).or_default();
        }
        if let Some(h) = self.head {
            by.entry(h).or_default();
        }
        let head = self.head.map(|h| (h, self.head_branch.as_deref()));
        by.into_iter()
            .map(|(id, mut names)| (id, labels(head, id, &mut names, grafted.contains(&id))))
            .filter(|(_, l)| !l.is_empty())
            .collect()
    }
}

/// `%(refname:short)` with `core.warnAmbiguousRefs` (strict): the shortest name no other
/// rule resolves to an existing ref, else the full name.
pub(super) fn shorten(full: &str, names: &HashSet<String>) -> String {
    const RULES: [(&str, &str); 6] = [
        ("", ""),
        ("refs/", ""),
        ("refs/tags/", ""),
        ("refs/heads/", ""),
        ("refs/remotes/", ""),
        ("refs/remotes/", "/HEAD"),
    ];
    for i in (1..RULES.len()).rev() {
        let (pre, post) = RULES[i];
        let Some(short) = full.strip_prefix(pre).and_then(|s| s.strip_suffix(post)) else {
            continue;
        };
        if short.is_empty() {
            continue;
        }
        let taken = RULES.iter().enumerate().any(|(j, (p, q))| {
            j != i && {
                let n = format!("{p}{short}{q}");
                names.contains(&n) || (j == 0 && n == "HEAD")
            }
        });
        if !taken {
            return short.to_owned();
        }
    }
    full.to_owned()
}

impl GixRepo {
    pub(super) fn branches_impl(&self, cancel: &CancelToken) -> Result<Vec<Branch>, GitError> {
        let r = self.local();
        let snap = RefSnapshot::read(&r)?;
        let mut out = Vec::new();
        for x in &snap.refs {
            let (name, is_remote) = if let Some(n) = x.name.strip_prefix("refs/heads/") {
                (n, false)
            } else if let Some(n) = x.name.strip_prefix("refs/remotes/") {
                if n.ends_with("/HEAD") {
                    continue;
                }
                (n, true)
            } else {
                continue;
            };
            let (time, subj) = commit_line(&r, x.target);
            let mut b = Branch {
                name: name.to_owned(),
                full_ref: x.name.clone(),
                oid: x.target.to_string(),
                is_remote,
                is_head: snap.head_branch.as_deref() == Some(x.name.as_str()),
                upstream: None,
                ahead: 0,
                behind: 0,
                upstream_gone: false,
                committer_time: time,
                subject: subj,
            };
            if !is_remote && let Some(up) = upstream(&r, &x.name) {
                b.upstream = Some(shorten(&up, &snap.names));
                match snap.refs.iter().find(|y| y.name == up).and_then(|y| y.commit) {
                    None => b.upstream_gone = true,
                    Some(u) => {
                        let (a, bh) = self.ahead_behind(&snap, x.commit, u, cancel)?;
                        (b.ahead, b.behind) = (a, bh);
                    }
                }
            }
            out.push(b);
        }
        Ok(out)
    }

    /// Commits only in `a`, and only in `b`.
    fn ahead_behind(
        &self,
        snap: &RefSnapshot,
        a: Option<ObjectId>,
        b: ObjectId,
        cancel: &CancelToken,
    ) -> Result<(u32, u32), GitError> {
        let Some(a) = a else { return Ok((0, 0)) };
        let mut slot = self.graph.lock();
        let g = self.graph_for(snap, cancel, &mut slot)?;
        let reach = |s: ObjectId| -> HashSet<usize> {
            let mut seen = HashSet::new();
            let mut stack: Vec<usize> = g.index.get(&s).copied().into_iter().collect();
            while let Some(n) = stack.pop() {
                if seen.insert(n) {
                    stack.extend(g.nodes[n].parents.iter().copied());
                }
            }
            seen
        };
        let (ra, rb) = (reach(a), reach(b));
        Ok((
            ra.difference(&rb).count() as u32,
            rb.difference(&ra).count() as u32,
        ))
    }

    pub(super) fn tags_impl(&self) -> Result<Vec<Tag>, GitError> {
        let r = self.local();
        let snap = RefSnapshot::read(&r)?;
        let mut out = Vec::new();
        for x in snap.refs.iter().filter(|x| x.name.starts_with("refs/tags/")) {
            let obj = r.find_object(x.target).map_err(fail)?;
            let annotated = obj.kind == gix::object::Kind::Tag;
            let (oid, subj) = if annotated {
                let tag = obj.into_tag();
                // `%(*objectname)`: peeled all the way (a tag of a tag shows the commit).
                let target = *x.peeled.last().expect("peeled starts with the target");
                let msg = tag
                    .decode()
                    .map(|t| t.message.to_str_lossy().into_owned())
                    .unwrap_or_default();
                (target, subject(&msg))
            } else {
                (x.target, commit_line(&r, x.target).1)
            };
            out.push(Tag {
                name: shorten(&x.name, &snap.names),
                oid: oid.to_string(),
                annotated,
                subject: subj,
            });
        }
        Ok(out)
    }

    pub(super) fn stashes_impl(&self) -> Result<Vec<Stash>, GitError> {
        let r = self.local();
        let Ok(reference) = r.find_reference("refs/stash") else {
            return Ok(Vec::new());
        };
        let mut platform = reference.log_iter();
        let Some(entries) = platform.rev().map_err(fail)? else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for (index, e) in entries.enumerate() {
            let e = e.map_err(fail)?;
            out.push(Stash {
                index,
                refname: format!("stash@{{{index}}}"),
                oid: e.new_oid.to_string(),
                time: commit_line(&r, e.new_oid).0,
                message: e.message.to_string(),
            });
        }
        Ok(out)
    }

    pub(super) fn remotes_impl(&self) -> Result<Vec<Remote>, GitError> {
        let r = self.local();
        let config = r.config_snapshot();
        let mut names: Vec<String> = Vec::new();
        if let Some(sections) = config.plumbing().sections_by_name("remote") {
            for s in sections {
                if let Some(n) = s.header().subsection_name() {
                    let n = n.to_string();
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
        }
        // `git remote` lists them sorted by name.
        names.sort();
        let mut out = Vec::new();
        for n in names {
            let Ok(remote) = r.find_remote(n.as_str()) else {
                continue;
            };
            let url = |d| remote.url(d).map(|u| u.to_bstring().to_string());
            // A remote with only a push URL is listed with an empty fetch URL.
            let fetch = url(gix::remote::Direction::Fetch).unwrap_or_default();
            let Some(push) =
                url(gix::remote::Direction::Push).or_else(|| (!fetch.is_empty()).then(|| fetch.clone()))
            else {
                continue;
            };
            out.push(Remote {
                name: n,
                fetch_url: fetch,
                push_url: push,
            });
        }
        Ok(out)
    }
}

/// `%(committerdate:unix)` and `%(contents:subject)` of a commit (0 and empty otherwise).
fn commit_line(r: &gix::Repository, id: ObjectId) -> (i64, String) {
    match r.find_commit(id) {
        Ok(c) => (
            c.committer().map(|s| s.seconds()).unwrap_or(0),
            super::history::message(&c)
                .map(|m| subject(&m))
                .unwrap_or_default(),
        ),
        Err(_) => (0, String::new()),
    }
}

/// The ref a local branch tracks (`branch.<name>.remote` / `.merge`), if configured.
pub(super) fn upstream(r: &gix::Repository, branch: &str) -> Option<String> {
    // `branch.<name>.remote = .`: the upstream is a local branch, `merge` as is.
    let short = branch.strip_prefix("refs/heads/")?;
    let config = r.config_snapshot();
    if config
        .string(format!("branch.{short}.remote").as_str())
        .is_some_and(|v| v.as_slice() == b".")
    {
        return config
            .string(format!("branch.{short}.merge").as_str())
            .map(|m| m.to_string());
    }
    let name: &gix::refs::FullNameRef = branch.try_into().ok()?;
    let tracking = r
        .branch_remote_tracking_ref_name(name, gix::remote::Direction::Fetch)?
        .ok()?;
    Some(tracking.as_bstr().to_string())
}
