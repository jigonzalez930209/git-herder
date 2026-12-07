//! Unified diff parsing, partial (hunk/line) patch construction and intra-line diffs.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    /// `\ No newline at end of file`
    NoNewline,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: LineKind,
    pub content: String,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hunk {
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    Copied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDiff {
    pub old_path: String,
    pub new_path: String,
    pub status: FileStatus,
    pub binary: bool,
    pub old_mode: Option<String>,
    pub new_mode: Option<String>,
    pub similarity: Option<u32>,
    /// Raw header lines (`diff --git`, `index`, `---`, `+++`...), needed to rebuild patches.
    pub header: Vec<String>,
    pub hunks: Vec<Hunk>,
}

impl FileDiff {
    pub fn path(&self) -> &str {
        if self.status == FileStatus::Deleted {
            &self.old_path
        } else {
            &self.new_path
        }
    }
    pub fn stats(&self) -> (usize, usize) {
        let mut add = 0;
        let mut del = 0;
        for l in self.hunks.iter().flat_map(|h| &h.lines) {
            match l.kind {
                LineKind::Added => add += 1,
                LineKind::Removed => del += 1,
                _ => {}
            }
        }
        (add, del)
    }
}

fn unquote(path: &str) -> String {
    // Git C-quotes paths with special characters: "a\tb" ; with core.quotepath=false
    // only control chars, quotes and backslashes are escaped.
    let Some(inner) = path.strip_prefix('"').and_then(|p| p.strip_suffix('"')) else {
        return path.to_owned();
    };
    let mut bytes = Vec::new();
    let mut it = inner.bytes().peekable();
    while let Some(b) = it.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        match it.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(b'r') => bytes.push(b'\r'),
            Some(b'"') => bytes.push(b'"'),
            Some(b'\\') => bytes.push(b'\\'),
            Some(d @ b'0'..=b'7') => {
                let mut v = (d - b'0') as u32;
                for _ in 0..2 {
                    if let Some(&n @ b'0'..=b'7') = it.peek() {
                        v = v * 8 + (n - b'0') as u32;
                        it.next();
                    }
                }
                bytes.push(v as u8);
            }
            Some(o) => bytes.push(o),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn strip_ab(p: &str) -> String {
    let p = unquote(p.trim_end_matches('\t'));
    p.strip_prefix("a/")
        .or_else(|| p.strip_prefix("b/"))
        .map(str::to_owned)
        .unwrap_or(p)
}

fn parse_range(s: &str) -> (u32, u32) {
    let s = &s[1..];
    match s.split_once(',') {
        Some((a, b)) => (a.parse().unwrap_or(0), b.parse().unwrap_or(0)),
        None => (s.parse().unwrap_or(0), 1),
    }
}

/// Parse the output of `git diff` / `git show` (without colour, with `--no-ext-diff`).
pub fn parse_diff(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    let mut old_no = 0;
    let mut new_no = 0;
    for line in text.split('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            let (a, b) = split_git_header(rest);
            files.push(FileDiff {
                old_path: a.clone(),
                new_path: b,
                status: FileStatus::Modified,
                binary: false,
                old_mode: None,
                new_mode: None,
                similarity: None,
                header: vec![line.to_owned()],
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else { continue };
        if file.hunks.is_empty() && !line.starts_with("@@") {
            if line.is_empty() {
                continue;
            }
            file.header.push(line.to_owned());
            if let Some(m) = line.strip_prefix("new file mode ") {
                file.status = FileStatus::Added;
                file.new_mode = Some(m.to_owned());
            } else if let Some(m) = line.strip_prefix("deleted file mode ") {
                file.status = FileStatus::Deleted;
                file.old_mode = Some(m.to_owned());
            } else if let Some(m) = line.strip_prefix("old mode ") {
                file.old_mode = Some(m.to_owned());
            } else if let Some(m) = line.strip_prefix("new mode ") {
                file.new_mode = Some(m.to_owned());
            } else if let Some(p) = line.strip_prefix("rename from ") {
                file.status = FileStatus::Renamed;
                file.old_path = unquote(p);
            } else if let Some(p) = line.strip_prefix("rename to ") {
                file.new_path = unquote(p);
            } else if let Some(p) = line.strip_prefix("copy from ") {
                file.status = FileStatus::Copied;
                file.old_path = unquote(p);
            } else if let Some(p) = line.strip_prefix("copy to ") {
                file.new_path = unquote(p);
            } else if let Some(s) = line.strip_prefix("similarity index ") {
                file.similarity = s.trim_end_matches('%').parse().ok();
            } else if line.starts_with("Binary files ") || line == "GIT binary patch" {
                file.binary = true;
            } else if let Some(p) = line.strip_prefix("--- ") {
                if p != "/dev/null" {
                    file.old_path = strip_ab(p);
                }
            } else if let Some(p) = line.strip_prefix("+++ ")
                && p != "/dev/null"
            {
                file.new_path = strip_ab(p);
            }
            continue;
        }
        if line.starts_with("@@") {
            let mut parts = line.split(' ');
            parts.next();
            let (os, ol) = parts.next().map(parse_range).unwrap_or((0, 0));
            let (ns, nl) = parts.next().map(parse_range).unwrap_or((0, 0));
            old_no = os;
            new_no = ns;
            file.hunks.push(Hunk {
                header: line.to_owned(),
                old_start: os,
                old_lines: ol,
                new_start: ns,
                new_lines: nl,
                lines: Vec::new(),
            });
            continue;
        }
        let Some(hunk) = file.hunks.last_mut() else {
            continue;
        };
        let (kind, content) = match line.as_bytes().first() {
            Some(b'+') => (LineKind::Added, &line[1..]),
            Some(b'-') => (LineKind::Removed, &line[1..]),
            Some(b' ') => (LineKind::Context, &line[1..]),
            Some(b'\\') => (LineKind::NoNewline, line),
            _ => continue,
        };
        let (o, n) = match kind {
            LineKind::Added => {
                new_no += 1;
                (None, Some(new_no - 1))
            }
            LineKind::Removed => {
                old_no += 1;
                (Some(old_no - 1), None)
            }
            LineKind::Context => {
                old_no += 1;
                new_no += 1;
                (Some(old_no - 1), Some(new_no - 1))
            }
            LineKind::NoNewline => (None, None),
        };
        hunk.lines.push(DiffLine {
            kind,
            content: content.to_owned(),
            old_no: o,
            new_no: n,
        });
    }
    files
}

fn split_git_header(rest: &str) -> (String, String) {
    if rest.starts_with('"') {
        let (b, mut i) = (rest.as_bytes(), 1);
        while i < b.len() {
            if b[i] == b'\\' {
                i += 2;
            } else if b[i] == b'"' && b.get(i + 1) == Some(&b' ') {
                return (strip_ab(&rest[..=i]), strip_ab(&rest[i + 2..]));
            } else {
                i += 1;
            }
        }
    }
    // Unquoted: "a/x b/x" - paths are equal for non-renames; split in the middle.
    if let Some(idx) = rest.find(" b/") {
        let mid = rest.len() / 2;
        let idx = rest
            .match_indices(" b/")
            .map(|(i, _)| i)
            .min_by_key(|i| i.abs_diff(mid))
            .unwrap_or(idx);
        return (strip_ab(&rest[..idx]), strip_ab(&rest[idx + 1..]));
    }
    (rest.to_owned(), rest.to_owned())
}

/// Build a patch applying only `selected` lines (indices into `hunk.lines`) of one hunk.
///
/// * `reverse == false`: the patch is applied to the **index** (staging from a
///   working-tree diff). Unselected additions are dropped; unselected removals become context.
/// * `reverse == true`: the patch is applied with `git apply --cached -R` (unstaging from a
///   staged diff). Unselected removals are dropped; unselected additions become context.
pub fn build_partial_patch(
    file: &FileDiff,
    hunk_index: usize,
    selected: &BTreeSet<usize>,
    reverse: bool,
) -> Option<String> {
    let hunk = file.hunks.get(hunk_index)?;
    let mut body = Vec::new();
    let mut old_count = 0u32;
    let mut new_count = 0u32;
    let mut any = false;
    let mut prev_kept = true;
    for (i, l) in hunk.lines.iter().enumerate() {
        let sel = selected.contains(&i);
        match l.kind {
            LineKind::Context => {
                body.push(format!(" {}", l.content));
                old_count += 1;
                new_count += 1;
                prev_kept = true;
            }
            LineKind::Added => {
                if sel {
                    body.push(format!("+{}", l.content));
                    new_count += 1;
                    any = true;
                    prev_kept = true;
                } else if reverse {
                    body.push(format!(" {}", l.content));
                    old_count += 1;
                    new_count += 1;
                    prev_kept = true;
                } else {
                    prev_kept = false;
                }
            }
            LineKind::Removed => {
                if sel {
                    body.push(format!("-{}", l.content));
                    old_count += 1;
                    any = true;
                    prev_kept = true;
                } else if !reverse {
                    body.push(format!(" {}", l.content));
                    old_count += 1;
                    new_count += 1;
                    prev_kept = true;
                } else {
                    prev_kept = false;
                }
            }
            LineKind::NoNewline => {
                if prev_kept {
                    body.push(l.content.clone());
                }
            }
        }
    }
    if !any {
        return None;
    }
    let mut out = String::new();
    for h in &file.header {
        if h.starts_with("diff --git")
            || h.starts_with("--- ")
            || h.starts_with("+++ ")
            || h.starts_with("new file mode")
            || h.starts_with("deleted file mode")
            || h.starts_with("old mode")
            || h.starts_with("new mode")
        {
            out.push_str(h);
            out.push('\n');
        }
    }
    out.push_str(&format!(
        "@@ -{},{} +{},{} @@\n",
        hunk.old_start, old_count, hunk.new_start, new_count
    ));
    for l in body {
        out.push_str(&l);
        out.push('\n');
    }
    Some(out)
}

/// Patch for a whole hunk.
pub fn build_hunk_patch(file: &FileDiff, hunk_index: usize, reverse: bool) -> Option<String> {
    let hunk = file.hunks.get(hunk_index)?;
    let all = (0..hunk.lines.len()).collect();
    build_partial_patch(file, hunk_index, &all, reverse)
}

/// A span inside a line for word-level highlighting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub text: String,
    pub changed: bool,
}

/// Word-level diff between a removed and an added line.
pub fn word_diff(old: &str, new: &str) -> (Vec<Span>, Vec<Span>) {
    use similar::{ChangeTag, TextDiff};
    let diff = TextDiff::from_words(old, new);
    let mut a: Vec<Span> = Vec::new();
    let mut b: Vec<Span> = Vec::new();
    fn push(v: &mut Vec<Span>, text: &str, changed: bool) {
        match v.last_mut() {
            Some(last) if last.changed == changed => last.text.push_str(text),
            _ => v.push(Span {
                text: text.to_owned(),
                changed,
            }),
        }
    }
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Equal => {
                push(&mut a, change.value(), false);
                push(&mut b, change.value(), false);
            }
            ChangeTag::Delete => push(&mut a, change.value(), true),
            ChangeTag::Insert => push(&mut b, change.value(), true),
        }
    }
    (a, b)
}

/// Pair removed/added lines of a hunk for side-by-side rendering.
pub fn side_by_side(h: &Hunk) -> Vec<(Option<&DiffLine>, Option<&DiffLine>)> {
    let mut rows = Vec::new();
    let mut i = 0;
    while i < h.lines.len() {
        let l = &h.lines[i];
        match l.kind {
            LineKind::Context => {
                rows.push((Some(l), Some(l)));
                i += 1;
            }
            LineKind::NoNewline => i += 1,
            _ => {
                let mut rem = Vec::new();
                let mut add = Vec::new();
                while i < h.lines.len() && h.lines[i].kind == LineKind::Removed {
                    rem.push(&h.lines[i]);
                    i += 1;
                }
                while i < h.lines.len() && h.lines[i].kind == LineKind::Added {
                    add.push(&h.lines[i]);
                    i += 1;
                }
                if rem.is_empty() && add.is_empty() {
                    i += 1;
                }
                for k in 0..rem.len().max(add.len()) {
                    rows.push((rem.get(k).copied(), add.get(k).copied()));
                }
            }
        }
    }
    rows
}

#[cfg(test)]
#[path = "diff_tests.rs"]
mod tests;
