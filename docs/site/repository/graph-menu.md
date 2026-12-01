# Graph context menu

Right-click any commit in the graph. The menu adapts to the commit: branches and remote
branches pointing at it get their own submenus at the top.

## Branch submenus

For each **local branch** on the commit (e.g. `feature/login`):

| Item | What it does | Equivalent Git |
|---|---|---|
| **Checkout** | Switches to the branch. | `git switch feature/login` |
| **Merge into current branch** | Merges it into the checked-out branch. | `git merge feature/login` |
| **Rebase current branch onto this** | Replays your branch on top of it. | `git rebase feature/login` |
| **Rename…** | Renames the branch. | `git branch -m old new` |
| **Push** | Pushes the branch to its remote. | `git push origin feature/login` |
| **Delete branch** | Deletes it (a backup ref is kept, so it can be undone). | `git branch -d feature/login` |

For each **remote branch** (e.g. `☁ origin/feature/login`):

| Item | What it does | Equivalent Git |
|---|---|---|
| **Checkout as local branch** | Creates a local branch tracking it and switches to it. | `git switch --track origin/feature/login` |
| **Merge into current branch** | Merges the remote branch. | `git merge origin/feature/login` |
| **Delete remote branch** | Deletes it on the server (confirmation required: it affects everyone). | `git push origin --delete feature/login` |

## Commit actions

| Item | What it does | Equivalent Git |
|---|---|---|
| **Checkout this commit (detached)** | Checks the commit out without a branch. | `git switch --detach a1b2c3` |
| **New branch here…** | Creates a branch at this commit. | `git branch name a1b2c3` |
| **New tag here…** | Creates a tag. With a message it is an annotated tag. | `git tag -a v1.2.0 -m "…" a1b2c3` |
| **Cherry-pick** | Applies this commit on top of the current branch. | `git cherry-pick a1b2c3` |
| **Revert** | Creates a new commit that undoes this one. | `git revert a1b2c3` |
| **Merge this commit (no-ff)** | Merges it with a merge commit, even if fast-forward was possible. | `git merge --no-ff a1b2c3` |
| **Rebase current branch onto this commit** | Replays your branch on top of this commit. | `git rebase a1b2c3` |
| **Interactive rebase from here…** | Opens the rebase planner for the commits after this one. See [Tools](tools.md). | `git rebase -i a1b2c3` |
| **Reset current branch here ▸ Soft** | Moves the branch here; changes stay staged. | `git reset --soft a1b2c3` |
| **Reset ▸ Mixed** | Moves the branch here; changes stay in the working tree. | `git reset a1b2c3` |
| **Reset ▸ Hard** | Moves the branch here and discards changes (backed up first, confirmation required). | `git reset --hard a1b2c3` |
| **Compare from here / Stop comparing** | Sets this commit as the base of a comparison. See [Commit graph](graph.md#comparing-two-commits). | `git diff a1b2c3 …` |
| **Copy ▸ Copy hash / short hash / message** | Copies to the clipboard. | — |
| **Copy ▸ Copy as command** | Copies `git show a1b2c3`. | — |
| **Export patch** | Runs `git format-patch -1 a1b2c3` in the integrated terminal, writing a `.patch` file. | `git format-patch -1 a1b2c3` |

## Uncommitted changes row

Right-click **Uncommitted changes**:

| Item | What it does |
|---|---|
| **Stage all changes** | `git add -A` |
| **Stash changes** | Stashes everything, including untracked files (`git stash -u`). |

## Examples

**Bring a hot-fix from `main` into a release branch**

1. Check out `release/1.4`.
2. Right-click the fix on `main` → **Cherry-pick**.
3. Push.

**Throw away the last two experimental commits but keep the code**

1. Right-click the commit *before* them → **Reset current branch here ▸ Mixed**.
2. The changes are back in *Changes*, uncommitted. If you change your mind,
   **Operations / Undo** restores the branch.

**Start a branch from an old commit**

Right-click it → **New branch here…** → `fix/legacy-import`.

All the operations that can conflict (merge, rebase, cherry-pick, revert) show a banner
with **Continue / Skip / Abort** if they stop. See [Merge conflicts](conflicts.md).
