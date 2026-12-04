# Workspace dashboard

The **Workspace** tab (`Ctrl+Shift+D`, *Repository → Workspace dashboard*) is organized into
three tabs — **Overview** (summary, repositories table, needs attention), **Search &
Activity** (global commit search and *My activity*), and **Workspace** (workspace
systems cards) — and runs actions across all repositories.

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

## Needs attention

A list of what is waiting in each repository, **most urgent first**, each with the
button that resolves it:

| Finding | Fix button |
|---|---|
| Folder not found | Open |
| Merge / rebase / cherry-pick in progress | Open |
| Files in conflict | Changes |
| Detached HEAD (commits made here belong to no branch) | Open |
| Commits not pushed | Push (asks first on a protected branch) |
| Commits to pull | Pull (fast-forward only) |
| Upstream of the current branch was deleted | Branches |
| Other local branches with commits not pushed | Branches |
| Local branches untouched for 90+ days | Branches |
| Stashes older than 14 days | Stashes |
| Uncommitted changes | Changes |

Urgent findings (they can block your work or lose it) are highlighted.

## My activity

Your own commits — the author is each repository's `user.email` — of the last **1, 7
or 30 days**, by day and repository. **Copy as Markdown** puts them on the clipboard,
ready for a stand-up or a weekly report:

```markdown
## 2026-12-01

- **api**
  - fix retry delay (`a1b2c3d`)
- **web**
  - new login page (`e4f5a6b`)
```

## Bulk actions

| Action | Shortcut | What it does |
|---|---|---|
| **Fetch all** | `Ctrl+Shift+F` | Fetches every repository, one after another. |
| **Pull all (fast-forward)** | — | Pulls every repository with `--ff-only`. Repositories that would need a merge are **skipped**, never merged. |
| **Refresh all** | `F5` | Re-reads the status of every repository. |
| **Bulk actions ▾** | — | Fetch, fetch and prune, pull (fast-forward), push, stash changes or checkout a branch in **every** repository. Available from the dashboard, the **Command palette** (`Ctrl+Shift+P`), and each group's right-click menu (**Actions on this group**). |

Bulk actions run sequentially through the [Git queue](../app/queue.md). When they end,
each repository has a result: **Done**, **Skipped** with the reason (nothing to push,
no changes, detached HEAD, no upstream, already on the branch) or **Failed** with the
reason (authentication, conflict, not fast-forward, index locked). The **results
window** opens by itself when something failed, can be reopened from **Last
results…**, and **Retry failed** runs again only the ones that failed.

A bulk **push** that reaches protected branches (*Settings → Git → Protected
branches*) asks once first, naming the repositories and branches.

**Example:** Monday morning, press `Ctrl+Shift+F` and then **Pull all**: every
repository whose branch can fast-forward is updated; the ones with local work are left
alone and reported.

## Search across repositories

**Search commits in every repository…** finds commits by message, hash or author in all
repositories at once. Tick **In changes** to find the commits that **added or removed
the text in the code** instead (`git log -S`), and give a **path** to look only under a
folder. Results show the repository, hash, message and author; clicking one
opens that repository with the commit selected.
