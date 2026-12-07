use super::*;

const SAMPLE: &str = "diff --git a/src/a b.rs b/src/a b.rs\nindex 111..222 100644\n--- a/src/a b.rs\n+++ b/src/a b.rs\n@@ -1,4 +1,4 @@ fn x\n one\n-two\n+TWO\n+extra\n three\n-four\n\\ No newline at end of file\ndiff --git a/old.txt b/new.txt\nsimilarity index 90%\nrename from old.txt\nrename to new.txt\ndiff --git a/img.png b/img.png\nnew file mode 100644\nindex 000..333\nBinary files /dev/null and b/img.png differ\n";

#[test]
fn parses_files_hunks_and_numbers() {
    let f = parse_diff(SAMPLE);
    assert_eq!((f.len(), f[0].new_path.as_str()), (3, "src/a b.rs"));
    let h = &f[0].hunks[0];
    assert_eq!((h.old_start, h.old_lines, h.new_start, h.new_lines), (1, 4, 1, 4));
    assert_eq!(
        (h.lines[1].kind, h.lines[1].old_no, h.lines[3].new_no),
        (LineKind::Removed, Some(2), Some(3))
    );
    assert_eq!(f[0].stats(), (2, 2));
    assert_eq!(
        (
            f[1].status,
            f[1].old_path.as_str(),
            f[1].new_path.as_str(),
            f[1].similarity
        ),
        (FileStatus::Renamed, "old.txt", "new.txt", Some(90))
    );
    assert!(f[2].binary && f[2].status == FileStatus::Added);
}

#[test]
fn partial_patch_stage() {
    let f = parse_diff(SAMPLE);
    // select only "+TWO" (index 2) and "-two" (index 1)
    let sel: BTreeSet<usize> = [1, 2].into();
    let p = build_partial_patch(&f[0], 0, &sel, false).unwrap();
    assert!(p.contains("@@ -1,4 +1,4 @@"), "{p}");
    assert!(p.contains("-two\n+TWO\n three\n four\n\\ No newline"), "{p}");
    assert!(!p.contains("extra"));
}

#[test]
fn partial_patch_unstage() {
    let f = parse_diff(SAMPLE);
    let sel: BTreeSet<usize> = [3].into();
    let p = build_partial_patch(&f[0], 0, &sel, true).unwrap();
    // "two" removal dropped, "TWO" becomes context, extra stays added
    assert!(p.contains("@@ -1,3 +1,4 @@"), "{p}");
    assert!(p.contains(" one\n TWO\n+extra\n three\n"), "{p}");
    assert!(build_partial_patch(&f[0], 0, &BTreeSet::new(), false).is_none());
}

#[test]
fn unquotes_paths() {
    assert_eq!(
        (unquote("\"a\\tb\""), unquote("\"\\303\\261\"")),
        ("a\tb".into(), "ñ".into())
    );
    assert_eq!(
        split_git_header("\"a/x\\\" y\" \"b/x\\\" y\""),
        ("x\" y".into(), "x\" y".into())
    );
}

#[test]
fn words_and_side_by_side() {
    let (a, b) = word_diff("let x = 1;", "let y = 1;");
    assert!(a.iter().any(|s| s.changed) && b.iter().any(|s| s.changed));
    assert_eq!(side_by_side(&parse_diff(SAMPLE)[0].hunks[0]).len(), 5);
}
