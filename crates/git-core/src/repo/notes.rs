//! Git notes (`refs/notes/commits`) and `git range-diff`: compare two versions of a
//! series of commits (before and after a rebase, a branch and its upstream…).
use super::*;

/// How a commit of the old series maps to the new one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeDiffKind {
    /// `=`: the same patch.
    Same,
    /// `!`: the patch or message changed.
    Changed,
    /// `>`: only in the new series.
    Added,
    /// `<`: only in the old series.
    Removed,
}

/// One pair of `git range-diff`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeDiffEntry {
    pub kind: RangeDiffKind,
    /// Position and abbreviated oid in the old series (`None` when added).
    pub old: Option<(usize, String)>,
    /// Position and abbreviated oid in the new series (`None` when removed).
    pub new: Option<(usize, String)>,
    pub subject: String,
    /// For `Changed`: the diff of the two patches (lines without the 4-space indent).
    pub diff: Vec<String>,
}

/// `1:  abc = 1:  def subject`; `-:  ------- > 2:  def subject`.
fn side(num: &str, oid: &str) -> Option<Option<(usize, String)>> {
    let n = num.strip_suffix(':')?;
    if n == "-" {
        return Some(None);
    }
    Some(Some((n.parse().ok()?, oid.to_owned())))
}

fn header(line: &str) -> Option<RangeDiffEntry> {
    // Fields separated by runs of spaces; the subject is the rest of the line.
    let mut rest = line;
    let mut tok = || {
        rest = rest.trim_start();
        let end = rest.find(' ').unwrap_or(rest.len());
        let (t, r) = rest.split_at(end);
        rest = r;
        t
    };
    let (n1, o1, sym, n2, o2) = (tok(), tok(), tok(), tok(), tok());
    let kind = match sym {
        "=" => RangeDiffKind::Same,
        "!" => RangeDiffKind::Changed,
        ">" => RangeDiffKind::Added,
        "<" => RangeDiffKind::Removed,
        _ => return None,
    };
    Some(RangeDiffEntry {
        kind,
        old: side(n1, o1)?,
        new: side(n2, o2)?,
        subject: rest.trim().to_owned(),
        diff: Vec::new(),
    })
}

/// `git range-diff --no-color` output.
pub fn parse_range_diff(out: &str) -> Vec<RangeDiffEntry> {
    let mut entries: Vec<RangeDiffEntry> = Vec::new();
    for line in out.lines() {
        if let Some(body) = line.strip_prefix("    ") {
            if let Some(e) = entries.last_mut() {
                e.diff.push(body.to_owned());
            }
        } else if let Some(e) = header(line) {
            entries.push(e);
        } else if line.is_empty()
            && let Some(e) = entries.last_mut()
            && !e.diff.is_empty()
        {
            e.diff.push(String::new());
        }
    }
    for e in &mut entries {
        while e.diff.last().is_some_and(|l| l.is_empty()) {
            e.diff.pop();
        }
    }
    entries
}

impl Repo {
    /// Adds or replaces the note of `rev`.
    pub fn note_set(&self, rev: &str, text: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        let c = self
            .mutating()
            .args(["notes", "add", "-f", "-F", "-", rev])
            .stdin(text.as_bytes().to_vec());
        self.run(c, cancel).map(drop)
    }

    /// Removes the note of `rev` (no error when it has none).
    pub fn note_remove(&self, rev: &str, cancel: &CancelToken) -> Result<(), GitError> {
        validate_revision(rev).map_err(inv)?;
        self.run(
            self.mutating().args(["notes", "remove", "--ignore-missing", rev]),
            cancel,
        )
        .map(drop)
    }

    /// `git range-diff` of one symmetric range (`a...b`) or two ranges (`old`, `new`).
    pub fn range_diff(
        &self,
        ranges: &[String],
        cancel: &CancelToken,
    ) -> Result<Vec<RangeDiffEntry>, GitError> {
        if ranges.is_empty() || ranges.len() > 2 {
            return Err(inv("range-diff needs one or two ranges".into()));
        }
        let mut args = vec!["range-diff".to_owned(), "--no-color".to_owned()];
        for r in ranges {
            validate_revision(r).map_err(inv)?;
            args.push(r.clone());
        }
        Ok(parse_range_diff(&self.out(self.read().args(args), cancel)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_diff_output() {
        let out = "\
1:  1111111 = 1:  2222222 keep this
2:  aaaaaaa ! 2:  bbbbbbb change this
    @@ a.txt
    -old
    +new

    @@ b.txt
     ctx
-:  ------- > 3:  ccccccc brand new
3:  ddddddd < -:  ------- gone: with colon
";
        let r = parse_range_diff(out);
        assert_eq!(r.len(), 4);
        assert_eq!(r[0].kind, RangeDiffKind::Same);
        assert_eq!(r[0].old, Some((1, "1111111".into())));
        assert_eq!(r[0].subject, "keep this");
        assert_eq!(r[1].kind, RangeDiffKind::Changed);
        assert_eq!(
            r[1].diff,
            vec!["@@ a.txt", "-old", "+new", "", "@@ b.txt", " ctx"]
        );
        assert_eq!((r[2].kind, r[2].old.clone()), (RangeDiffKind::Added, None));
        assert_eq!(r[2].new, Some((3, "ccccccc".into())));
        assert_eq!((r[3].kind, r[3].new.clone()), (RangeDiffKind::Removed, None));
        assert_eq!(r[3].subject, "gone: with colon");
    }

    #[test]
    fn range_diff_wide_numbers() {
        let r = parse_range_diff(" 9:  aaaaaaa = 9:  bbbbbbb nine\n10:  ccccccc = 10:  ddddddd ten\n");
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].old, Some((10, "ccccccc".into())));
    }
}
