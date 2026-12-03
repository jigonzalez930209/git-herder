//! `git status --porcelain=v2 --branch --show-stash --untracked-files=all`, as
//! `wt-status.c` collects it: the work tree against the index (`diff-files`, dirty
//! submodules included), the index against HEAD (`diff-index --cached`, renames), the
//! unmerged paths by stage mask, and the untracked files (`fill_directory`).
use std::collections::BTreeMap;
use std::path::Path;

use gix::bstr::ByteSlice;

use super::diffs::{Attrs, Entries, flatten};
use super::rename::{Pair, detect};
use super::worktree::{autocrlf, convertible, hash, read};
use super::{GixRepo, check, fail, needs};
use crate::model::{EntryKind, FileEntry, RepoStatus};
use crate::{CancelToken, GitError};

const GITLINK: u32 = 0o160000;
const FMT: u32 = 0o170000;

#[derive(Default)]
struct Change {
    index: Option<char>,
    worktree: Option<char>,
    from: Option<(String, EntryKind)>,
    stagemask: u8,
    submodule: bool,
    /// Submodule token `S..U`: only untracked content, no new commits.
    only_untracked: bool,
}

/// What a populated submodule has: its HEAD, modified content, untracked content.
pub(super) struct SubState {
    pub head: Option<gix::ObjectId>,
    pub modified: bool,
    pub untracked: bool,
}

const MAX_SUBMODULE_DEPTH: usize = 16;

/// `is_submodule_modified` (and the submodule's HEAD); `None` when not populated.
pub(super) fn submodule(dir: &Path, cancel: &CancelToken) -> Result<Option<SubState>, GitError> {
    let mut visited = std::collections::HashSet::new();
    submodule_at(dir, cancel, 0, &mut visited)
}

fn submodule_at(
    dir: &Path,
    cancel: &CancelToken,
    depth: usize,
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
) -> Result<Option<SubState>, GitError> {
    if !dir.join(".git").exists() {
        return Ok(None);
    }
    if depth >= MAX_SUBMODULE_DEPTH {
        return Err(needs("nested or circular submodules"));
    }
    let canon = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    if !visited.insert(canon) {
        return Err(needs("nested or circular submodules"));
    }
    let sub = GixRepo::open(dir)?;
    let head = sub.local().head_id().ok().map(|id| id.detach());
    let (st, only_untracked) = sub.collect_at(cancel, depth + 1, visited)?;
    let (mut modified, mut untracked) = (false, false);
    // As `is_submodule_modified` reads the submodule's porcelain v2 lines.
    for (e, only) in st.entries.iter().zip(only_untracked) {
        match e.kind {
            EntryKind::Untracked => untracked = true,
            EntryKind::Ignored => {}
            _ if only => untracked = true,
            _ => modified = true,
        }
    }
    Ok(Some(SubState {
        head,
        modified,
        untracked,
    }))
}

/// Submodule `ignore` settings change what counts as modified: not reproduced.
fn check_submodule_config(r: &gix::Repository, root: &Path) -> Result<(), GitError> {
    let c = r.config_snapshot();
    if c.string("diff.ignoreSubmodules").is_some() {
        return Err(needs("diff.ignoreSubmodules"));
    }
    let in_config = c
        .plumbing()
        .sections_by_name("submodule")
        .into_iter()
        .flatten()
        .any(|s| s.value("ignore").is_some());
    let in_file = std::fs::read(root.join(".gitmodules"))
        .map(|d| d.to_ascii_lowercase().find(b"ignore").is_some())
        .unwrap_or(false);
    if in_config || in_file {
        return Err(needs("submodule ignore settings"));
    }
    Ok(())
}

/// `status.renames` / `diff.renames`: on (default), off, or copies (not reproduced).
fn renames(r: &gix::Repository) -> Result<Option<usize>, GitError> {
    let c = r.config_snapshot();
    for key in ["status.renames", "diff.renames"] {
        if let Some(v) = c.string(key) {
            match v.to_str_lossy().to_ascii_lowercase().as_str() {
                "true" | "yes" | "on" | "1" | "" => {}
                "false" | "no" | "off" | "0" => return Ok(None),
                _ => return Err(needs(key)),
            }
            break;
        }
    }
    let limit = c
        .integer("status.renameLimit")
        .or_else(|| c.integer("diff.renameLimit"))
        .map(|v| v.max(0) as usize)
        .unwrap_or(1000);
    Ok(Some(limit))
}

fn letter(p: &Pair) -> char {
    match (p.one.valid(), p.two.valid()) {
        (false, _) => 'A',
        (_, false) => 'D',
        _ if p.one.path != p.two.path => 'R',
        _ if (p.one.mode ^ p.two.mode) & FMT != 0 => 'T',
        _ => 'M',
    }
}

impl GixRepo {
    pub(super) fn status_impl(&self, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        let mut visited = std::collections::HashSet::new();
        Ok(self.collect_at(cancel, 0, &mut visited)?.0)
    }

    /// The status, and per entry whether its submodule token is `S..U`.
    fn collect_at(
        &self,
        cancel: &CancelToken,
        depth: usize,
        visited: &mut std::collections::HashSet<std::path::PathBuf>,
    ) -> Result<(RepoStatus, Vec<bool>), GitError> {
        let r = self.local();
        let Some(root) = r.workdir().map(Path::to_owned) else {
            return Err(fail("this operation must be run in a work tree"));
        };
        let c = r.config_snapshot();
        if c.boolean("core.symlinks") == Some(false) {
            return Err(needs("core.symlinks = false"));
        }
        check_submodule_config(&r, &root)?;
        let mut st = self.status_header(&r, cancel)?;
        let index = r.index_or_empty().map_err(fail)?;
        let mut changes: BTreeMap<String, Change> = BTreeMap::new();
        let mut tokens = Vec::new();
        self.worktree_changes(&r, &root, &index, &mut changes, cancel, depth, visited)?;
        self.index_changes(&r, &index, &mut changes)?;
        for (path, ch) in changes {
            if ch.stagemask != 0 {
                continue;
            }
            let (orig_path, kind) = match ch.from {
                Some((p, k)) => (Some(p), k),
                None => (None, EntryKind::Ordinary),
            };
            tokens.push(ch.only_untracked);
            st.entries.push(FileEntry {
                path,
                orig_path,
                index: ch.index.unwrap_or('.'),
                worktree: ch.worktree.unwrap_or('.'),
                kind,
                is_submodule: ch.submodule,
            });
        }
        self.unmerged(&index, &mut st);
        check(cancel)?;
        for path in self.untracked(&r, &index)? {
            st.entries.push(FileEntry {
                path,
                orig_path: None,
                index: '?',
                worktree: '?',
                kind: EntryKind::Untracked,
                is_submodule: false,
            });
        }
        st.operation = crate::repo::detect_operation(r.git_dir());
        tokens.resize(st.entries.len(), false);
        Ok((st, tokens))
    }

    fn status_header(&self, r: &gix::Repository, cancel: &CancelToken) -> Result<RepoStatus, GitError> {
        let mut st = RepoStatus::default();
        let head = r.head().map_err(fail)?;
        match head.referent_name() {
            Some(name) => {
                let full = name.as_bstr().to_str_lossy().into_owned();
                st.branch = Some(full.strip_prefix("refs/heads/").unwrap_or(&full).to_owned());
                if let Some(b) = self
                    .branches_impl(cancel)?
                    .into_iter()
                    .find(|b| b.full_ref == full)
                {
                    st.upstream = b.upstream;
                    (st.ahead, st.behind) = (b.ahead, b.behind);
                } else if let Some(up) = super::refs::upstream(r, &full) {
                    // Unborn branch: the upstream is shown, without counts.
                    let snap = super::refs::RefSnapshot::read(r)?;
                    st.upstream = Some(super::refs::shorten(&up, &snap.names));
                }
            }
            None => st.detached = true,
        }
        match r.head_id() {
            Ok(id) => st.head_oid = Some(id.to_string()),
            Err(_) => st.unborn = true,
        }
        st.stash_count = self.stashes_impl()?.len() as u32;
        Ok(st)
    }

    /// `diff-files` with dirty submodules and intent-to-add entries shown as added.
    fn worktree_changes(
        &self,
        r: &gix::Repository,
        root: &Path,
        index: &gix::index::File,
        out: &mut BTreeMap<String, Change>,
        cancel: &CancelToken,
        depth: usize,
        visited: &mut std::collections::HashSet<std::path::PathBuf>,
    ) -> Result<(), GitError> {
        use gix::index::entry::Flags;
        let file_mode = r.config_snapshot().boolean("core.fileMode").unwrap_or(true);
        let crlf = autocrlf(r);
        let mut attrs = Attrs::new(r)?;
        let index_time = std::fs::metadata(index.path()).and_then(|m| m.modified()).ok();
        let wanted: Vec<&gix::index::Entry> = index
            .entries()
            .iter()
            .filter(|e| e.stage_raw() == 0 && !e.flags.intersects(Flags::SKIP_WORKTREE | Flags::ASSUME_VALID))
            .collect();
        let mut fulls = Vec::with_capacity(wanted.len());
        for e in &wanted {
            fulls.push(root.join(gix::path::from_bstr(e.path(index)).map_err(fail)?));
        }
        let metas = lstat_all(&fulls);
        for ((e, full), meta) in wanted.into_iter().zip(fulls).zip(metas) {
            check(cancel)?;
            let path = e.path(index).to_str_lossy().into_owned();
            let (mode, id) = (e.mode.bits(), e.id);
            let ita = e.flags.contains(Flags::INTENT_TO_ADD);
            let letter = if mode == GITLINK {
                match meta {
                    Err(_) => Some('D'),
                    Ok(m) if !m.is_dir() => Some('T'),
                    Ok(_) => match submodule_at(&full, cancel, depth, visited)? {
                        Some(s) if s.modified || s.untracked || s.head != Some(id) => {
                            let only = !s.modified && s.head == Some(id);
                            out.entry(path.clone()).or_default().only_untracked = only;
                            Some('M')
                        }
                        _ => None,
                    },
                }
            } else {
                match meta {
                    Err(_) => (!ita).then_some('D'),
                    Ok(m) if m.is_dir() => (!ita).then_some('D'),
                    Ok(m) => {
                        if !ita && stat_clean(e, &m, index_time) {
                            None
                        } else {
                            match read(&full, file_mode, Some(mode))? {
                                None => (!ita).then_some('D'),
                                Some(disk) => {
                                    if ita {
                                        Some('A')
                                    } else if (disk.mode ^ mode) & FMT != 0 {
                                        Some('T')
                                    } else {
                                        if disk.mode != 0o120000 {
                                            convertible(&mut attrs, crlf, &path, &disk.data)?;
                                        }
                                        (hash(&disk.data)? != id || disk.mode != mode).then_some('M')
                                    }
                                }
                            }
                        }
                    }
                }
            };
            if let Some(l) = letter {
                let ch = out.entry(path).or_default();
                ch.worktree = Some(l);
                ch.submodule |= mode == GITLINK;
            }
        }
        Ok(())
    }

    /// `diff-index --cached HEAD` with rename detection; intent-to-add entries invisible.
    fn index_changes(
        &self,
        r: &gix::Repository,
        index: &gix::index::File,
        out: &mut BTreeMap<String, Change>,
    ) -> Result<(), GitError> {
        let head_tree = r.head_tree_id().ok().map(|id| id.detach());
        // A valid cache tree equal to HEAD's tree: nothing is staged (as Git skips it).
        let cached = index.tree().filter(|t| t.num_entries.is_some()).map(|t| t.id);
        if cached.is_some() && cached == head_tree && index.entries().iter().all(|e| e.stage_raw() == 0) {
            return Ok(());
        }
        let mut head = Entries::new();
        if let Some(id) = head_tree {
            flatten(r, Some(id), "", &mut head)?;
        }
        let mut staged = Entries::new();
        for e in index.entries() {
            let path = e.path(index).to_str_lossy().into_owned();
            if e.stage_raw() != 0 {
                head.remove(&path);
                out.entry(path).or_default().stagemask |= 1 << (e.stage_raw() - 1);
                continue;
            }
            if e.flags.contains(gix::index::entry::Flags::INTENT_TO_ADD) {
                continue;
            }
            staged.insert(path, (e.mode.bits(), e.id));
        }
        let unmerged: Vec<String> = out
            .iter()
            .filter(|(_, c)| c.stagemask != 0)
            .map(|(p, _)| p.clone())
            .collect();
        for p in &unmerged {
            head.remove(p);
        }
        let mut paths: Vec<&String> = head.keys().chain(staged.keys()).collect();
        paths.sort();
        paths.dedup();
        let mut queue = Vec::new();
        for p in paths {
            let (x, y) = (head.get(p).copied(), staged.get(p).copied());
            if x != y {
                queue.push(Pair {
                    one: self.spec(r, p, x)?,
                    two: self.spec(r, p, y)?,
                    score: None,
                });
            }
        }
        let queue = match renames(r)? {
            Some(limit) => detect(queue, limit),
            None => queue,
        };
        for p in queue {
            let l = letter(&p);
            let path = if p.two.valid() {
                p.two.path.clone()
            } else {
                p.one.path.clone()
            };
            let ch = out.entry(path).or_default();
            ch.index = Some(l);
            ch.submodule |= p.one.mode == GITLINK || p.two.mode == GITLINK;
            if l == 'R' {
                ch.from = Some((p.one.path.clone(), EntryKind::Renamed));
            }
        }
        Ok(())
    }

    fn unmerged(&self, index: &gix::index::File, st: &mut RepoStatus) {
        let mut masks: BTreeMap<String, (u8, bool)> = BTreeMap::new();
        for e in index.entries() {
            if e.stage_raw() != 0 {
                let m = masks
                    .entry(e.path(index).to_str_lossy().into_owned())
                    .or_default();
                m.0 |= 1 << (e.stage_raw() - 1);
                m.1 |= e.mode.bits() == GITLINK;
            }
        }
        for (path, (mask, sub)) in masks {
            let key = match mask {
                1 => "DD",
                2 => "AU",
                3 => "UD",
                4 => "UA",
                5 => "DU",
                6 => "AA",
                _ => "UU",
            };
            let mut k = key.chars();
            st.entries.push(FileEntry {
                path,
                orig_path: None,
                index: k.next().unwrap_or('U'),
                worktree: k.next().unwrap_or('U'),
                kind: EntryKind::Unmerged,
                is_submodule: sub,
            });
        }
    }

    /// Untracked files, every one (`-uall`); a nested repository as `dir/`.
    fn untracked(&self, r: &gix::Repository, index: &gix::index::File) -> Result<Vec<String>, GitError> {
        use gix::dir::entry::{Kind, Status};
        use gix::dir::walk::EmissionMode;
        let opts = r
            .dirwalk_options()
            .map_err(fail)?
            .emit_untracked(EmissionMode::Matching)
            .emit_ignored(None)
            .emit_tracked(false)
            .emit_empty_directories(false)
            .recurse_repositories(false);
        let mut collect = gix::dir::walk::delegate::Collect::default();
        let stop = std::sync::atomic::AtomicBool::new(false);
        r.dirwalk(index, None::<&str>, &stop, opts, &mut collect)
            .map_err(fail)?;
        let mut out: Vec<String> = collect
            .into_entries_by_path()
            .into_iter()
            .filter(|(e, _)| e.status == Status::Untracked)
            .filter_map(|(e, _)| {
                let p = e.rela_path.to_str_lossy().into_owned();
                match e.disk_kind {
                    Some(Kind::File | Kind::Symlink) => Some(p),
                    Some(Kind::Repository | Kind::Directory) => Some(format!("{p}/")),
                    _ => None,
                }
            })
            .collect();
        out.sort();
        out.dedup();
        Ok(out)
    }
}

/// The work tree file has the size and modification time the index recorded, and was
/// not changed in the same second the index was written (Git's "racily clean").
fn stat_clean(
    e: &gix::index::Entry,
    m: &std::fs::Metadata,
    index_time: Option<std::time::SystemTime>,
) -> bool {
    let Ok(mtime) = m.modified() else { return false };
    let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH) else {
        return false;
    };
    let same = e.stat.size == m.len() as u32
        && e.stat.mtime.secs == d.as_secs() as u32
        && e.stat.mtime.nsecs == d.subsec_nanos();
    let racy = index_time.is_none_or(|t| t <= mtime);
    #[cfg(unix)]
    let exec_same = {
        use std::os::unix::fs::PermissionsExt;
        let exec = m.permissions().mode() & 0o100 != 0;
        m.file_type().is_symlink() || exec == (e.mode.bits() == 0o100755)
    };
    #[cfg(not(unix))]
    let exec_same = true;
    same && !racy && exec_same
}

/// `lstat` of every path, spread over threads like Git's `preload_index`.
fn lstat_all(paths: &[std::path::PathBuf]) -> Vec<std::io::Result<std::fs::Metadata>> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if paths.len() < 500 || threads < 2 {
        return paths.iter().map(std::fs::symlink_metadata).collect();
    }
    let chunk = paths.len().div_ceil(threads);
    std::thread::scope(|s| {
        let parts: Vec<_> = paths
            .chunks(chunk)
            .map(|c| s.spawn(move || c.iter().map(std::fs::symlink_metadata).collect::<Vec<_>>()))
            .collect();
        parts
            .into_iter()
            .flat_map(|h| h.join().expect("lstat thread"))
            .collect()
    })
}
