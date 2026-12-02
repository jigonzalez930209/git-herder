//! Log loading formats and parsers (records separated by RS, fields by US).
use crate::model::{Commit, RefLabel};

/// `--format` producing one record per commit; pair with `--decorate=full`.
pub const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ct%x1f%s%x1f%D%x1e";

/// Options for the graph's log query.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LogQuery {
    pub skip: usize,
    pub limit: usize,
    pub first_parent: bool,
    /// Only HEAD's history instead of `--all`.
    pub current_branch_only: bool,
    /// Use `--branches --tags` instead of `--all` (hides remotes).
    pub hide_remotes: bool,
    pub include_stash: bool,
    pub author: Option<String>,
    pub grep: Option<String>,
    pub path: Option<String>,
    /// Restrict to the history of these revisions instead of all refs.
    pub revisions: Vec<String>,
    /// Only commits from this Unix time on (`--since`).
    pub since: Option<i64>,
    /// Only commits up to this Unix time (`--until`).
    pub until: Option<i64>,
    /// Pickaxe: commits that add or remove this text in their changes (`-S`).
    pub pickaxe: Option<String>,
    /// Collapse merged branches: only HEAD and the branches not merged into it, along
    /// their first parents (resolved by [`crate::repo::Repo::log`]).
    pub collapse_merged: bool,
}

impl LogQuery {
    pub fn page(skip: usize, limit: usize) -> Self {
        Self {
            skip,
            limit,
            ..Default::default()
        }
    }

    /// Arguments after `git`.
    pub fn args(&self) -> Vec<String> {
        let mut a = vec![
            "-c".to_owned(),
            "log.showSignature=false".to_owned(),
            "log".to_owned(),
            "--date-order".to_owned(),
            "--decorate=full".to_owned(),
            "--no-color".to_owned(),
            LOG_FORMAT.to_owned(),
        ];
        if self.limit > 0 {
            a.push(format!("--max-count={}", self.limit));
        }
        if self.skip > 0 {
            a.push(format!("--skip={}", self.skip));
        }
        if self.first_parent {
            a.push("--first-parent".into());
        }
        if let Some(author) = &self.author {
            a.push(format!("--author={author}"));
            a.push("-i".into());
        }
        if let Some(since) = self.since {
            a.push(format!("--since=@{since}"));
        }
        if let Some(until) = self.until {
            a.push(format!("--until=@{until}"));
        }
        if let Some(text) = &self.pickaxe {
            a.push(format!("-S{text}"));
        }
        if let Some(grep) = &self.grep {
            a.push(format!("--grep={grep}"));
            a.push("-i".into());
            a.push("--fixed-strings".into());
        }
        if !self.revisions.is_empty() {
            a.extend(self.revisions.iter().cloned());
        } else if self.current_branch_only {
            a.push("HEAD".into());
        } else if self.hide_remotes {
            a.extend(["--branches".into(), "--tags".into(), "HEAD".into()]);
        } else {
            a.push("--all".into());
            if !self.include_stash {
                a.push("--exclude=refs/stash".into());
                // `--exclude` only applies to the following `--all`; re-order.
                let n = a.len();
                a.swap(n - 1, n - 2);
            }
        }
        a.push("--".into());
        if let Some(path) = &self.path {
            a.push(path.clone());
        }
        a
    }
}

/// Parse output produced with [`LOG_FORMAT`].
pub fn parse_log(bytes: &[u8]) -> Result<Vec<Commit>, String> {
    let text = String::from_utf8_lossy(bytes);
    let mut out = Vec::new();
    for rec in text.split('\x1e') {
        let rec = rec.trim_start_matches(['\n', '\r']);
        if rec.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = rec.split('\x1f').collect();
        if f.len() != 9 {
            return Err(format!("expected 9 fields, got {}", f.len()));
        }
        out.push(Commit {
            oid: f[0].to_owned(),
            parents: f[1].split_whitespace().map(str::to_owned).collect(),
            author_name: f[2].to_owned(),
            author_email: f[3].to_owned(),
            author_time: f[4].parse().unwrap_or(0),
            committer_name: f[5].to_owned(),
            committer_time: f[6].parse().unwrap_or(0),
            summary: f[7].to_owned(),
            refs: parse_decorations(f[8].trim()),
        });
    }
    Ok(out)
}

/// Parse `%D` output with `--decorate=full`.
pub fn parse_decorations(d: &str) -> Vec<RefLabel> {
    let mut v = Vec::new();
    for part in d.split(", ").filter(|p| !p.is_empty()) {
        if let Some(b) = part.strip_prefix("HEAD -> ") {
            v.push(RefLabel::HeadBranch(
                b.strip_prefix("refs/heads/").unwrap_or(b).to_owned(),
            ));
        } else if part == "HEAD" {
            v.push(RefLabel::Head);
        } else if let Some(t) = part.strip_prefix("tag: ") {
            v.push(RefLabel::Tag(
                t.strip_prefix("refs/tags/").unwrap_or(t).to_owned(),
            ));
        } else if let Some(b) = part.strip_prefix("refs/heads/") {
            v.push(RefLabel::Local(b.to_owned()));
        } else if let Some(r) = part.strip_prefix("refs/remotes/") {
            if !r.ends_with("/HEAD") {
                v.push(RefLabel::Remote(r.to_owned()));
            }
        } else if part == "refs/stash" {
            v.push(RefLabel::Stash);
        } else {
            v.push(RefLabel::Other(part.to_owned()));
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_records() {
        let raw = "aaa\x1fbbb ccc\x1fAna\x1fa@x\x1f100\x1fAna\x1f101\x1fMerge it\x1fHEAD -> refs/heads/main, refs/remotes/origin/main, refs/remotes/origin/HEAD, tag: refs/tags/v1\x1e\nbbb\x1f\x1fBo\x1fb@x\x1f50\x1fBo\x1f50\x1finit\x1f\x1e\n";
        let c = parse_log(raw.as_bytes()).unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(c[0].parents, vec!["bbb", "ccc"]);
        assert_eq!(
            c[0].refs,
            vec![
                RefLabel::HeadBranch("main".into()),
                RefLabel::Remote("origin/main".into()),
                RefLabel::Tag("v1".into())
            ]
        );
        assert!(c[1].parents.is_empty() && c[1].refs.is_empty());
    }
    #[test]
    fn since_and_pickaxe_args() {
        let q = LogQuery {
            since: Some(1_700_000_000),
            pickaxe: Some("retry_delay".into()),
            ..LogQuery::page(0, 10)
        };
        let a = q.args();
        assert!(a.contains(&"--since=@1700000000".to_owned()));
        assert!(a.contains(&"-Sretry_delay".to_owned()));
        // Options come before the `--` that ends them.
        let dash = a.iter().position(|x| x == "--").unwrap();
        assert!(a.iter().position(|x| x == "-Sretry_delay").unwrap() < dash);
    }
    #[test]
    fn query_args() {
        let q = LogQuery {
            first_parent: true,
            ..LogQuery::page(500, 500)
        };
        let a = q.args();
        assert!(a.contains(&"--skip=500".to_owned()) && a.contains(&"--first-parent".to_owned()));
        let all = a.iter().position(|x| x == "--all").unwrap();
        assert_eq!(a[all - 1], "--exclude=refs/stash");
        assert_eq!(a.last().unwrap(), "--");
    }
}
