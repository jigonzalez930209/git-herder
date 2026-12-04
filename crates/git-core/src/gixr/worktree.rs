//! Diffs that read the work tree: tracked files against the index (`git diff`) and an
//! untracked file against nothing (`git diff --no-index /dev/null <path>`).
//!
//! Git converts a work tree file before comparing it (filters, `ident`, encodings,
//! CRLF → LF). Without CR bytes and without those attributes the conversion changes
//! nothing; otherwise the reader answers `NeedsGit` rather than compare unconverted
//! content.
use std::path::Path;

use gix::ObjectId;
use gix::bstr::ByteSlice;

use super::diffs::Attrs;
use super::patch::Spec;
use super::{GixRepo, fail, needs};
use crate::GitError;
use crate::diff::FileDiff;

const GITLINK: u32 = 0o160000;
const LINK: u32 = 0o120000;
const EXEC: u32 = 0o100755;
const FILE: u32 = 0o100644;
const MAX_WORKTREE_FILE: u64 = 64 * 1024 * 1024;

/// Resolves `rel` under `root`, rejecting traversal or intermediate symlinks.
pub(super) fn safe_worktree_path(root: &Path, rel: &str) -> Option<std::path::PathBuf> {
    use std::path::Component;
    if rel.is_empty() {
        return None;
    }
    let rel_path = Path::new(rel);
    let mut comps = Vec::new();
    for c in rel_path.components() {
        match c {
            Component::Normal(p) => comps.push(p),
            Component::CurDir => {}
            Component::RootDir | Component::Prefix(_) | Component::ParentDir => return None,
        }
    }
    if comps.is_empty() {
        return None;
    }
    let mut cur = root.to_path_buf();
    for (i, c) in comps.iter().enumerate() {
        cur.push(c);
        if i + 1 < comps.len()
            && std::fs::symlink_metadata(&cur)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
        {
            return None;
        }
    }
    Some(cur)
}

/// A file as Git would hash it from the work tree, or `None` when nothing is there.
pub(super) struct OnDisk {
    pub mode: u32,
    pub data: Vec<u8>,
}

pub(super) fn read(
    path: &Path,
    file_mode: bool,
    index_mode: Option<u32>,
) -> Result<Option<OnDisk>, GitError> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(None);
    };
    if meta.is_dir() {
        return Ok(None);
    }
    if meta.file_type().is_symlink() {
        let target = std::fs::read_link(path).map_err(fail)?;
        let data = gix::path::into_bstr(target).map_err(fail)?.into_owned().into();
        return Ok(Some(OnDisk { mode: LINK, data }));
    }
    if !meta.is_file() {
        return Ok(None);
    }
    if meta.len() > MAX_WORKTREE_FILE {
        return Err(needs("large work tree file"));
    }
    let mode = if file_mode {
        exec_mode(&meta)
    } else {
        // core.fileMode = false: the index's regular mode is kept.
        match index_mode {
            Some(m @ (FILE | EXEC)) => m,
            _ => FILE,
        }
    };
    let data = std::fs::read(path).map_err(fail)?;
    Ok(Some(OnDisk { mode, data }))
}

#[cfg(unix)]
fn exec_mode(meta: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o100 != 0 {
        EXEC
    } else {
        FILE
    }
}

#[cfg(not(unix))]
fn exec_mode(_: &std::fs::Metadata) -> u32 {
    FILE
}

pub(super) fn hash(data: &[u8]) -> Result<ObjectId, GitError> {
    gix::objs::compute_hash(gix::hash::Kind::Sha1, gix::object::Kind::Blob, data).map_err(fail)
}

/// Refuses content Git would convert before comparing.
pub(super) fn convertible(
    attrs: &mut Attrs<'_>,
    autocrlf: bool,
    path: &str,
    data: &[u8],
) -> Result<(), GitError> {
    let has_cr = data.contains(&b'\r');
    for (name, state) in attrs.of(path)? {
        match name.as_str() {
            "filter" | "ident" | "working-tree-encoding" if !matches!(state, gix::attrs::State::Unset) => {
                return Err(needs("work tree filters"));
            }
            "text" | "eol" | "crlf" if has_cr && !matches!(state, gix::attrs::State::Unset) => {
                return Err(needs("line ending conversion"));
            }
            _ => {}
        }
    }
    if has_cr && autocrlf {
        return Err(needs("line ending conversion"));
    }
    Ok(())
}

pub(super) fn autocrlf(r: &gix::Repository) -> bool {
    let c = r.config_snapshot();
    match c.string("core.autocrlf") {
        Some(v) => !matches!(
            v.to_str_lossy().to_ascii_lowercase().as_str(),
            "false" | "no" | "off" | "0" | ""
        ),
        None => false,
    }
}

impl GixRepo {
    pub(super) fn diff_worktree_impl(
        &self,
        spec: Option<&str>,
        ignore_ws: bool,
        cancel: &crate::CancelToken,
    ) -> Result<Vec<FileDiff>, GitError> {
        super::diffs::check_spec(spec)?;
        let r = self.local();
        let Some(root) = r.workdir().map(Path::to_owned) else {
            return Err(fail("this operation must be run in a work tree"));
        };
        let c = r.config_snapshot();
        let file_mode = c.boolean("core.fileMode").unwrap_or(true);
        let crlf = autocrlf(&r);
        let index = r.index_or_empty().map_err(fail)?;
        if c.boolean("core.symlinks") == Some(false)
            && index
                .entries()
                .iter()
                .any(|e| e.mode == gix::index::entry::Mode::SYMLINK)
        {
            return Err(needs("core.symlinks = false"));
        }
        let mut attrs = Attrs::new(&r)?;
        let mut pairs = Vec::new();
        for e in index.entries() {
            let path = e.path(&index).to_str_lossy().into_owned();
            // Unmerged: Git prints `* Unmerged path` / a combined diff, which the parser
            // (and so the CLI reader) skips.
            if e.stage_raw() != 0 {
                continue;
            }
            if !super::diffs::selected(&path, spec) {
                continue;
            }
            use gix::index::entry::Flags;
            if e.flags.intersects(Flags::SKIP_WORKTREE | Flags::ASSUME_VALID) {
                continue;
            }
            let (mode, id) = (e.mode.bits(), e.id);
            let full = root.join(gix::path::from_bstr(e.path(&index)).map_err(fail)?);
            if mode == GITLINK {
                // `Subproject commit <head>[-dirty]`; nothing for an unpopulated one.
                match std::fs::symlink_metadata(&full) {
                    Err(_) => {
                        pairs.push((self.spec(&r, &path, Some((mode, id)))?, Spec::absent(&path)));
                        continue;
                    }
                    Ok(m) if !m.is_dir() => return Err(needs("a file where a submodule was")),
                    Ok(_) => {}
                }
                let Some(sub) = super::status::submodule(&full, cancel)? else {
                    continue;
                };
                let head = sub.head.unwrap_or(id);
                // Untracked content alone is not shown by `git diff`.
                if head == id && !sub.modified {
                    continue;
                }
                let dirty = if sub.modified { "-dirty" } else { "" };
                let new = Spec {
                    path: path.clone(),
                    mode: GITLINK,
                    oid: head,
                    data: format!("Subproject commit {head}{dirty}\n").into_bytes(),
                };
                pairs.push((self.spec(&r, &path, Some((mode, id)))?, new));
                continue;
            }
            let ita = e.flags.contains(Flags::INTENT_TO_ADD);
            let old = if ita {
                Spec::absent(&path)
            } else {
                self.spec_of(&r, &path, mode, id)?
            };
            match read(&full, file_mode, Some(mode))? {
                None if ita => {}
                None => pairs.push((old, Spec::absent(&path))),
                Some(disk) => {
                    if disk.mode != LINK {
                        convertible(&mut attrs, crlf, &path, &disk.data)?;
                    }
                    let oid = hash(&disk.data)?;
                    if !ita && oid == id && disk.mode == mode {
                        continue;
                    }
                    let new = Spec {
                        path: path.clone(),
                        mode: disk.mode,
                        oid,
                        data: disk.data,
                    };
                    pairs.push((old, new));
                }
            }
        }
        drop(attrs);
        self.render_pairs(&r, pairs, ignore_ws)
    }

    pub(super) fn diff_untracked_impl(&self, path: &str) -> Result<Vec<FileDiff>, GitError> {
        let r = self.local();
        let Some(root) = r.workdir().map(Path::to_owned) else {
            return Ok(Vec::new());
        };
        let Some(full) = safe_worktree_path(&root, path) else {
            return Ok(Vec::new());
        };
        let Ok(meta) = std::fs::symlink_metadata(&full) else {
            return Ok(Vec::new());
        };
        if meta.is_dir() {
            return Ok(Vec::new());
        }
        // Like `lstat`: a symbolic link is shown as its target text.
        let Some(disk) = read(&full, true, None)? else {
            return Ok(Vec::new());
        };
        if disk.mode != LINK {
            let mut attrs = Attrs::new(&r)?;
            convertible(&mut attrs, autocrlf(&r), path, &disk.data)?;
        }
        let new = Spec {
            path: path.to_owned(),
            mode: disk.mode,
            oid: hash(&disk.data)?,
            data: disk.data,
        };
        self.render_pairs(&r, vec![(Spec::absent(path), new)], false)
    }

    fn spec_of(&self, r: &gix::Repository, path: &str, mode: u32, id: ObjectId) -> Result<Spec, GitError> {
        Ok(Spec {
            path: path.to_owned(),
            mode,
            oid: id,
            data: r.find_object(id).map_err(fail)?.detach().data,
        })
    }
}
