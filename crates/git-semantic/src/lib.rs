//! Code-aware history for Git Herder: symbols of a file with tree-sitter (Rust, Python,
//! JavaScript, TypeScript, Go, Java, C#) and semantic diffs — moves, renames, signature
//! changes and formatting-only edits instead of red and green lines. Pure: no Git here;
//! the app feeds file versions and caches results by blob id.
mod diff;
mod symbols;

pub use diff::{Change, FileChanges, Version, diff_files, diff_parsed, diff_symbols};
pub use symbols::{Lang, Symbol, SymbolKind, symbols};

/// What happened to one symbol in one commit (for its timeline).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Created,
    /// Logic changed (and whether the signature did).
    Changed {
        signature: bool,
    },
    /// Whitespace or comments only.
    Reformatted,
    Deleted,
}

/// What happened to `name` between two versions of a file (`None` = untouched).
pub fn event(old: &[Symbol], new: &[Symbol], name: &str) -> Option<Event> {
    let o = old.iter().find(|s| s.name == name);
    let n = new.iter().find(|s| s.name == name);
    match (o, n) {
        (None, Some(_)) => Some(Event::Created),
        (Some(_), None) => Some(Event::Deleted),
        (Some(a), Some(b)) if a.text == b.text => None,
        (Some(a), Some(b)) if a.logic == b.logic => Some(Event::Reformatted),
        (Some(a), Some(b)) => Some(Event::Changed {
            signature: a.signature != b.signature,
        }),
        (None, None) => None,
    }
}
