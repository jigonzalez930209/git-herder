# The window at a glance

![Main window](/images/screen-repo-graph.png)

```text
┌──────────────────────────────────────────────────────────────────────────┐
│ Title bar: File · Repository · View · Terminal · Help        _  □  ×     │
├──────────────┬───────────────────────────────────────────────────────────┤
│              │ Tab strip: one tab per open repository (+ Workspace)      │
│  Sidebar     ├────────────────────────────────┬────────────────────┬─────┤
│              │ Graph toolbar                  │ Active view        │  A  │
│  filter      │                                │ (General, Changes, │  c  │
│  groups      │ Commit graph                   │  Commit, Branches, │  t  │
│  repositories│ (virtualized list)             │  …)                │  i  │
│              │                                │                    │  v. │
│              ├────────────────────────────────┴────────────────────┴─────┤
│              │ Console: Terminal · Git Output · Operations / Undo        │
├──────────────┴───────────────────────────────────────────────────────────┤
│ Status bar: repository · branch ⬆ahead ⬇behind · changes · Git queue …   │
└──────────────────────────────────────────────────────────────────────────┘
```

| Area | What it is for | Learn more |
|---|---|---|
| **Title bar** | Menus. The free space drags the window; double-click maximizes. | [Shortcuts](../app/shortcuts.md) |
| **Sidebar** | Every repository with its status, grouped and filterable. `Ctrl+B` hides it. | [Sidebar](../workspace/sidebar.md) |
| **Tab strip** | Open repositories and the Workspace dashboard. | [Tabs](../workspace/tabs.md) |
| **Graph toolbar** | Unified search/go-to, filters, branch filter, jump to HEAD, icon toggles (*Compact*, *Collapse merged*), refresh, sync & `⋯` overflow menu. | [Graph](../repository/graph.md), [Sync](../repository/sync.md) |
| **Commit graph** | History with branch lanes and ref badges. | [Graph](../repository/graph.md) |
| **Activity bar** | Two-cluster icon column on the right edge (`Ctrl+1`..`Ctrl+7`); picks the view shown beside the graph. | [Views](../repository/views.md) |
| **Console** | Terminal, Git command log, operations journal. `Ctrl+J` toggles it. | [Console](../app/console.md) |
| **Status bar** | Interactive indicators: click branch → Refs, changes → Changes, LFS → Worktrees, queue → Git Output, Read-only → Settings → Git. | [Git queue](../app/queue.md) |
| **Banners** | Appear under the toolbar for things that need attention: an operation in progress, authentication needed, an untrusted configuration, a missing repository… | below |

## Banners

Banners explain a situation and offer the actions that resolve it:

| Banner | Actions |
|---|---|
| *Merge / rebase / cherry-pick / revert in progress — N conflicted files* | **Continue**, **Skip**, **Abort** |
| *… needs credentials* | **Run in terminal** (runs the same command interactively) |
| *This repository's own config runs programs (…)* | **Trust repository** |
| *Git refuses this repository: owned by another user (safe.directory)* | **Copy fix command**, **Run in terminal** |
| *Repository not found at …* | **Locate…**, **Remove** |
| *Git was not found or is too old* | — (install or update Git) |
| *Long command running (fetch, pull, push, clone)* | live progress and **Cancel** |
| *Git Herder did not close cleanly last time* | your session was restored |
| *The workspace file was corrupted…* | it was restored from the last backup |

## Resizing

Every split (sidebar, graph/view, view internals such as the file list and the diff, the
console) has a draggable divider, and the sizes are remembered. At small window sizes
columns of the graph are dropped automatically (the *Date* column hides automatically
below 620 px unless you pinned column widths; author and hash can be toggled in
*Filters*) and toolbars stay compact, so nothing is cut off.
