# Worktrees and submodules

## Worktrees

A **worktree** is an extra working folder attached to the same repository, with a
different branch checked out. You can keep `main` in one folder and a feature in another,
without stashing or cloning twice.

The **Worktrees** view lists the main worktree (**main**) and every linked one; worktrees
whose folder was deleted are marked **prunable**.

| Action | What it does | Equivalent Git |
|---|---|---|
| **Add worktree…** | Creates a worktree in a folder, for an existing branch or a new one. | `git worktree add ../app-hotfix -b hotfix/login` |
| **Open** | Opens the worktree as its own repository tab. | — |
| **Remove** | Removes the worktree and its folder (the branch is kept). | `git worktree remove ../app-hotfix` |
| **Prune** | Cleans up registrations of worktrees whose folder is gone. | `git worktree prune` |

![Add worktree dialog](/images/dialog-worktree.png)

You can also create a worktree from a branch (**Branches → Open in new worktree…**), and
open all linked worktrees from the sidebar (**Open worktree in a tab**).

### Example: review a PR while keeping your work

1. **Add worktree…** → folder `../app-review`, branch `pr/42`.
2. **Open** it: a new tab, a separate folder, your current work untouched.
3. When done, **Remove** the worktree.

## Submodules

If the repository has submodules, they are listed under **Submodules**:

| Action | What it does | Equivalent Git |
|---|---|---|
| **Update (init)** | Initializes and checks out every submodule at the recorded commit. | `git submodule update --init --recursive` |
| **Sync** | Updates submodule URLs from `.gitmodules`. | `git submodule sync --recursive` |
| **Open** | Opens a submodule as its own repository tab. | — |

## Git LFS

In a repository that uses [Git LFS](https://git-lfs.com) the view shows:

- how many files are in LFS and which are **not downloaded** (only their pointer);
- **locks** on the server with their owner: **Unlock** yours, **Force unlock** someone
  else's (asks first — they may lose work);
- **Lock a file…** and **LFS pull** (download the content of the checked-out files).

When a diff shows an LFS pointer instead of the file, a notice says so.
