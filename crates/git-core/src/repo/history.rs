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

impl Repo {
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
