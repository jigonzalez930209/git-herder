//! Parsers for worktrees, submodules, branches, tags, stashes and remotes.
use std::path::PathBuf;

use crate::model::*;

/// `git worktree list --porcelain -z`
pub fn parse_worktrees(bytes: &[u8]) -> Vec<Worktree> {
    let mut out: Vec<Worktree> = Vec::new();
    let mut cur: Option<Worktree> = None;
    for field in bytes.split(|b| *b == 0) {
        let f = String::from_utf8_lossy(field);
        if f.is_empty() {
            if let Some(w) = cur.take() {
                out.push(w);
            }
            continue;
        }
        let (k, v) = f.split_once(' ').unwrap_or((&f, ""));
        let w = cur.get_or_insert_with(Worktree::default);
        match k {
            "worktree" => w.path = PathBuf::from(v),
            "HEAD" => w.head = Some(v.to_owned()),
            "branch" => w.branch = Some(v.strip_prefix("refs/heads/").unwrap_or(v).to_owned()),
            "bare" => w.bare = true,
            "detached" => w.detached = true,
            "locked" => w.locked = true,
            "prunable" => w.prunable = true,
            _ => {}
        }
    }
    if let Some(w) = cur.take() {
        out.push(w);
    }
    if let Some(first) = out.first_mut() {
        first.is_main = true;
    }
    out
}

/// `git submodule status`
pub fn parse_submodules(text: &str) -> Vec<Submodule> {
    text.lines()
        .filter(|l| l.len() > 41)
        .map(|l| {
            let state = match l.as_bytes()[0] {
                b'-' => SubmoduleState::NotInitialized,
                b'+' => SubmoduleState::OutOfSync,
                b'U' => SubmoduleState::Conflict,
                _ => SubmoduleState::UpToDate,
            };
            let rest = l.get(1..).unwrap_or("");
            let (oid, rest) = rest.split_once(' ').unwrap_or((rest, ""));
            let (path, describe) = match rest.rfind(" (") {
                Some(i) if rest.ends_with(')') && i + 2 < rest.len() => {
                    (&rest[..i], Some(rest[i + 2..rest.len() - 1].to_owned()))
                }
                _ => (rest, None),
            };
            Submodule {
                path: path.to_owned(),
                oid: oid.to_owned(),
                state,
                describe,
            }
        })
        .collect()
}

/// Format for `for-each-ref` used by [`parse_branches`].
pub const BRANCH_FORMAT: &str = "--format=%(refname)%1f%(objectname)%1f%(upstream:short)%1f%(upstream:track,nobracket)%1f%(HEAD)%1f%(committerdate:unix)%1f%(contents:subject)%1e";

pub fn parse_branches(text: &str) -> Vec<Branch> {
    let mut v = Vec::new();
    for rec in text.split('\x1e') {
        let rec = rec.trim_start_matches('\n');
        let f: Vec<&str> = rec.split('\x1f').collect();
        if f.len() != 7 {
            continue;
        }
        let full = f[0];
        let (name, is_remote) = if let Some(n) = full.strip_prefix("refs/heads/") {
            (n, false)
        } else if let Some(n) = full.strip_prefix("refs/remotes/") {
            if n.ends_with("/HEAD") {
                continue;
            }
            (n, true)
        } else {
            continue;
        };
        let track = f[3];
        let mut ahead = 0;
        let mut behind = 0;
        for part in track.split(", ") {
            if let Some(n) = part.strip_prefix("ahead ") {
                ahead = n.parse().unwrap_or(0);
            } else if let Some(n) = part.strip_prefix("behind ") {
                behind = n.parse().unwrap_or(0);
            }
        }
        v.push(Branch {
            name: name.to_owned(),
            full_ref: full.to_owned(),
            oid: f[1].to_owned(),
            is_remote,
            is_head: f[4] == "*",
            upstream: (!f[2].is_empty()).then(|| f[2].to_owned()),
            ahead,
            behind,
            upstream_gone: track == "gone",
            committer_time: f[5].parse().unwrap_or(0),
            subject: f[6].to_owned(),
        });
    }
    v
}

pub const TAG_FORMAT: &str =
    "--format=%(refname:short)%1f%(objectname)%1f%(objecttype)%1f%(*objectname)%1f%(contents:subject)%1e";

pub fn parse_tags(text: &str) -> Vec<Tag> {
    text.split('\x1e')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.trim_start_matches('\n').split('\x1f').collect();
            (f.len() == 5).then(|| Tag {
                name: f[0].to_owned(),
                oid: if f[3].is_empty() {
                    f[1].to_owned()
                } else {
                    f[3].to_owned()
                },
                annotated: f[2] == "tag",
                subject: f[4].to_owned(),
            })
        })
        .collect()
}

pub const STASH_FORMAT: &str = "--format=%gd%x1f%H%x1f%ct%x1f%gs%x1e";

pub fn parse_stashes(text: &str) -> Vec<Stash> {
    text.split('\x1e')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.trim_start_matches('\n').split('\x1f').collect();
            if f.len() != 4 {
                return None;
            }
            let index = f[0]
                .trim_start_matches("stash@{")
                .trim_end_matches('}')
                .parse()
                .ok()?;
            Some(Stash {
                index,
                refname: f[0].to_owned(),
                oid: f[1].to_owned(),
                time: f[2].parse().unwrap_or(0),
                message: f[3].to_owned(),
            })
        })
        .collect()
}

/// `git remote -v`
pub fn parse_remotes(text: &str) -> Vec<Remote> {
    let mut v: Vec<Remote> = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once('\t') else {
            continue;
        };
        let Some((url, kind)) = rest.rsplit_once(' ') else {
            continue;
        };
        let r = match v.iter_mut().find(|r| r.name == name) {
            Some(r) => r,
            None => {
                v.push(Remote {
                    name: name.to_owned(),
                    fetch_url: String::new(),
                    push_url: String::new(),
                });
                v.last_mut().expect("just pushed")
            }
        };
        if kind == "(fetch)" {
            r.fetch_url = url.to_owned();
        } else {
            r.push_url = url.to_owned();
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worktrees() {
        let raw = b"worktree /r\0HEAD abc\0branch refs/heads/main\0\0worktree /r-wt\0HEAD def\0detached\0locked\0\0";
        let w = parse_worktrees(raw);
        assert_eq!(w.len(), 2);
        assert!(w[0].is_main && w[0].branch.as_deref() == Some("main"));
        assert!(w[1].detached && w[1].locked && !w[1].is_main);
    }
    #[test]
    fn submodules() {
        let o = "a".repeat(40);
        let s = parse_submodules(&format!(
            " {o} libs/x (v1.0)\n-{o} libs/y\n+{o} z z (heads/main)\n"
        ));
        assert_eq!(s[0].describe.as_deref(), Some("v1.0"));
        assert_eq!(s[1].state, SubmoduleState::NotInitialized);
        assert_eq!(s[2].path, "z z");
        assert_eq!(s[2].state, SubmoduleState::OutOfSync);
    }
    #[test]
    fn branches_tags_stashes_remotes() {
        let b = parse_branches(
            "refs/heads/main\x1fabc\x1forigin/main\x1fahead 2, behind 1\x1f*\x1f10\x1fmsg\x1e\nrefs/heads/old\x1fdef\x1forigin/old\x1fgone\x1f \x1f5\x1fx\x1e\nrefs/remotes/origin/HEAD\x1fabc\x1f\x1f\x1f \x1f1\x1f\x1e",
        );
        assert_eq!(b.len(), 2);
        assert!(b[0].is_head && b[0].ahead == 2 && b[0].behind == 1);
        assert!(b[1].upstream_gone);
        let t = parse_tags("v1\x1fT\x1ftag\x1fC\x1fRelease\x1e\nv0\x1fC0\x1fcommit\x1f\x1finit\x1e");
        assert!(t[0].annotated && t[0].oid == "C");
        assert!(!t[1].annotated);
        let s = parse_stashes("stash@{0}\x1fabc\x1f5\x1fWIP on main: x\x1e\n");
        assert_eq!(s[0].index, 0);
        let r = parse_remotes(
            "origin\tgit@x:a.git (fetch)\norigin\tgit@x:a.git (push)\nlocal\t/tmp/my repos/a.git (fetch)\n",
        );
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].push_url, "git@x:a.git");
        assert_eq!(r[1].fetch_url, "/tmp/my repos/a.git");
    }
}
