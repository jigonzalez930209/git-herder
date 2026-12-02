//! Semantic diff: what happened to each function / type between two versions of the
//! files of a change — added, removed, signature changed, body changed, formatting only,
//! renamed (same logic, new name) or moved to another file.
use std::collections::{HashMap, HashSet};

use crate::symbols::{Lang, Symbol, SymbolKind, symbols};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Added {
        name: String,
    },
    Removed {
        name: String,
    },
    /// Signature and / or logic changed.
    Modified {
        name: String,
        signature: bool,
        body: bool,
    },
    /// Only whitespace or comments changed.
    FormatOnly {
        name: String,
    },
    /// Same logic under a new name.
    Renamed {
        from: String,
        to: String,
    },
    /// Removed here, the same symbol (name or logic) added in another file.
    MovedTo {
        name: String,
        file: String,
    },
    MovedFrom {
        name: String,
        file: String,
    },
}

/// The semantic changes of one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChanges {
    pub path: String,
    pub changes: Vec<Change>,
}

/// One changed file: path, old and new contents (`None` = absent).
pub struct Version<'a> {
    pub path: &'a str,
    pub old: Option<&'a str>,
    pub new: Option<&'a str>,
}

type Key = (String, SymbolKind);
/// A file's path, old and new symbols, and its changes.
type Parsed = (String, Vec<Symbol>, Vec<Symbol>, Vec<Change>);

fn index(v: Vec<Symbol>) -> HashMap<Key, Symbol> {
    // Rust: `struct P` and `impl P` share a name; the kind tells them apart.
    v.into_iter().map(|s| ((s.name.clone(), s.kind), s)).collect()
}

/// Changes between two versions of one file.
pub fn diff_symbols(old: &[Symbol], new: &[Symbol]) -> Vec<Change> {
    let o = index(old.to_vec());
    let n = index(new.to_vec());
    let mut out = Vec::new();
    let mut added: Vec<&Symbol> = Vec::new();
    let mut removed: Vec<&Symbol> = Vec::new();
    for (k, s) in &n {
        match o.get(k) {
            None => added.push(s),
            Some(p) if p.text == s.text => {}
            Some(p) if p.logic == s.logic => out.push(Change::FormatOnly { name: s.name.clone() }),
            Some(p) => out.push(Change::Modified {
                name: s.name.clone(),
                signature: p.signature != s.signature,
                body: true,
            }),
        }
    }
    for (k, s) in &o {
        if !n.contains_key(k) {
            removed.push(s);
        }
    }
    // Renames: a removed and an added symbol of the same kind with the same logic once
    // the name is taken out of the comparison (bodies identical).
    let mut used = HashSet::new();
    for r in &removed {
        if let Some(a) = added.iter().find(|a| {
            a.kind == r.kind
                && !used.contains(&a.name)
                && a.signature.replace(last(&a.name), "") == r.signature.replace(last(&r.name), "")
                && body_equal(r, a)
        }) {
            used.insert(a.name.clone());
            out.push(Change::Renamed {
                from: r.name.clone(),
                to: a.name.clone(),
            });
            continue;
        }
        out.push(Change::Removed { name: r.name.clone() });
    }
    for a in added.into_iter().filter(|a| !used.contains(&a.name)) {
        out.push(Change::Added { name: a.name.clone() });
    }
    out.sort_by_key(order);
    out
}

fn last(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

/// Bodies equal apart from the name (the logic hash covers the name token too, so it
/// is compared on the line count and signature shape instead — conservative).
fn body_equal(a: &Symbol, b: &Symbol) -> bool {
    a.end_line - a.start_line == b.end_line - b.start_line && a.body_logic == b.body_logic
}

fn order(c: &Change) -> (u8, String) {
    match c {
        Change::MovedFrom { name, .. } => (0, name.clone()),
        Change::Added { name } => (1, name.clone()),
        Change::Renamed { to, .. } => (2, to.clone()),
        Change::Modified { name, .. } => (3, name.clone()),
        Change::FormatOnly { name } => (4, name.clone()),
        Change::MovedTo { name, .. } => (5, name.clone()),
        Change::Removed { name } => (6, name.clone()),
    }
}

/// Changes of a whole change set, with moves across files resolved (a symbol removed
/// from one file and added, same last name and logic, to another). Unsupported
/// languages are left out (the line diff covers them).
pub fn diff_files(files: &[Version<'_>]) -> Vec<FileChanges> {
    let parse = |p: &str, s: Option<&str>| match (Lang::from_path(p), s) {
        (Some(l), Some(src)) => symbols(l, src),
        _ => Vec::new(),
    };
    diff_parsed(
        files
            .iter()
            .filter(|f| Lang::from_path(f.path).is_some())
            .map(|f| (f.path.to_owned(), parse(f.path, f.old), parse(f.path, f.new)))
            .collect(),
    )
}

/// [`diff_files`] on already parsed versions: (path, old symbols, new symbols).
pub fn diff_parsed(files: Vec<(String, Vec<Symbol>, Vec<Symbol>)>) -> Vec<FileChanges> {
    let mut per: Vec<Parsed> = files
        .into_iter()
        .map(|(p, o, n)| {
            let c = diff_symbols(&o, &n);
            (p, o, n, c)
        })
        .collect();
    // Removed in A + added in B with the same last name and body: a move.
    let mut moves: Vec<(usize, String, usize, String)> = Vec::new();
    for (i, (_, old_i, _, ci)) in per.iter().enumerate() {
        for name in ci.iter().filter_map(|c| match c {
            Change::Removed { name } => Some(name),
            _ => None,
        }) {
            let Some(src) = old_i.iter().find(|s| &s.name == name) else {
                continue;
            };
            for (j, (_, _, new_j, cj)) in per.iter().enumerate() {
                if i == j {
                    continue;
                }
                let target = cj.iter().find_map(|c| match c {
                    Change::Added { name: a }
                        if last(a) == last(name)
                            && new_j
                                .iter()
                                .any(|s| &s.name == a && s.body_logic == src.body_logic) =>
                    {
                        Some(a.clone())
                    }
                    _ => None,
                });
                if let Some(a) = target {
                    moves.push((i, name.clone(), j, a));
                    break;
                }
            }
        }
    }
    for (i, from_name, j, to_name) in moves {
        let (pi, pj) = (per[i].0.clone(), per[j].0.clone());
        per[i]
            .3
            .retain(|c| !matches!(c, Change::Removed { name } if *name == from_name));
        per[i].3.push(Change::MovedTo {
            name: from_name,
            file: pj,
        });
        per[j]
            .3
            .retain(|c| !matches!(c, Change::Added { name } if *name == to_name));
        per[j].3.push(Change::MovedFrom {
            name: to_name,
            file: pi,
        });
    }
    per.into_iter()
        .filter(|p| !p.3.is_empty())
        .map(|(path, _, _, mut changes)| {
            changes.sort_by_key(order);
            FileChanges { path, changes }
        })
        .collect()
}
