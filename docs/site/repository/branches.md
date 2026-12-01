# Branches

The **Branches** view lists **Local branches** and **Remote branches**. Each local
branch shows its upstream and how far ahead/behind it is; branches whose upstream was
deleted are marked **upstream gone**.

**New branch…** (also `Ctrl+Shift+P` → *New branch…*) creates a branch from `HEAD`.

![New branch dialog](/images/dialog-new-branch.png)

## Local branch menu

| Item | What it does | Equivalent Git |
|---|---|---|
| **Checkout** | Switches to the branch. | `git switch name` |
| **Checkout (stash changes)** | Stashes uncommitted changes, then switches. Use it when your changes would block the checkout. | `git stash -u && git switch name` |
| **Merge into current branch** | | `git merge name` |
| **Rebase current branch onto this** | | `git rebase name` |
| **Rename…** | | `git branch -m old new` |
| **Track remote branch** | Sets the upstream to the matching remote branch. | `git branch --set-upstream-to=origin/name` |
| **New branch here…** | Branches off this branch's tip. | `git branch new name` |
| **Open in new worktree…** | Checks the branch out in a separate folder, so you can work on two branches at once. | `git worktree add ../folder name` |
| **Delete branch** | Deletes a merged branch. Its tip is kept as a backup ref, so it can be undone. | `git branch -d name` |
| **Force delete** | Deletes even if not merged (confirmation required; still undoable). | `git branch -D name` |

## Remote branches

Click a remote branch to **check it out as a local branch** that tracks it
(`git switch --track origin/name`). Merge and delete remote branches from the
[graph context menu](graph-menu.md#branch-submenus).

## Example: clean up after a release

1. Open **General**: the *Merged branches* alert lists branches already merged.
2. Delete them there, or here with **Delete branch**.
3. Branches marked **upstream gone** were deleted on the server: delete them too.
4. Made a mistake? **Operations / Undo** restores any of them.
