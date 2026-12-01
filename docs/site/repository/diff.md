# Diff viewer

Diffs appear in the Changes view (for the working tree and the index) and in the Commit
view (for a commit or a comparison between two commits).

![Diff with syntax highlighting](/images/screen-diff-syntax.png)

## Layouts and options

| Option | What it does |
|---|---|
| **Side by side** | Old version on the left, new on the right. Off: unified diff (one column, `-` and `+` lines). |
| **Ignore whitespace** | Hides changes that only touch spaces and indentation (`git diff -w`). |

## What you see

- **Word-level highlights**: inside a changed line, the exact words that changed are
  emphasized, so a one-character fix is easy to spot.
- **Syntax highlighting** for common languages (lightweight, keyword based).
- **Line numbers** for both sides; click them to select lines for
  [line staging](changes.md#staging-hunks-and-lines).
- **Hunk headers** with *Stage hunk / Unstage hunk / Discard*.
- **Mode changes** (e.g. a file becoming executable): `Mode changed 100644 -> 100755`.
- **Binary files**: *Binary file — no text diff*.
- **No content changes** when only metadata changed.

## Images

For PNG, JPEG, GIF, WebP, BMP and ICO files the diff shows **Before** and **After**
side by side on a checkerboard (so transparency is visible), with the size in pixels and
bytes. A side that does not exist (new or deleted file) says *Not present*; very large
images (over 32 MB) show only their size.

When a commit changes several images, every one of them is shown in the stacked list of
changes, each loaded once.

## Stacked view and single file

In the Commit view, all files of the commit are shown one below the other; click a file
in the file list to show only that one. In the Changes view, the selected file's diff is
shown.
