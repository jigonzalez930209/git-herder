# Repositories, groups and the sidebar

The sidebar lists every repository in your workspace. It is the place to see, at a glance,
which repositories need attention. Toggle it with `Ctrl+B` (*View → Sidebar*).

![Sidebar with repositories in every state](/images/state-diverged.png)

## Reading a repository row

| Element | Meaning |
|---|---|
| Colored stripe on the left | The repository's color (you choose it). The same color marks its tab. |
| Name | Display name (rename it without touching the folder). Shown in a warm color when the repository has uncommitted changes. |
| Second line | Current branch and the number of changed files, e.g. `main · 3 changed`. Also `detached HEAD`, `no commits yet` or `missing`. |
| `•⬆2` (green) | 2 local commits not pushed to the upstream branch. |
| `⬇1` (blue) | 1 commit on the upstream branch that you have not pulled. |
| Red badge (e.g. `MERGE`) | An operation is in progress and needs to be continued or aborted. |
| Star | Favorite: listed first in its group. |

Hover a row for the detail: `2 staged · 1 modified · 0 untracked · ⬆2 ⬇1`.

Counts are only as fresh as the last fetch. Git Herder fetches every repository when it
starts (see [Fetch, pull and push](../repository/sync.md)), and you can **Fetch all**
with `Ctrl+Shift+F`.

## Filtering

- **Filter repositories…** — type part of a name or path.
- **Changes** — only repositories with uncommitted changes.
- **Unpushed** — only repositories with commits to push.
- **Behind** — only repositories with commits to pull.

The toggles combine, so *Changes + Unpushed* shows repositories that have both.

**Example:** at the end of the day, turn on **Unpushed** to find every repository where
you committed but forgot to push.

### Saved views

**Views ▾** next to the toggles keeps filters you use often: set the text and toggles,
then **Save current filter as a view…** and name it (e.g. *Everything dirty*,
*Backend services*). Apply a view from the same menu or from the command palette
(`Ctrl+Shift+P`, type `View:`); **×** deletes it, **Clear the filter** shows everything
again.

## Groups

Groups organize repositories (e.g. *Work*, *Personal*, *Clients*).

- **Create:** *File → New group…*
- **Move a repository:** right-click it → **Move to group**, or drag it onto the group.
- **Rename / delete a group:** right-click the group header. Deleting a group keeps its
  repositories; they move to **Ungrouped**.
- Collapse or expand a group by clicking its header.
- **Actions on this group** (right-click the header): fetch, pull, push, stash or
  checkout a branch in every repository of the group, with a result per repository. See
  [Bulk actions](dashboard.md#bulk-actions).

## Repository context menu

Right-click a repository:

| Item | What it does |
|---|---|
| **Open** | Opens (or switches to) its tab. |
| **Rename…** | Changes the display name only. The folder is not touched. |
| **Color** | Picks the stripe and tab color. |
| **Add to favorites / Remove from favorites** | Pins it to the top of its group. |
| **Move to group** | Moves it to another group or to *Ungrouped*. |
| **Open in editor** | Opens the folder with your external editor (*Settings → Appearance → External editor*, e.g. `code`). |
| **Reveal in file manager** | Opens the folder in Files / Explorer / Finder. |
| **Copy path** | Copies the absolute path. |
| **Open terminal** | Opens the integrated terminal in that repository. |
| **Open worktree in a tab** | For linked worktrees: opens each one as its own repository tab. |
| **Trust (safe.directory)** | Shown when Git refuses a repository owned by another user. |
| **Locate…** | For a missing repository: point to its new location. |
| **Remove from workspace** | Removes it from Git Herder, after asking. **Files on disk are never deleted.** |

## Reordering

Drag a repository up or down to reorder it, or onto another group to move it there. The
order is saved with the workspace.

## Missing repositories

If a repository's folder is moved or deleted, its row shows **missing** and opening it
shows a banner with **Locate…** (pick the new folder) and **Remove**. Nothing is lost
from the workspace until you choose.

## Repositories owned by another user

Git refuses to work in a repository owned by another user unless it is listed in
`safe.directory`. Git Herder shows the reason and offers **Copy fix command** or **Run in
terminal**, which runs:

```sh
git config --global --add safe.directory /path/to/repository
```

Only do this for repositories you trust.
