# Workspace dashboard

The **Workspace** tab (`Ctrl+Shift+D`, *Repository → Workspace dashboard*) shows every
repository in one table and runs actions across all of them.

![Workspace dashboard](/images/screen-dashboard.png)

## Summary

The top line counts repositories that are **dirty** (uncommitted changes), **ahead**
(unpushed commits), **behind** (commits to pull) and **in progress** (merge, rebase…).

## The table

| Column | Content |
|---|---|
| Repository | Name and color. Click to open its tab. |
| Branch | Current branch (or *detached HEAD*). |
| Changes | `N staged, M changed`, or *clean*. |
| Sync | ⬆ ahead / ⬇ behind. |
| Last commit | Relative time of the last commit. |
| Size | Disk size of the repository. |

Each row also has a quick **Fetch** button.

## Bulk actions

| Action | Shortcut | What it does |
|---|---|---|
| **Fetch all** | `Ctrl+Shift+F` | Fetches every repository, one after another. |
| **Pull all (fast-forward)** | — | Pulls every repository with `--ff-only`. Repositories that would need a merge are **skipped**, never merged. |
| **Refresh all** | `F5` | Re-reads the status of every repository. |

Bulk actions run sequentially through the [Git queue](../app/queue.md). Progress is
shown as `N of M done, K failed`, and a summary lists which repositories failed and why.

**Example:** Monday morning, press `Ctrl+Shift+F` and then **Pull all**: every
repository whose branch can fast-forward is updated; the ones with local work are left
alone and reported.

## Search across repositories

**Search commits in every repository…** finds commits by message, hash or author in all
repositories at once. Results show the repository, hash, message and author; clicking one
opens that repository with the commit selected.
