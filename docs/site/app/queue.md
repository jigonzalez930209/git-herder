# The Git queue and the status bar

## Why a queue

A Git GUI that refreshes 30 repositories at once starts dozens of `git` processes, fights
for the disk and freezes. Git Herder sends **every Git command through one queue with
priorities**:

| Priority | Used for | Example |
|---|---|---|
| **P0** | What you are looking at right now | The diff you clicked, an image preview |
| **P1** | Actions you started and the active repository | Commit, checkout, refresh of the open tab |
| **P2** | Background work | Status of other repositories, automatic fetch |
| **P3** | Heavy, optional work | Metrics |

- By default **one** `git` process runs at a time (*Settings → Git → Concurrent Git
  processes*).
- Repeated requests are **coalesced**: ten quick refreshes of the same repository become
  one.
- Each command has a **timeout** (*Settings → Git → Command timeout*) and can be
  **cancelled**.
- The user interface never waits for Git: results arrive when they are ready.

## The status bar

![Status bar at the bottom of the window](/images/screen-repo-graph.png)

From left to right:

| Item | Meaning |
|---|---|
| `■ demo-app` | Active repository (in its color). |
| `main ⬆1 ⬇0` | Current branch and commits ahead / behind. `detached HEAD`, `no commits yet`, `shallow` when they apply. |
| `4 changes` | Uncommitted changes. |
| `Update 1.0.1 available` | Shown when there is a newer version; click it to open the [update window](updates.md). |
| `git 2.50.0` | The Git version in use. |
| `Git queue: idle` | Queue state. While a command runs for more than a moment: `Git: P1 fetch demo-app (2 queued)`, plus live progress. Hover for the number of commands run. |
| `Signing: ssh` / `Commits unsigned` | Whether new commits will be signed; hover for how to set it up. |
| `LFS` | The repository uses Git LFS. |

Short commands (most status refreshes take milliseconds) are not shown in the status
bar, so it does not flicker; the full list is always in **Git Output**.
