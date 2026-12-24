# Git Herder

**Git Herder** is a native desktop application, written in Rust, for managing *all* your
local Git repositories from a single window. It is built for people who juggle many
repositories at once: a sidebar shows every repository and its state, each repository
opens in its own tab with a commit graph, an inspector and metrics, and an integrated
terminal sits underneath.

![The main window: sidebar, commit graph, metrics and activity bar](/images/screen-repo-graph.png)

## What it is for

- **Seeing the state of many repositories at a glance**: which ones have uncommitted
  changes, unpushed commits, commits to pull, or an operation (merge, rebase…) in
  progress.
- **Everyday Git work without leaving the app**: staging down to single lines, writing
  commits, browsing history, branching, merging, rebasing, stashing, tagging, working
  with remotes, worktrees and submodules.
- **Understanding a repository**: disk usage, commit activity, churn, authors and health
  alerts (large files, merged branches, fragmented `.git`…).
- **Never losing work**: destructive actions are confirmed and can be undone from an
  operations journal.

## Design principles

| Principle | What it means for you |
|---|---|
| **Sequential Git** | Every Git command goes through one prioritized queue. Opening 50 repositories never starts 50 `git` processes; what you click always runs first. |
| **Your Git, unchanged** | Uses the `git` on your `PATH` with your `~/.gitconfig`, SSH agent, credential helpers and signing keys. No accounts, no stored passwords. |
| **Safe by default** | Confirmations for destructive actions, an undo journal, force pushes only with `--force-with-lease`, and repositories that cannot run programs until you trust them. |
| **Private** | No telemetry. The only network traffic is the Git commands you run and the check for a newer version, which can be turned off. |
| **Fast and native** | No web view. Cold start in milliseconds, virtualized lists, a graph that handles hundreds of thousands of commits. |

## How this documentation is organized

- **Getting started**: install, add your first repositories and learn the layout.
- **Workspace**: the sidebar, groups, tabs, the dashboard and the command palette.
- **Working in a repository**: the commit graph and its menu, syncing with remotes,
  staging and committing, diffs, and every view of the activity bar.
- **Safety**: undo, confirmations, trusted repositories and authentication.
- **The app**: console, Git queue, every setting, shortcuts, appearance, command line,
  privacy and troubleshooting.
- **Project**: the full changelog and how to contribute.

Each page explains *what a feature is for*, *how to use it*, and, where it helps, the
equivalent Git command so you always know what is happening underneath.
