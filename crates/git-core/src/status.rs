//! Parser for `git status --porcelain=v2 --branch --show-stash -z`.
use crate::model::{EntryKind, FileEntry, RepoStatus};

/// Parse porcelain v2 output. Unknown records are skipped; malformed ones are errors.
pub fn parse_porcelain_v2(bytes: &[u8]) -> Result<RepoStatus, String> {
    let mut status = RepoStatus::default();
    let mut fields = bytes.split(|b| *b == 0).filter(|f| !f.is_empty());
    while let Some(raw) = fields.next() {
        let rec = String::from_utf8_lossy(raw);
        let (tag, rest) = rec.split_once(' ').unwrap_or((&rec, ""));
        match tag {
            "#" => parse_header(rest, &mut status)?,
            "1" => {
                let p: Vec<&str> = rest.splitn(8, ' ').collect();
                if p.len() != 8 {
                    return Err(format!("bad ordinary entry: {rec}"));
                }
                status
                    .entries
                    .push(entry(p[0], p[1], p[7], None, EntryKind::Ordinary)?);
            }
            "2" => {
                let p: Vec<&str> = rest.splitn(9, ' ').collect();
                if p.len() != 9 {
                    return Err(format!("bad rename entry: {rec}"));
                }
                let orig = fields.next().map(|o| String::from_utf8_lossy(o).into_owned());
                let kind = if p[7].starts_with('C') {
                    EntryKind::Copied
                } else {
                    EntryKind::Renamed
                };
                status.entries.push(entry(p[0], p[1], p[8], orig, kind)?);
            }
            "u" => {
                let p: Vec<&str> = rest.splitn(10, ' ').collect();
                if p.len() != 10 {
                    return Err(format!("bad unmerged entry: {rec}"));
                }
                status
                    .entries
                    .push(entry(p[0], p[1], p[9], None, EntryKind::Unmerged)?);
            }
            "?" => status.entries.push(FileEntry {
                path: rest.to_owned(),
                orig_path: None,
                index: '?',
                worktree: '?',
                kind: EntryKind::Untracked,
                is_submodule: false,
            }),
            "!" => status.entries.push(FileEntry {
                path: rest.to_owned(),
                orig_path: None,
                index: '!',
                worktree: '!',
                kind: EntryKind::Ignored,
                is_submodule: false,
            }),
            _ => {}
        }
    }
    Ok(status)
}

fn entry(
    xy: &str,
    sub: &str,
    path: &str,
    orig: Option<String>,
    kind: EntryKind,
) -> Result<FileEntry, String> {
    let mut c = xy.chars();
    let (Some(index), Some(worktree)) = (c.next(), c.next()) else {
        return Err(format!("bad XY field: {xy}"));
    };
    Ok(FileEntry {
        path: path.to_owned(),
        orig_path: orig,
        index,
        worktree,
        kind,
        is_submodule: sub.starts_with('S'),
    })
}

fn parse_header(rest: &str, s: &mut RepoStatus) -> Result<(), String> {
    let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
    match key {
        "branch.oid" => {
            if value == "(initial)" {
                s.unborn = true;
            } else {
                s.head_oid = Some(value.to_owned());
            }
        }
        "branch.head" => {
            if value == "(detached)" {
                s.detached = true;
            } else {
                s.branch = Some(value.to_owned());
            }
        }
        "branch.upstream" => s.upstream = Some(value.to_owned()),
        "branch.ab" => {
            for part in value.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    s.ahead = n.parse().map_err(|_| format!("bad ahead: {part}"))?;
                } else if let Some(n) = part.strip_prefix('-') {
                    s.behind = n.parse().map_err(|_| format!("bad behind: {part}"))?;
                }
            }
        }
        "stash" => s.stash_count = value.parse().unwrap_or(0),
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_status() {
        let raw = b"# branch.oid 1234567890abcdef\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0# stash 3\0\
1 .M N... 100644 100644 100644 aaa bbb src/a b.rs\0\
1 A. N... 000000 100644 100644 000 ccc new.txt\0\
2 R. N... 100644 100644 100644 ddd eee R100 to name\0from name\0\
u UU N... 100644 100644 100644 100644 h1 h2 h3 conf.txt\0\
? untracked \xc3\xb1.txt\0! target/\0";
        let s = parse_porcelain_v2(raw).unwrap();
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.ahead, s.behind, s.stash_count), (2, 1, 3));
        assert_eq!(s.entries[0].path, "src/a b.rs");
        assert!(s.entries[0].is_unstaged() && !s.entries[0].is_staged());
        assert!(s.entries[1].is_staged());
        assert_eq!(s.entries[2].orig_path.as_deref(), Some("from name"));
        assert_eq!(s.entries[2].path, "to name");
        assert_eq!(s.conflicted(), 1);
        assert_eq!(s.untracked(), 1);
        assert_eq!(s.entries[4].path, "untracked ñ.txt");
        assert!(s.is_dirty());
    }

    #[test]
    fn parses_detached_and_unborn() {
        let s = parse_porcelain_v2(b"# branch.oid (initial)\0# branch.head (detached)\0").unwrap();
        assert!(s.unborn && s.detached && s.branch.is_none());
        assert!(!s.is_dirty());
    }

    #[test]
    fn rejects_truncated_records() {
        assert!(parse_porcelain_v2(b"1 .M N...\0").is_err());
    }
}
