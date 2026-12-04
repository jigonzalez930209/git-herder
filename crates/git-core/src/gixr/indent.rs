//! Git's indent heuristic for sliding change groups (`xdiff/xdiffi.c`: `get_indent`,
//! `measure_split`, `score_add_split`, `score_cmp`), measured on the lines at each
//! position — so it also works when lines are compared without white space (`-w`),
//! where equal tokens may have different indentation.
use std::ops::Range;

use gix::diff::blob::{SliderHeuristic, Token};

const MAX_INDENT: i32 = 200;
const MAX_BLANKS: usize = 20;
const START_OF_FILE_PENALTY: i32 = 1;
const END_OF_FILE_PENALTY: i32 = 21;
const TOTAL_BLANK_WEIGHT: i32 = -30;
const POST_BLANK_WEIGHT: i32 = 6;
const RELATIVE_INDENT_PENALTY: i32 = -4;
const RELATIVE_INDENT_WITH_BLANK_PENALTY: i32 = 10;
const RELATIVE_OUTDENT_PENALTY: i32 = 24;
const RELATIVE_OUTDENT_WITH_BLANK_PENALTY: i32 = 17;
const RELATIVE_DEDENT_PENALTY: i32 = 23;
const RELATIVE_DEDENT_WITH_BLANK_PENALTY: i32 = 17;
const INDENT_WEIGHT: i32 = 60;
const MAX_SLIDING: u32 = 100;

/// C `isspace`.
pub(super) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `get_indent`: columns before the first non-space (tabs to multiples of 8), capped
/// at 200; -1 for a line of only white space.
pub(super) fn indent(line: &[u8]) -> i32 {
    let mut ret = 0;
    for &c in line {
        if !is_space(c) {
            return ret;
        } else if c == b' ' {
            ret += 1;
        } else if c == b'\t' {
            ret += 8 - ret % 8;
        }
        if ret >= MAX_INDENT {
            return MAX_INDENT;
        }
    }
    -1
}

/// The heuristic for one diff: indentation per line of each side. The side being slid
/// is told apart by the token slice imara passes (it is `before` or `after`).
pub(super) struct Positional<'a> {
    pub before_tokens: *const Token,
    pub before: &'a [i32],
    pub after: &'a [i32],
}

#[derive(Clone, Copy)]
struct Score {
    effective_indent: i32,
    penalty: i32,
}

/// `measure_split` + `score_add_split` for a split before line `split`.
fn add_split(ind: &[i32], split: usize, s: &mut Score) {
    let n = ind.len();
    let (end_of_file, line_indent) = if split >= n {
        (true, -1)
    } else {
        (false, ind[split])
    };
    let (mut pre_blank, mut pre_indent) = (0, -1);
    for i in (0..split.min(n)).rev() {
        pre_indent = ind[i];
        if pre_indent != -1 {
            break;
        }
        pre_blank += 1;
        if pre_blank == MAX_BLANKS {
            pre_indent = 0;
            break;
        }
    }
    let (mut post_blank_lines, mut post_indent) = (0, -1);
    for &v in ind.iter().skip(split + 1) {
        post_indent = v;
        if post_indent != -1 {
            break;
        }
        post_blank_lines += 1;
        if post_blank_lines == MAX_BLANKS {
            post_indent = 0;
            break;
        }
    }
    if pre_indent == -1 && pre_blank == 0 {
        s.penalty += START_OF_FILE_PENALTY;
    }
    if end_of_file {
        s.penalty += END_OF_FILE_PENALTY;
    }
    let post_blank = if line_indent == -1 {
        1 + post_blank_lines as i32
    } else {
        0
    };
    let total_blank = pre_blank as i32 + post_blank;
    s.penalty += TOTAL_BLANK_WEIGHT * total_blank + POST_BLANK_WEIGHT * post_blank;
    let indent = if line_indent != -1 {
        line_indent
    } else {
        post_indent
    };
    let any_blanks = total_blank != 0;
    s.effective_indent += indent;
    if indent == -1 || pre_indent == -1 || indent == pre_indent {
        return;
    }
    s.penalty += if indent > pre_indent {
        if any_blanks {
            RELATIVE_INDENT_WITH_BLANK_PENALTY
        } else {
            RELATIVE_INDENT_PENALTY
        }
    } else if post_indent != -1 && post_indent > indent {
        if any_blanks {
            RELATIVE_OUTDENT_WITH_BLANK_PENALTY
        } else {
            RELATIVE_OUTDENT_PENALTY
        }
    } else if any_blanks {
        RELATIVE_DEDENT_WITH_BLANK_PENALTY
    } else {
        RELATIVE_DEDENT_PENALTY
    };
}

/// `score_cmp`.
fn cmp(a: Score, b: Score) -> i32 {
    INDENT_WEIGHT * (a.effective_indent.cmp(&b.effective_indent) as i32) + (a.penalty - b.penalty)
}

impl SliderHeuristic for Positional<'_> {
    fn best_slider_end(&mut self, tokens: &[Token], hunk: Range<u32>, earliest_end: u32) -> u32 {
        let ind = if std::ptr::eq(tokens.as_ptr(), self.before_tokens) {
            self.before
        } else {
            self.after
        };
        let group = hunk.end - hunk.start;
        let mut shift = earliest_end.max(hunk.start.saturating_sub(1));
        if hunk.end > shift + MAX_SLIDING {
            shift = hunk.end - MAX_SLIDING;
        }
        let mut best: Option<(u32, Score)> = None;
        while shift <= hunk.end {
            let mut score = Score {
                effective_indent: 0,
                penalty: 0,
            };
            add_split(ind, shift as usize, &mut score);
            add_split(ind, (shift - group) as usize, &mut score);
            if best.is_none_or(|(_, b)| cmp(score, b) <= 0) {
                best = Some((shift, score));
            }
            shift += 1;
        }
        best.map_or(hunk.end, |(s, _)| s)
    }
}
