# Conflict radar

Know about merge conflicts **before** they happen. The **Conflict radar** view (activity
bar) simulates, in the background, merging your current branch with:

- its upstream,
- the default branch (`origin/main` or `origin/master`),
- every remote branch that changes the same files as yours.

Nothing in the repository changes: the merges are computed with `git merge-tree
--write-tree` (Git 2.38 or newer), without touching branches, the index or your files.
The radar runs when the repository opens and again **after every fetch**.

## What it shows

- **Would conflict with *origin/feature-x*** — with the author of its last commit (who
  to talk to), and each file with the **lines** that would conflict.
- **Suggested integration order** — branches that merge cleanly first (smallest
  first), then the conflicting ones (fewest conflicting files first).
- **Hot zones** — files that several remote branches are editing at the same time.
- **Rehearse rebase** — replays your branch on the target in memory and says *Rebase
  would stop at step 2 of 5: a1b2c3d fix parser* and in which files, or that it would
  go through.

In the [commit graph](graph.md), a branch you would conflict with carries a **conflict
risk** badge.

**Example:** before opening a pull request, open *Conflict radar*: if it names a
teammate's branch, agree on the order with them now instead of resolving conflicts
later.
