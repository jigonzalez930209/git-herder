//! Recovery and browsing: the reflog (with which entries no ref reaches any more — the
//! "lost" commits) and the tree of any commit.
use super::*;

/// One reflog entry of HEAD.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReflogEntry {
    pub oid: String,
    /// `HEAD@{n}`.
    pub selector: String,
    /// "commit: fix parser", "reset: moving to HEAD~2", "checkout: moving from a to b"…
    pub message: String,
    pub time: i64,
    /// No branch, tag or remote reaches it: only the reflog keeps it alive.
    pub lost: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    File,
    Dir,
    Submodule,
}

/// One entry of a directory at some commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub name: String,
    /// Repository-relative path.
    pub path: String,
    pub kind: TreeKind,
    pub size: Option<u64>,
}

/// `git reflog --format=%H%x1f%gD%x1f%gs%x1f%gd --date=unix`
pub fn parse_reflog(out: &str) -> Vec<ReflogEntry> {
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            if f.len() != 4 {
                return None;
            }
            let time = f[3]
                .rsplit('{')
                .next()
                .and_then(|t| t.trim_end_matches('}').parse().ok())
                .unwrap_or(0);
            Some(ReflogEntry {
                oid: f[0].to_owned(),
                selector: f[1].to_owned(),
                message: f[2].to_owned(),
                time,
                lost: false,
            })
        })
        .collect()
}

/// `git ls-tree -l -z <rev> -- <dir>/`
pub fn parse_ls_tree(bytes: &[u8]) -> Vec<TreeEntry> {
    let text = String::from_utf8_lossy(bytes);
    let mut out: Vec<TreeEntry> = text
        .split('\0')
        .filter_map(|rec| {
            // "<mode> <type> <oid> <size>\t<path>"
            let (meta, path) = rec.split_once('\t')?;
            let mut m = meta.split_whitespace();
            let (_mode, kind, _oid, size) = (m.next()?, m.next()?, m.next()?, m.next()?);
            let kind = match kind {
                "tree" => TreeKind::Dir,
                "commit" => TreeKind::Submodule,
                _ => TreeKind::File,
            };
            Some(TreeEntry {
                name: path.rsplit('/').next().unwrap_or(path).to_owned(),
                path: path.to_owned(),
                kind,
                size: size.parse().ok(),
            })
        })
        .collect();
    // Folders first, then by name.
    out.sort_by(|a, b| (a.kind != TreeKind::Dir, &a.name).cmp(&(b.kind != TreeKind::Dir, &b.name)));
    out
}

/// One commit of a file's history (`--follow`): the file's path in that commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileRevision {
    pub oid: String,
    pub author: String,
    pub time: i64,
    pub summary: String,
    pub path: String,
}

/// `git log --follow --format=%x1e%H%x1f%an%x1f%at%x1f%s --name-only`
pub fn parse_file_log(out: &str) -> Vec<FileRevision> {
    out.split('\x1e')
        .filter_map(|rec| {
            let mut lines = rec.lines().filter(|l| !l.trim().is_empty());
            let f: Vec<&str> = lines.next()?.split('\x1f').collect();
            let path = lines.next()?.trim().to_owned();
            (f.len() == 4).then(|| FileRevision {
                oid: f[0].to_owned(),
                author: f[1].to_owned(),
                time: f[2].parse().unwrap_or(0),
                summary: f[3].to_owned(),
                path,
            })
        })
        .collect()
}

impl Repo {
    /// Blob id of `path` at `rev` (`None` when absent there).
    pub fn blob_oid(&self, rev: &str, path: &str, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        validate_revision(rev).map_err(inv)?;
        let o = self.git.run_unchecked(
            &self
                .read()
                .args(["rev-parse", "--verify", "-q", &format!("{rev}:{path}")]),
            cancel,
        )?;
        Ok((o.code == 0).then(|| o.stdout_str().trim().to_owned()))
    }

    /// The commits that touched `path`, newest first, following renames.
    pub fn file_log(
        &self,
        path: &str,
        limit: usize,
        cancel: &CancelToken,
    ) -> Result<Vec<FileRevision>, GitError> {
        if path.is_empty() || path.starts_with('-') {
            return Err(inv(format!("invalid path: {path:?}")));
        }
        let o = self.out(
            self.read().args([
                "log".to_owned(),
                "--follow".into(),
                format!("-n{limit}"),
                "--format=%x1e%H%x1f%an%x1f%at%x1f%s".into(),
                "--name-only".into(),
                "--".into(),
                path.into(),
            ]),
            cancel,
        )?;
        Ok(parse_file_log(&o))
    }

    /// Commits only in `a` and only in `b`.
    pub fn ahead_behind(&self, a: &str, b: &str, cancel: &CancelToken) -> Result<(usize, usize), GitError> {
        validate_revision(a).map_err(inv)?;
        validate_revision(b).map_err(inv)?;
        let o = self.out(
            self.read()
                .args(["rev-list", "--left-right", "--count", &format!("{a}...{b}")]),
            cancel,
        )?;
        let mut n = o.split_whitespace().map(|x| x.parse().unwrap_or(0));
        Ok((n.next().unwrap_or(0), n.next().unwrap_or(0)))
    }

    /// The most recent tag reachable from HEAD (`None` when there is none).
    pub fn last_tag(&self, cancel: &CancelToken) -> Result<Option<String>, GitError> {
        let o = self
            .git
            .run_unchecked(&self.read().args(["describe", "--tags", "--abbrev=0"]), cancel)?;
        Ok((o.code == 0)
            .then(|| o.stdout_str().trim().to_owned())
            .filter(|t| !t.is_empty()))
    }

    /// Paths a commit changed (compared with its first parent; renames as two paths).
    pub fn commit_paths(&self, oid: &str, cancel: &CancelToken) -> Result<Vec<String>, GitError> {
        validate_revision(oid).map_err(inv)?;
        let o = self.out(
            self.read()
                .args(["show", "--no-renames", "--name-only", "--format=", oid]),
            cancel,
        )?;
        Ok(o.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect())
    }

    /// The last `limit` moves of HEAD, newest first, each marked lost when no ref reaches it.
    pub fn head_reflog(&self, limit: usize, cancel: &CancelToken) -> Result<Vec<ReflogEntry>, GitError> {
        let o = self.git.run_unchecked(
            &self.read().args([
                "reflog".to_owned(),
                format!("-n{limit}"),
                "--format=%H%x1f%gD%x1f%gs%x1f%gd".to_owned(),
                "--date=unix".to_owned(),
            ]),
            cancel,
        )?;
        if o.code != 0 {
            // A repository without commits has no reflog.
            return Ok(Vec::new());
        }
        let mut entries = parse_reflog(&o.stdout_str());
        let mut oids: Vec<String> = entries.iter().map(|e| e.oid.clone()).collect();
        oids.sort();
        oids.dedup();
        if !oids.is_empty() {
            // One `name-rev` for all of them: "undefined" = reachable from no ref.
            let mut args = vec![
                "name-rev".to_owned(),
                "--name-only".to_owned(),
                "--refs=refs/heads/*".to_owned(),
                "--refs=refs/remotes/*".to_owned(),
                "--refs=refs/tags/*".to_owned(),
            ];
            args.extend(oids.iter().cloned());
            let named = self.out(self.read().args(args), cancel)?;
            let lost: std::collections::HashSet<&String> = oids
                .iter()
                .zip(named.lines())
                .filter(|(_, n)| n.trim() == "undefined")
                .map(|(o, _)| o)
                .collect();
            for e in &mut entries {
                e.lost = lost.contains(&e.oid);
            }
        }
        Ok(entries)
    }

    /// Entries of directory `dir` ("" = root) at `rev`.
    pub fn ls_tree(&self, rev: &str, dir: &str, cancel: &CancelToken) -> Result<Vec<TreeEntry>, GitError> {
        validate_revision(rev).map_err(inv)?;
        if dir.starts_with('-') || dir.split('/').any(|p| p == "..") {
            return Err(inv(format!("invalid path: {dir:?}")));
        }
        let mut args = vec![
            "ls-tree".to_owned(),
            "-l".to_owned(),
            "-z".to_owned(),
            rev.to_owned(),
            "--".to_owned(),
        ];
        if !dir.is_empty() {
            args.push(format!("{}/", dir.trim_end_matches('/')));
        }
        Ok(parse_ls_tree(&self.run(self.read().args(args), cancel)?.stdout))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_log_records() {
        let out =
            "\x1eaaa\x1fAna\x1f100\x1fmove parser\n\nsrc/new.rs\n\x1ebbb\x1fBo\x1f50\x1fadd\n\nsrc/old.rs\n";
        let r = parse_file_log(out);
        assert_eq!(r.len(), 2);
        assert_eq!(
            (r[0].oid.as_str(), r[0].path.as_str(), r[1].path.as_str()),
            ("aaa", "src/new.rs", "src/old.rs")
        );
    }

    #[test]
    fn reflog_lines() {
        let out = "aaa\x1fHEAD@{0}\x1freset: moving to HEAD~1\x1fHEAD@{1700000100}\nbbb\x1fHEAD@{1}\x1fcommit: lost work\x1fHEAD@{1700000000}\n";
        let r = parse_reflog(out);
        assert_eq!(r.len(), 2);
        assert_eq!(
            (r[1].oid.as_str(), r[1].message.as_str(), r[1].time),
            ("bbb", "commit: lost work", 1_700_000_000)
        );
    }

    #[test]
    fn ls_tree_records() {
        let out = b"100644 blob 1111 12\tsrc/b.rs\x00040000 tree 2222 -\tsrc/sub\x00160000 commit 3333 -\tsrc/vendor\x00100644 blob 4444 7\tsrc/a.rs\x00";
        let t = parse_ls_tree(out);
        let names: Vec<&str> = t.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["sub", "a.rs", "b.rs", "vendor"]);
        assert_eq!(t[0].kind, TreeKind::Dir);
        assert_eq!(t[3].kind, TreeKind::Submodule);
        assert_eq!(t[1].size, Some(7));
    }
}
