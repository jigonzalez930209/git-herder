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
| **Checkout (stash changes)** | Stashes uncommitted changes, then switches. Use it when your changes would block the checkout; a plain checkout that Git refuses offers it too. | `git stash -u && git switch name` |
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

## Merge or rebase?

Both bring the commits of `feature` into `main`; the graph shows the difference.

**Merge** (*Merge into current branch* on `main`) keeps both lines and joins them with a
merge commit (hollow dot):

<GitGraph :commits="[
  { id: 'm', parents: ['b', 'f2'], msg: 'Merge branch feature', refs: ['main'], head: true },
  { id: 'f2', parents: ['f1'], msg: 'feat: export to CSV', refs: ['feature'] },
  { id: 'b', parents: ['a'], msg: 'fix: login timeout' },
  { id: 'f1', parents: ['a'], msg: 'feat: export button' },
  { id: 'a', parents: [], msg: 'release 1.4' },
]" />

**Rebase** (*Rebase current branch onto this* on `feature`, target `main`) replays the
feature commits on top of `main`: one straight line, new hashes for the replayed
commits, no merge commit:

<GitGraph :commits="[
  { id: 'f2', parents: ['f1'], msg: 'feat: export to CSV', refs: ['feature'], head: true },
  { id: 'f1', parents: ['b'], msg: 'feat: export button' },
  { id: 'b', parents: ['a'], msg: 'fix: login timeout', refs: ['main'] },
  { id: 'a', parents: [], msg: 'release 1.4' },
]" />

Not sure? [Simulate before you act](../safety/simulate.md) shows the result first.

## Example: clean up after a release

1. Open **General**: the *Merged branches* alert lists branches already merged.
2. Delete them there, or here with **Delete branch**.
3. Branches marked **upstream gone** were deleted on the server: delete them too.
4. Made a mistake? **Operations / Undo** restores any of them.
