//! Diffs: a commit against its first parent (`git show --first-parent`), the index
//! against HEAD (`diff --cached`), the work tree against the index (`diff`), and an
//! untracked file (`diff --no-index /dev/null`) — as patch text Git would print, parsed
//! by the same [`parse_diff`] the CLI reader uses.
//!
//! Anything that would make Git print something else and is not reproduced — diff
//! drivers, filters, CRLF conversion of a file that has CR, diff options in the config
//! — answers `NeedsGit`. Unmerged entries are skipped, as the CLI reader's parser does.
use std::collections::BTreeMap;

use gix::ObjectId;
use gix::bstr::ByteSlice;

use super::patch::{Spec, Style, emit};
use super::rename::{Pair, detect};
use super::{GixRepo, fail, needs};
use crate::GitError;
use crate::diff::{FileDiff, parse_diff};

const TREE: u32 = 0o040000;
const GITLINK: u32 = 0o160000;

/// path → (mode, blob / commit id)
pub(super) type Entries = BTreeMap<String, (u32, ObjectId)>;

/// Diff settings read once per call.
pub(super) struct Settings {
    pub ignore_ws: bool,
    rename_limit: usize,
    hex_len: usize,
}

fn settings(r: &gix::Repository, ignore_ws: bool) -> Result<Settings, GitError> {
    let c = r.config_snapshot();
    if let Some(a) = c.string("diff.algorithm")
        && !matches!(
            a.to_str_lossy().to_ascii_lowercase().as_str(),
            "myers" | "default"
        )
    {
        return Err(needs("diff.algorithm"));
    }
    if c.boolean("diff.indentHeuristic") == Some(false) {
        return Err(needs("diff.indentHeuristic"));
    }
    for key in [
        "diff.context",
        "diff.interHunkContext",
        "diff.noprefix",
        "diff.mnemonicPrefix",
        "diff.srcPrefix",
        "diff.dstPrefix",
        "diff.relative",
        "diff.orderFile",
        "diff.suppressBlankEmpty",
        "diff.submodule",
        "core.abbrev",
    ] {
        if c.string(key).is_some() {
            return Err(needs(key));
        }
    }
    if std::env::var_os("GIT_DIFF_OPTS").is_some() {
        return Err(needs("GIT_DIFF_OPTS"));
    }
    let rename_limit = c
        .integer("diff.renameLimit")
        .map(|v| v.max(0) as usize)
        .unwrap_or(1000);
    let count: u64 = r.objects.packed_object_count().unwrap_or(0);
    let hex_len = ((64 - count.leading_zeros()).div_ceil(2) as usize).max(7);
    Ok(Settings {
        ignore_ws,
        rename_limit,
        hex_len,
    })
}

/// `find_unique_abbrev`: the shortest prefix (at least `hex_len`) no other object has.
fn abbrev(r: &gix::Repository, hex_len: usize, id: &ObjectId) -> String {
    let hex = id.to_string();
    let mut len = hex_len;
    while len < hex.len() {
        let Ok(prefix) = gix::hash::Prefix::new(id, len) else {
            break;
        };
        match r.objects.lookup_prefix(prefix, None) {
            Ok(None) => break,
            Ok(Some(Ok(found))) if found == *id => break,
            Ok(_) => len += 1,
            Err(_) => break,
        }
    }
    hex[..len].to_owned()
}

/// `true` when `path` is selected by the literal pathspec `spec`.
pub(super) fn selected(path: &str, spec: Option<&str>) -> bool {
    match spec {
        None => true,
        Some(s) => {
            let s = s.trim_end_matches('/');
            s.is_empty() || path == s || path.strip_prefix(s).is_some_and(|rest| rest.starts_with('/'))
        }
    }
}

pub(super) fn check_spec(spec: Option<&str>) -> Result<(), GitError> {
    if let Some(s) = spec
        && (s.starts_with(':') || s.contains(['*', '?', '[', '\\']))
    {
        return Err(needs("pathspec patterns"));
    }
    Ok(())
}

impl GixRepo {
    fn blob(&self, r: &gix::Repository, mode: u32, id: ObjectId) -> Result<Vec<u8>, GitError> {
        if mode == GITLINK {
            return Ok(format!("Subproject commit {id}\n").into_bytes());
        }
        Ok(r.find_object(id).map_err(fail)?.detach().data)
    }

    pub(super) fn spec(
        &self,
        r: &gix::Repository,
        path: &str,
        side: Option<(u32, ObjectId)>,
    ) -> Result<Spec, GitError> {
        Ok(match side {
            None => Spec::absent(path),
            Some((mode, oid)) => Spec {
                path: path.to_owned(),
                mode,
                oid,
                data: self.blob(r, mode, oid)?,
            },
        })
    }

    /// Pairs (old, new) per path, typechanges split later by `render`.
    fn render(
        &self,
        r: &gix::Repository,
        st: &Settings,
        pairs: Vec<(Spec, Spec)>,
    ) -> Result<Vec<FileDiff>, GitError> {
        let queue: Vec<Pair> = pairs
            .into_iter()
            .map(|(one, two)| Pair {
                one,
                two,
                score: None,
            })
            .collect();
        let queue = detect(queue, st.rename_limit);
        let mut attrs = Attrs::new(r)?;
        let short = |id: &ObjectId| abbrev(r, st.hex_len, id);
        let mut text = String::new();
        for p in queue {
            let path = if p.two.valid() { &p.two.path } else { &p.one.path };
            let forced_binary = attrs.binary(path, &p.one.path)?;
            let style = Style {
                abbrev: &short,
                quote_fully: false,
                forced_binary,
                context: 3,
                ignore_ws: st.ignore_ws,
            };
            let split =
                p.one.valid() && p.two.valid() && (p.one.mode ^ p.two.mode) & super::patch::S_IFMT != 0;
            if split {
                emit(&p.one, &Spec::absent(&p.two.path), None, &style, &mut text);
                emit(&Spec::absent(&p.one.path), &p.two, None, &style, &mut text);
            } else {
                emit(&p.one, &p.two, p.score, &style, &mut text);
            }
        }
        Ok(parse_diff(&text))
    }

    pub(super) fn diff_commit_impl(&self, rev: &str) -> Result<Vec<FileDiff>, GitError> {
        let r = self.local();
        let st = settings(&r, false)?;
        let commit = r
            .rev_parse_single(format!("{rev}^{{commit}}").as_str())
            .map_err(fail)?
            .object()
            .map_err(fail)?
            .into_commit();
        let new = commit.tree_id().map_err(fail)?.detach();
        let shallow = super::history::shallow(&r);
        let old = match super::history::parents_of(&commit, &shallow).first() {
            Some(p) => Some(r.find_commit(*p).map_err(fail)?.tree_id().map_err(fail)?.detach()),
            None => None,
        };
        let (mut a, mut b) = (Entries::new(), Entries::new());
        flatten(&r, old, "", &mut a)?;
        flatten(&r, Some(new), "", &mut b)?;
        let pairs = self.pairs(&r, &a, &b, None)?;
        self.render(&r, &st, pairs)
    }

    pub(super) fn diff_staged_impl(
        &self,
        spec: Option<&str>,
        ignore_ws: bool,
    ) -> Result<Vec<FileDiff>, GitError> {
        check_spec(spec)?;
        let r = self.local();
        let st = settings(&r, ignore_ws)?;
        let mut head = Entries::new();
        if let Ok(id) = r.head_tree_id() {
            flatten(&r, Some(id.detach()), "", &mut head)?;
        }
        let index = r.index_or_empty().map_err(fail)?;
        let mut staged = Entries::new();
        let mut unmerged = Vec::new();
        for e in index.entries() {
            let path = e.path(&index).to_str_lossy().into_owned();
            // Unmerged: Git prints `* Unmerged path` / a combined diff, which the parser
            // (and so the CLI reader) skips.
            if e.stage_raw() != 0 {
                head.remove(&path);
                unmerged.push(path);
                continue;
            }
            if e.flags.contains(gix::index::entry::Flags::INTENT_TO_ADD) {
                continue;
            }
            staged.insert(path, (e.mode.bits(), e.id));
        }
        for p in &unmerged {
            head.remove(p);
        }
        let pairs = self.pairs(&r, &head, &staged, spec)?;
        self.render(&r, &st, pairs)
    }

    /// Pairs for every path whose side differs, sorted by path.
    fn pairs(
        &self,
        r: &gix::Repository,
        a: &Entries,
        b: &Entries,
        spec: Option<&str>,
    ) -> Result<Vec<(Spec, Spec)>, GitError> {
        let mut paths: Vec<&String> = a.keys().chain(b.keys()).collect();
        paths.sort();
        paths.dedup();
        let mut out = Vec::new();
        for p in paths {
            if !selected(p, spec) {
                continue;
            }
            let (x, y) = (a.get(p).copied(), b.get(p).copied());
            if x == y {
                continue;
            }
            out.push((self.spec(r, p, x)?, self.spec(r, p, y)?));
        }
        Ok(out)
    }

    pub(super) fn render_pairs(
        &self,
        r: &gix::Repository,
        pairs: Vec<(Spec, Spec)>,
        ignore_ws: bool,
    ) -> Result<Vec<FileDiff>, GitError> {
        let st = settings(r, ignore_ws)?;
        self.render(r, &st, pairs)
    }
}

const MAX_TREE_DEPTH: usize = 256;

/// Every blob and submodule under `tree`, with full paths.
pub(super) fn flatten(
    r: &gix::Repository,
    tree: Option<ObjectId>,
    prefix: &str,
    out: &mut Entries,
) -> Result<(), GitError> {
    flatten_depth(r, tree, prefix, out, 0)
}

fn flatten_depth(
    r: &gix::Repository,
    tree: Option<ObjectId>,
    prefix: &str,
    out: &mut Entries,
    depth: usize,
) -> Result<(), GitError> {
    let Some(tree) = tree else { return Ok(()) };
    if depth >= MAX_TREE_DEPTH {
        return Err(needs("deeply nested tree"));
    }
    let t = r.find_tree(tree).map_err(fail)?;
    for e in t.iter() {
        let e = e.map_err(fail)?;
        let name = e.filename().to_str_lossy();
        let path = if prefix.is_empty() {
            name.into_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let mode = e.mode().value() as u32;
        if mode == TREE {
            flatten_depth(r, Some(e.oid().to_owned()), &path, out, depth + 1)?;
        } else {
            out.insert(path, (mode, e.oid().to_owned()));
        }
    }
    Ok(())
}

/// The `diff` attribute: `-diff` / `binary` force "Binary files differ"; a named
/// driver (funcname patterns, textconv, algorithm) is not reproduced.
pub(super) struct Attrs<'r> {
    stack: Option<gix::AttributeStack<'r>>,
    out: gix::attrs::search::Outcome,
}

impl<'r> Attrs<'r> {
    pub fn new(r: &'r gix::Repository) -> Result<Self, GitError> {
        let index = r.index_or_empty().map_err(fail)?;
        let stack = r
            .attributes_only(
                &index,
                gix::worktree::stack::state::attributes::Source::WorktreeThenIdMapping,
            )
            .map_err(fail)?;
        let out = stack.selected_attribute_matches([
            "diff",
            "filter",
            "text",
            "eol",
            "crlf",
            "ident",
            "working-tree-encoding",
        ]);
        Ok(Attrs {
            stack: Some(stack),
            out,
        })
    }

    /// The selected attributes of `path`: (name, state) with `None` for unspecified.
    pub fn of(&mut self, path: &str) -> Result<Vec<(String, gix::attrs::State)>, GitError> {
        let Some(stack) = self.stack.as_mut() else {
            return Ok(Vec::new());
        };
        let platform = stack.at_entry(path, None).map_err(fail)?;
        self.out.reset();
        platform.matching_attributes(&mut self.out);
        Ok(self
            .out
            .iter_selected()
            .filter(|m| !matches!(m.assignment.state, gix::attrs::StateRef::Unspecified))
            .map(|m| {
                (
                    m.assignment.name.as_str().to_owned(),
                    m.assignment.state.to_owned(),
                )
            })
            .collect())
    }

    /// Whether the pair is printed as binary because of `diff` (driver of `attr_path`,
    /// Git's `one->path`).
    fn binary(&mut self, _path: &str, attr_path: &str) -> Result<Option<bool>, GitError> {
        for (name, state) in self.of(attr_path)? {
            if name == "diff" {
                return match state {
                    gix::attrs::State::Unset => Ok(Some(true)),
                    gix::attrs::State::Set => Ok(Some(false)),
                    _ => Err(needs("diff drivers")),
                };
            }
        }
        Ok(None)
    }
}
