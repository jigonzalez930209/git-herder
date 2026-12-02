//! Git LFS: tracked files (downloaded or pointer only), locks, lock / unlock, pull, and
//! recognising a pointer file in a diff.
use super::*;

/// One LFS lock on the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LfsLock {
    pub id: String,
    pub path: String,
    pub owner: String,
}

/// `git lfs locks --json`
pub fn parse_lfs_locks(json: &str) -> Result<Vec<LfsLock>, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let s = |x: &serde_json::Value, k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    Ok(v.as_array()
        .ok_or("expected a list")?
        .iter()
        .map(|l| LfsLock {
            id: s(l, "id"),
            path: s(l, "path"),
            owner: l.get("owner").map(|o| s(o, "name")).unwrap_or_default(),
        })
        .collect())
}

/// Is this text an LFS pointer (what Git stores instead of the file)?
pub fn is_lfs_pointer(text: &str) -> bool {
    text.trim_start()
        .starts_with("version https://git-lfs.github.com/spec/v1")
}

impl Repo {
    pub fn lfs_locks(&self, cancel: &CancelToken) -> Result<Vec<LfsLock>, GitError> {
        let o = self.out(self.network().args(["lfs", "locks", "--json"]), cancel)?;
        parse_lfs_locks(&o).map_err(GitError::Parse)
    }

    fn lfs_path(path: &str) -> Result<(), GitError> {
        if path.is_empty() || path.starts_with('-') {
            return Err(inv(format!("invalid path: {path:?}")));
        }
        Ok(())
    }

    pub fn lfs_lock(&self, path: &str, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        Self::lfs_path(path)?;
        self.run(self.network().args(["lfs", "lock", "--", path]), cancel)
    }

    pub fn lfs_unlock(&self, path: &str, force: bool, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        Self::lfs_path(path)?;
        let mut c = self.network().args(["lfs", "unlock"]);
        if force {
            c = c.arg("--force");
        }
        self.run(c.args(["--", path]), cancel)
    }

    /// Downloads the LFS content of the checked-out files (replaces pointers).
    pub fn lfs_pull(&self, cancel: &CancelToken) -> Result<GitOutput, GitError> {
        self.run(
            self.network()
                .args(["lfs", "pull"])
                .timeout(Duration::from_secs(3600)),
            cancel,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_json() {
        let j =
            r#"[{"id":"7","path":"art/hero.psd","owner":{"name":"Ana"},"locked_at":"2026-11-30T10:00:00Z"}]"#;
        let l = parse_lfs_locks(j).unwrap();
        assert_eq!(
            l,
            vec![LfsLock {
                id: "7".into(),
                path: "art/hero.psd".into(),
                owner: "Ana".into()
            }]
        );
        assert!(parse_lfs_locks("[]").unwrap().is_empty());
        assert!(parse_lfs_locks("nope").is_err());
    }

    #[test]
    fn pointer_files() {
        assert!(is_lfs_pointer(
            "version https://git-lfs.github.com/spec/v1\noid sha256:4d7a\nsize 12345\n"
        ));
        assert!(!is_lfs_pointer("fn main() {}\n"));
    }
}
