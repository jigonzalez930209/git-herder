//! One file pair as `git diff` prints it (`diff.c: builtin_diff`, `fill_metainfo`,
//! `xdiff/xemit.c`): the same header lines, the same hunks (Myers with Git's slider
//! heuristics, 3 lines of context), the same function name after `@@`.
use gix::ObjectId;
use gix::diff::blob::{Algorithm, Diff, InternedInput};

use super::indent::{Positional, indent, is_space};

/// One side of a pair. `mode == 0`: the side does not exist (added / deleted file).
#[derive(Clone, Debug)]
pub(super) struct Spec {
    pub path: String,
    pub mode: u32,
    pub oid: ObjectId,
    pub data: Vec<u8>,
}

impl Spec {
    pub fn valid(&self) -> bool {
        self.mode != 0
    }
    pub fn absent(path: &str) -> Self {
        Spec {
            path: path.to_owned(),
            mode: 0,
            oid: ObjectId::null(gix::hash::Kind::Sha1),
            data: Vec::new(),
        }
    }
}

/// How the pair is printed.
pub(super) struct Style<'a> {
    /// `index` line abbreviation.
    pub abbrev: &'a dyn Fn(&ObjectId) -> String,
    /// Paths with bytes ≥ 0x80 quoted (`core.quotePath`).
    pub quote_fully: bool,
    /// The `diff` attribute: `Some(true)` (`-diff`, `binary`) always binary,
    /// `Some(false)` (`diff`) always text.
    pub forced_binary: Option<bool>,
    pub context: usize,
    /// `-w`: lines compared without any white space.
    pub ignore_ws: bool,
}

const MAX_SCORE: u64 = 60000;
pub(super) const S_IFMT: u32 = 0o170000;

/// `quote.c: quote_c_style` (with or without the surrounding quotes).
fn needs_quote(b: u8, fully: bool) -> bool {
    b < 0x20 || b == b'"' || b == b'\\' || b == 0x7f || (fully && b >= 0x80)
}

fn quote_body(s: &[u8], fully: bool, out: &mut Vec<u8>) {
    for &b in s {
        if !needs_quote(b, fully) {
            out.push(b);
            continue;
        }
        out.push(b'\\');
        match b {
            7 => out.push(b'a'),
            8 => out.push(b'b'),
            9 => out.push(b't'),
            10 => out.push(b'n'),
            11 => out.push(b'v'),
            12 => out.push(b'f'),
            13 => out.push(b'r'),
            b'"' => out.push(b'"'),
            b'\\' => out.push(b'\\'),
            _ => out.extend_from_slice(format!("{:03o}", b).as_bytes()),
        }
    }
}

fn quote(name: &str, fully: bool) -> String {
    let b = name.as_bytes();
    if !b.iter().any(|&c| needs_quote(c, fully)) {
        return name.to_owned();
    }
    let mut out = vec![b'"'];
    quote_body(b, fully, &mut out);
    out.push(b'"');
    String::from_utf8_lossy(&out).into_owned()
}

/// `quote_two_c_style`: prefix and path quoted together.
fn quote_two(prefix: &str, path: &str, fully: bool) -> String {
    let all = format!("{prefix}{path}");
    quote(&all, fully)
}

/// `buffer_is_binary`: a NUL in the first 8000 bytes.
pub(super) fn is_binary(data: &[u8]) -> bool {
    data[..data.len().min(8000)].contains(&0)
}

/// Appends the patch of one pair to `out`. `score`: rename score (0..=60000).
pub(super) fn emit(one: &Spec, two: &Spec, score: Option<u64>, st: &Style<'_>, out: &mut String) {
    let fully = st.quote_fully;
    let (name_a, name_b) = (
        if one.valid() { &one.path } else { &two.path },
        if two.valid() { &two.path } else { &one.path },
    );
    let a_one = quote_two("a/", name_a, fully);
    let b_two = quote_two("b/", name_b, fully);
    let lbl0 = if one.valid() {
        a_one.clone()
    } else {
        "/dev/null".to_owned()
    };
    let lbl1 = if two.valid() {
        b_two.clone()
    } else {
        "/dev/null".to_owned()
    };

    // fill_metainfo
    let mut meta = String::new();
    let mut must_show = false;
    if let Some(s) = score {
        must_show = true;
        meta.push_str(&format!("similarity index {}%\n", s * 100 / MAX_SCORE));
        meta.push_str(&format!("rename from {}\n", quote(&one.path, fully)));
        meta.push_str(&format!("rename to {}\n", quote(&two.path, fully)));
    }
    if one.oid != two.oid {
        meta.push_str(&format!(
            "index {}..{}",
            (st.abbrev)(&one.oid),
            (st.abbrev)(&two.oid)
        ));
        if one.mode == two.mode {
            meta.push_str(&format!(" {:06o}", one.mode));
        }
        meta.push('\n');
    }

    let mut header = format!("diff --git {a_one} {b_two}\n");
    if !one.valid() {
        header.push_str(&format!("new file mode {:06o}\n", two.mode));
        header.push_str(&meta);
        must_show = true;
    } else if !two.valid() {
        header.push_str(&format!("deleted file mode {:06o}\n", one.mode));
        header.push_str(&meta);
        must_show = true;
    } else {
        if one.mode != two.mode {
            header.push_str(&format!("old mode {:06o}\nnew mode {:06o}\n", one.mode, two.mode));
            must_show = true;
        }
        header.push_str(&meta);
        // No content diff between different kinds of objects.
        if (one.mode ^ two.mode) & S_IFMT != 0 {
            if must_show {
                out.push_str(&header);
            }
            return;
        }
    }

    let binary = st
        .forced_binary
        .unwrap_or_else(|| is_binary(&one.data) || is_binary(&two.data));
    if binary {
        if one.data == two.data {
            if must_show {
                out.push_str(&header);
            }
            return;
        }
        out.push_str(&header);
        out.push_str(&format!("Binary files {lbl0} and {lbl1} differ\n"));
        return;
    }
    let hunks = hunks(&one.data, &two.data, st.context, st.ignore_ws);
    if hunks.is_empty() {
        if must_show {
            out.push_str(&header);
        }
        return;
    }
    out.push_str(&header);
    let tab = |l: &str| if l.contains(' ') { "\t" } else { "" };
    out.push_str(&format!("--- {lbl0}{}\n+++ {lbl1}{}\n", tab(&lbl0), tab(&lbl1)));
    out.push_str(&hunks);
}

/// Lines with their terminators.
fn lines(data: &[u8]) -> Vec<&[u8]> {
    data.split_inclusive(|&b| b == b'\n').collect()
}

/// A change: `i1..i1+chg1` in the old file replaced by `i2..i2+chg2` in the new one.
#[derive(Clone, Copy, Debug)]
struct Change {
    i1: usize,
    chg1: usize,
    i2: usize,
    chg2: usize,
}

/// `xdl_emit_diff` without ignorable changes or function context.
fn hunks(a: &[u8], b: &[u8], ctx: usize, ignore_ws: bool) -> String {
    let (la, lb) = (lines(a), lines(b));
    // What makes two lines equal: all their bytes, or (-w) their non-space bytes.
    let key = |l: &&[u8]| -> Vec<u8> {
        if ignore_ws {
            l.iter().copied().filter(|&c| !is_space(c)).collect()
        } else {
            l.to_vec()
        }
    };
    let mut input: InternedInput<Vec<u8>> = InternedInput::default();
    input.update_before(la.iter().map(key));
    input.update_after(lb.iter().map(key));
    let mut d = Diff::compute(Algorithm::Myers, &input);
    let (ia, ib): (Vec<i32>, Vec<i32>) = (
        la.iter().map(|l| indent(l)).collect(),
        lb.iter().map(|l| indent(l)).collect(),
    );
    d.postprocess_with_heuristic(
        &input,
        Positional {
            before_tokens: input.before.as_ptr(),
            before: &ia,
            after: &ib,
        },
    );
    let changes: Vec<Change> = d
        .hunks()
        .map(|h| Change {
            i1: h.before.start as usize,
            chg1: h.before.len(),
            i2: h.after.start as usize,
            chg2: h.after.len(),
        })
        .collect();
    let mut out = String::new();
    let mut func: Vec<u8> = Vec::new();
    let mut funclineprev: i64 = -1;
    let mut i = 0;
    while i < changes.len() {
        // xdl_get_hunk: merge changes closer than 2 * ctx.
        let mut j = i;
        while j + 1 < changes.len() && changes[j + 1].i1 - (changes[j].i1 + changes[j].chg1) <= 2 * ctx {
            j += 1;
        }
        let (first, last) = (changes[i], changes[j]);
        let s1 = first.i1.saturating_sub(ctx);
        let s2 = first.i2.saturating_sub(ctx);
        let lctx = ctx
            .min(la.len() - (last.i1 + last.chg1))
            .min(lb.len() - (last.i2 + last.chg2));
        let e1 = last.i1 + last.chg1 + lctx;
        let e2 = last.i2 + last.chg2 + lctx;
        // Function line: searched upwards from the line before the hunk, down to where
        // the previous search started; kept from the previous hunk when not found.
        let start = s1 as i64 - 1;
        let mut l = start;
        while l != funclineprev && l >= 0 {
            if let Some(f) = def_ff(la[l as usize]) {
                func = f;
                break;
            }
            l -= 1;
        }
        funclineprev = start;
        out.push_str(&hunk_header(s1 + 1, e1 - s1, s2 + 1, e2 - s2, &func));
        let mut body: Vec<u8> = Vec::new();
        let line = |pre: u8, rec: &[u8], body: &mut Vec<u8>| {
            body.push(pre);
            body.extend_from_slice(rec);
            if rec.last() != Some(&b'\n') {
                body.extend_from_slice(b"\n\\ No newline at end of file\n");
            }
        };
        let mut p2 = s2;
        while p2 < first.i2 {
            line(b' ', lb[p2], &mut body);
            p2 += 1;
        }
        let (mut q1, mut q2) = (first.i1, first.i2);
        for c in &changes[i..=j] {
            while q1 < c.i1 && q2 < c.i2 {
                line(b' ', lb[q2], &mut body);
                q1 += 1;
                q2 += 1;
            }
            for rec in &la[c.i1..c.i1 + c.chg1] {
                line(b'-', rec, &mut body);
            }
            for rec in &lb[c.i2..c.i2 + c.chg2] {
                line(b'+', rec, &mut body);
            }
            q1 = c.i1 + c.chg1;
            q2 = c.i2 + c.chg2;
        }
        for rec in &lb[last.i2 + last.chg2..e2] {
            line(b' ', rec, &mut body);
        }
        out.push_str(&String::from_utf8_lossy(&body));
        i = j + 1;
    }
    out
}

/// `def_ff`: a line starting with a letter, `_` or `$`, at most 80 bytes, trailing
/// white space removed.
fn def_ff(rec: &[u8]) -> Option<Vec<u8>> {
    let c = *rec.first()?;
    if !(c.is_ascii_alphabetic() || c == b'_' || c == b'$') {
        return None;
    }
    let mut len = rec.len().min(80);
    // C isspace: space, \t, \n, \v, \f, \r.
    while len > 0 && matches!(rec[len - 1], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        len -= 1;
    }
    Some(rec[..len].to_vec())
}

/// `xdl_format_hunk_hdr` (128-byte buffer).
fn hunk_header(s1: usize, c1: usize, s2: usize, c2: usize, func: &[u8]) -> String {
    let side = |s: usize, c: usize| {
        let s = if c > 0 { s } else { s - 1 };
        if c == 1 {
            format!("{s}")
        } else {
            format!("{s},{c}")
        }
    };
    let mut h = format!("@@ -{} +{} @@", side(s1, c1), side(s2, c2)).into_bytes();
    if !func.is_empty() {
        h.push(b' ');
        let room = 128usize.saturating_sub(h.len() + 1);
        h.extend_from_slice(&func[..func.len().min(room)]);
    }
    h.push(b'\n');
    String::from_utf8_lossy(&h).into_owned()
}

#[cfg(test)]
pub(super) fn hunks_for_test(a: &[u8], b: &[u8], ctx: usize, ignore_ws: bool) -> String {
    hunks(a, b, ctx, ignore_ws)
}
