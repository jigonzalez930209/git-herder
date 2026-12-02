# General: metrics, health and maintenance

The **General** view answers *how is this repository doing?* Metrics are computed in the
background, cached on disk (`analytics.sqlite`), and refreshed when `HEAD` changes.

![Metrics view](/images/screen-metrics.png)

## Range

**30d / 90d / 365d** selects the period for the frequency, activity and churn charts.
**Recompute** forces a fresh calculation. The footer shows when it was computed.

## Key figures

Cards with: **commits** (in range), **branches**, **authors**, size **on disk**, and
time of the **last commit**.

## Health alerts

| Alert | Means | Suggested action |
|---|---|---|
| **Merged branches** | Local branches already merged into the current branch. | Delete them right there with **Delete** (each deletion is undoable). |
| **Upstream gone** | Branches tracking a remote branch that was deleted. | Delete them, or set a new upstream in [Branches](branches.md). |
| **Large tracked files** | Big files committed to history. | Consider Git LFS. |
| **Fragmented .git** | Many loose objects. | **Garbage collect** (below). |
| **Many packfiles** | Too many pack files slow Git down. | `git maintenance run` / garbage collect. |
| **Stale worktrees** | Worktrees pointing to deleted folders. | **Prune** in [Worktrees](worktrees.md). |
| **Accumulated stashes** | Many stashes stored. | Review and drop them in [Stashes](stashes.md). |

## Disk usage

A bar splits the repository's disk use into:

| Part | What it is |
|---|---|
| **tracked** | Files in the working tree that Git tracks. |
| **.git** | The repository database (history). Detail: `packs N (size) · loose N (size) · LFS size`. |
| **ignored** | Ignored files (build output, `node_modules`, `target/`…). |
| **untracked** | New files not yet added. |
| **temporary** | Temporary files left by Git or editors. |

Expand **Largest tracked files** and **Largest ignored folders** to see where the space
goes. **Example:** a 4 GB repository where *ignored* is 3.8 GB → the space is your build
output, not Git; **Clean ignored** (with preview) frees it.

## Charts

| Chart | Shows |
|---|---|
| **Commit frequency** | Commits per day over the range. |
| **Activity by weekday and hour** | A heatmap of when commits are made. |
| **Churn (lines per week)** | Lines added and removed per week. |
| **Top authors** | Who commits most in the range. Uses `.mailmap`, so one person with several e-mails counts once. |

Charts are static: scrolling over them scrolls the view.

## Maintenance

The **Maintenance** menu runs housekeeping. **Every action shows a preview first** —
what would be removed or done — and only runs after you confirm.

| Action | What it does | Equivalent Git |
|---|---|---|
| **Garbage collect** | Packs loose objects and removes unreachable data. | `git gc` |
| **Prune unreachable objects** | Removes objects no ref points to. | `git prune` |
| **Clean untracked** | Deletes untracked files. | `git clean -fd` (after `git clean -nd`) |
| **Clean ignored** | Deletes ignored files (build output…). | `git clean -fdX` |

The clean preview also offers **Clean interactively in terminal**, which runs
`git clean -i` so you can choose file by file.

## Turning analytics off

*Settings → Analytics → Compute repository metrics* turns the metrics off for all
repositories (the view then says so). Metrics never run Git while you are doing
something else: they wait in the low-priority part of the [Git queue](../app/queue.md).

## Largest files in history

*Maintenance → Largest files in history…* lists the 20 biggest files ever committed, on
any branch — including files deleted since, which every clone still downloads. It
explains how to remove one from history with
[git-filter-repo](https://github.com/newren/git-filter-repo) (`git filter-repo
--invert-paths --path <file>`): that rewrites every commit hash and everyone must
re-clone, so Git Herder shows the command and never runs it.

## Scheduled background maintenance

*Maintenance → Schedule background maintenance…* runs `git maintenance start`: Git's
own scheduler (cron, launchd or Task Scheduler) keeps the repository fast (prefetch,
commit-graph, loose objects). *Stop background maintenance…* unregisters it. Both are
previewed first.
