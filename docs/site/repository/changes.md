# Changes: staging files, hunks and lines

The **Changes** view (activity bar icon with a count badge, or click *Uncommitted
changes* in the graph) is where you prepare a commit. It shows the sync buttons, the file
lists, the commit box and the diff of the selected file, split by a draggable divider.

![Changes view with an image diff](/images/screen-diff-image.png)

## File lists

| List | Contains |
|---|---|
| **Staged** | Changes that will go into the next commit (the index). |
| **Changes** | Modified or deleted tracked files not yet staged. |
| **Untracked** | New files Git does not know about. |
| **Conflicts** | Files with merge conflicts (only during a merge, rebase…). |

Each file shows its status letter (`M` modified, `A` added, `D` deleted, `R` renamed,
`U` conflicted) and a **+** (stage) or **−** (unstage) button. **Tree view** switches the
lists from flat paths to a folder tree. **Stage all** / **Unstage all** /
**Discard all** act on a whole list.

Click a file to see its diff below.

## File context menu

Right-click a file:

| Item | Available for | What it does | Equivalent Git |
|---|---|---|---|
| **Stage** | Changes, Untracked | Adds the file to the index. | `git add path` |
| **Unstage** | Staged | Removes it from the index, keeps the changes. | `git restore --staged path` |
| **Discard changes** | Changes | Reverts the file to its last committed state. **A backup is taken first; undoable.** | `git restore path` |
| **Delete file** | Untracked | Deletes the new file (backed up first; undoable). | — |
| **Add to .gitignore** | Untracked | Appends the path to `.gitignore`. | — |
| **Resolve conflict…** | Conflicts | Opens the 3-way conflict editor. | — |
| **Mark as resolved** | Conflicts | Stages the file as resolved. | `git add path` |
| **Stash this file** | all | Stashes only this file. | `git stash push -- path` |
| **Rename…** | tracked files | Renames/moves the file. | `git mv old new` |
| **File history** | all | Opens the history of the file. | `git log --follow -- path` |
| **Blame** | all | Line-by-line authorship. | `git blame path` |
| **Open in editor** | all | Opens it with your external editor. | — |
| **Reveal in file manager** | all | Shows it in Files / Explorer / Finder. | — |
| **Copy path** | all | Copies the repository-relative path. | — |

> Executable files are never opened directly: Git Herder reveals them in their folder
> instead, so a repository cannot trick you into running a program.

## Staging hunks and lines

The diff of a file has controls on every hunk (a block of nearby changes):

| Control | What it does | Equivalent Git |
|---|---|---|
| **Stage hunk** | Stages just that block. | `git add -p` (answer `y` for that hunk) |
| **Unstage hunk** | In a staged diff, takes the block back out. | `git restore --staged -p` |
| **Discard** | Throws away that block of changes (asks for confirmation). | `git restore -p` |

To stage **individual lines**, click their line numbers (click and drag, or click several)
to select them, then press **Stage N lines** (or **Unstage N lines**, or discard the
selected lines). Only the selected added/removed lines are applied; the rest stay as they
are.

### Example: split one edit into two commits

You fixed a bug *and* renamed a variable in the same file.

1. Select the lines of the bug fix by clicking their line numbers → **Stage 3 lines**.
2. Commit: `fix(parser): handle empty input`.
3. Stage the rest of the file → commit: `refactor(parser): rename tok to token`.

## Sync bar

At the top of the view: **Fetch**, **Pull · N**, **Push · N** (or **Publish branch**)
with the same behavior as the [graph toolbar buttons](sync.md), plus **…** (*More
actions*):

- Force push (with lease)
- Push tags
- Pull with a specific strategy: fast-forward only, merge, rebase
- Stash changes
- Undo last operation

## Live updates

A file watcher refreshes the lists as soon as files change on disk (with a short
debounce, *Settings → Git → File watcher debounce*). Changes made by other tools —
your editor, a terminal `git commit` — appear by themselves. On file systems where
watching is not possible, Git Herder falls back to polling.
