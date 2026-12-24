# Merge conflicts

A conflict happens when a merge, rebase, cherry-pick, revert or pull finds the same lines
changed differently on both sides. Git stops and asks you to decide.

![A repository with a merge in progress](/images/state-conflict.png)

## What you see

- The sidebar row gets a red badge naming the operation (for example `MERGING`).
- A banner: *Merge in progress — 2 conflicted files* with **Continue**, **Skip** and
  **Abort**.
- The **Conflicts** list in Changes, and the conflict editor takes over the view.

## Resolving with the 3-way editor

Click a conflicted file in **Conflicts** (or right-click → **Resolve conflict…**) to open
the 3-way editor. The editor shows
each conflicting hunk (*Conflict 1*, *Conflict 2*… — *N conflicting hunks*) with both
versions:

| Choice | Keeps |
|---|---|
| **Ours** | The version of the branch you are on. |
| **Theirs** | The version being merged in. |
| **Both** | Both versions, ours first. |

**Take ours** / **Take theirs** apply one side to the whole file at once. No choice is made
for you: **Save resolution** is available when every hunk has one, and then writes the
file and marks it resolved.

::: tip During a rebase the sides are swapped
*Ours* is the branch you are moving onto and *theirs* is your own commit. The editor says
so above the hunks.
:::

If a file was **deleted on one side** and modified on the other, the editor asks which
version to keep.

You can also edit the file in your editor (**Open in editor**) and then **Mark as
resolved** (`git add file`).

## Finishing

| Button | Effect | Equivalent Git |
|---|---|---|
| **Continue** | Finishes the merge commit, or moves the rebase / cherry-pick to the next commit. | `git merge --continue`, `git rebase --continue`… |
| **Skip** | Rebase/cherry-pick: drops the current commit and goes on. | `git rebase --skip` |
| **Abort** | Cancels the whole operation and returns to the state before it. | `git merge --abort`, `git rebase --abort`… |

## Example

You merge `feature/login` into `main` and `src/auth.rs` conflicts:

1. Click `src/auth.rs` in **Conflicts**.
2. Conflict 1: the timeout — choose **Theirs**. Conflict 2: imports — choose **Both**.
3. **Save resolution**.
4. **Continue** → the merge commit is created.

Changed your mind afterwards? The merge can be undone from **Operations / Undo**.
