# Stashes

A **stash** saves your uncommitted changes and cleans the working tree, so you can switch
context and come back later.

**Stash changes** (button in this view, *Repository → Stash changes*, the Changes view
**…** menu, or the palette) stashes everything, **including untracked files**
(`git stash push -u`). To stash a single file, use **Stash this file** in its context
menu in the Changes view.

| Action | What it does | Equivalent Git |
|---|---|---|
| **Show** | Shows the stash's diff. | `git stash show -p stash@{0}` |
| **Apply** | Re-applies the changes and keeps the stash. | `git stash apply stash@{0}` |
| **Pop** | Re-applies the changes and removes the stash. | `git stash pop stash@{0}` |
| **Drop** | Deletes the stash (confirmation required; recorded so it can be undone). | `git stash drop stash@{0}` |

## Example: urgent fix in the middle of a feature

1. **Stash changes** — your half-done feature is saved, the tree is clean.
2. Check out `main`, fix, commit, push.
3. Check your feature branch out again → **Pop** the stash.

Stashes also appear in the graph with a `stash` badge. Many stored stashes trigger the
*Accumulated stashes* health alert.
