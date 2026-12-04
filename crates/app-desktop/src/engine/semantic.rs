//! Semantic Git on the scheduler: symbols parsed with tree-sitter and cached by blob id;
//! a commit's semantic summary (moves, renames, signature changes, reformats); a file's
//! symbols with their churn, semantic blame and timeline.
use std::collections::HashMap;
use std::sync::Arc;

use git_core::repo::FileRevision;
use git_semantic::{Event, FileChanges, Lang, Symbol};

use super::*;

/// Symbols per blob id (a blob never changes).
pub type SymbolCache = Arc<parking_lot::Mutex<HashMap<String, Arc<Vec<Symbol>>>>>;
const CACHE_MAX: usize = 4_000;
/// Changed files summarised per commit, at most.
const MAX_FILES: usize = 40;
/// Commits of a file's history looked at.
pub const HISTORY_DEPTH: usize = 200;

/// Symbols of `path` at `rev` (empty if absent or unsupported).
fn parsed(repo: &Repo, cache: &SymbolCache, rev: &str, path: &str, c: &CancelToken) -> Arc<Vec<Symbol>> {
    let Some(lang) = Lang::from_path(path) else {
        return Arc::default();
    };
    let Ok(Some(blob)) = repo.blob_oid(rev, path, c) else {
        return Arc::default();
    };
    if let Some(s) = cache.lock().get(&blob) {
        return s.clone();
    }
    let src = repo.show_file(rev, path, c).unwrap_or_default();
    let syms = Arc::new(git_semantic::symbols(lang, &String::from_utf8_lossy(&src)));
    let mut m = cache.lock();
    if m.len() >= CACHE_MAX {
        m.clear();
    }
    m.insert(blob, syms.clone());
    syms
}

/// One step in a symbol's life.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SymbolStep {
    pub rev: FileRevision,
    pub event: Event,
    /// When created here: the file it came from (moved in this commit).
    pub moved_from: Option<String>,
}

/// A file's symbols at HEAD, each with its history.
#[derive(Clone, Debug, Default)]
pub struct FileSymbols {
    pub path: String,
    pub symbols: Vec<(Symbol, Vec<SymbolStep>)>,
}

impl FileSymbols {
    /// Commits that changed a symbol's logic (formatting and moves excluded).
    pub fn churn(steps: &[SymbolStep]) -> usize {
        steps
            .iter()
            .filter(|s| matches!(s.event, Event::Changed { .. }))
            .count()
    }
    /// Semantic blame: the last commit that changed the logic (or created it).
    pub fn blame(steps: &[SymbolStep]) -> Option<&SymbolStep> {
        steps
            .iter()
            .find(|s| matches!(s.event, Event::Changed { .. } | Event::Created))
    }
}

impl Engine {
    pub fn semantic_commit(&self, id: ProjectId, path: &Path, oid: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Semantic(id, oid, Err(e)));
        };
        let cache = self.symbols.clone();
        self.submit(
            Some(id),
            Priority::P2,
            Some(format!("semantic:{id}")),
            format!("semantic diff {}", &oid[..oid.len().min(7)]),
            move |c| {
                let r = (|| {
                    let paths = repo.commit_paths(&oid, c).map_err(err)?;
                    let parent = format!("{oid}^");
                    let files: Vec<(String, Vec<Symbol>, Vec<Symbol>)> = paths
                        .into_iter()
                        .filter(|p| Lang::from_path(p).is_some())
                        .take(MAX_FILES)
                        .map(|p| {
                            let old = parsed(&repo, &cache, &parent, &p, c);
                            let new = parsed(&repo, &cache, &oid, &p, c);
                            (p, old.to_vec(), new.to_vec())
                        })
                        .collect();
                    Ok::<Vec<FileChanges>, String>(git_semantic::diff_parsed(files))
                })();
                Job::Semantic(id, oid, r)
            },
        );
    }

    pub fn file_symbols(&self, id: ProjectId, path: &Path, file: String) {
        let Some(repo) = self.repo(path) else {
            return self.needs_git(id, move |e| Job::Symbols(id, Err(e)));
        };
        let cache = self.symbols.clone();
        self.submit(
            Some(id),
            Priority::P2,
            Some(format!("symbols:{id}")),
            format!("symbols {file}"),
            move |c| {
                let r = (|| {
                    let revs = repo.file_log(&file, HISTORY_DEPTH, c).map_err(err)?;
                    let head = parsed(&repo, &cache, "HEAD", &file, c);
                    let mut out: Vec<(Symbol, Vec<SymbolStep>)> =
                        head.iter().map(|s| (s.clone(), Vec::new())).collect();
                    // Newest first: each revision against the next older one.
                    for (i, rev) in revs.iter().enumerate() {
                        if c.is_cancelled() {
                            return Err("cancelled".to_owned());
                        }
                        let after = parsed(&repo, &cache, &rev.oid, &rev.path, c);
                        let before = match revs.get(i + 1) {
                            Some(older) => parsed(&repo, &cache, &older.oid, &older.path, c),
                            None => Arc::default(),
                        };
                        for (sym, steps) in out.iter_mut() {
                            let Some(event) = git_semantic::event(&before, &after, &sym.name) else {
                                continue;
                            };
                            // Created here: was it moved in from another file of this commit?
                            let moved_from = if event == Event::Created {
                                let src = after.iter().find(|s| s.name == sym.name).map(|s| s.body_logic);
                                repo.commit_paths(&rev.oid, c).ok().and_then(|paths| {
                                    paths
                                        .into_iter()
                                        .filter(|p| *p != rev.path && Lang::from_path(p).is_some())
                                        .find(|p| {
                                            parsed(&repo, &cache, &format!("{}^", rev.oid), p, c).iter().any(
                                                |s| {
                                                    Some(s.body_logic) == src
                                                        && s.name.rsplit("::").next()
                                                            == sym.name.rsplit("::").next()
                                                },
                                            )
                                        })
                                })
                            } else {
                                None
                            };
                            steps.push(SymbolStep {
                                rev: rev.clone(),
                                event,
                                moved_from,
                            });
                        }
                    }
                    Ok(FileSymbols {
                        path: file.clone(),
                        symbols: out,
                    })
                })();
                Job::Symbols(id, r)
            },
        );
    }
}
