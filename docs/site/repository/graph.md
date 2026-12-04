# Commit graph

The left half of a repository tab is the commit graph: the history of the repository,
newest first, with a lane for each line of development.

![Commit graph](/images/screen-repo-graph.png)

## Reading the graph

The graph is drawn like **Git Graph**: every line of development keeps **its own lane
and color from its first commit to its last**. The branch you work on runs straight down
the first lane; a feature branch gets the next lane, forks out of the commit it started
from and curves back in where it was merged:

<GitGraph caption="main stays in the first lane; feature/ui lives in its own lane between the fork and the merge" :commits="[
  { id: 'logo', parents: ['merge'], msg: 'feat: logo', refs: ['main'], head: true },
  { id: 'merge', parents: ['c11', 'ui'], msg: 'merge feature/ui' },
  { id: 'ui', parents: ['c4'], msg: 'feat(ui): new panel', refs: ['feature/ui'] },
  { id: 'c11', parents: ['c8'], msg: 'feat: change number 11' },
  { id: 'c8', parents: ['c5'], msg: 'feat: change number 8', tags: ['v0.2.0'] },
  { id: 'c5', parents: ['c4'], msg: 'feat: change number 5' },
  { id: 'c4', parents: ['c0'], msg: 'feat: change number 4', tags: ['v1.0.0'] },
  { id: 'c0', parents: [], msg: 'feat: change number 0' },
]" />

Two branches started from the same commit run side by side until that commit, where
both lines meet. A lane never changes color halfway, so you can follow a branch by its
color alone.

| Element | Meaning |
|---|---|
| Filled dot | A commit. |
| Hollow dot | A merge commit (more than one parent). |
| Hollow circle at the top | **Uncommitted changes (N)**: the working tree. Click it to open the Changes view. |
| Colored lines | Lanes. Each branch line keeps its color; curves show where branches fork and merge. |
| Green badge with branch icon | The checked-out branch (`HEAD`). Always shown leftmost; double-click any branch pill to check it out. |
| Blue badge | Another local branch (leftmost alongside `HEAD`). |
| Grey outlined badge with a cloud | A remote-tracking branch, e.g. `origin/main`. |
| Icon-only badges (tag, stash, PR/CI, radar, plugins) | Compact icon pills showing full details (tag/release name, stash, PR/CI, etc.) in a hover tooltip. |
| Red `HEAD` badge | Detached `HEAD` (no branch checked out). |
| Columns | Summary, short hash, author, relative date (auto-hides below 620 px unless pinned). |

Each commit's text starts **right after its own branch lines**: where many branches run
side by side the text moves right, where there are fewer it moves back left. Prefer one
aligned column? Turn off *Settings → General → Commits follow their branch*.

The hash, author and date columns have a fixed width and nothing is drawn over them.
When the pane is too narrow for the graph, the message and the columns, a **horizontal
scroll bar** appears at the bottom instead of squeezing them; hide columns in
*Filters* or use **Compact** to keep everything in view.

### Columns

Drag the left edge of a column header (*Hash*, *Author*, *Date*) to make it wider or
narrower. Right-click a header to **Move left**, **Move right** or **Reset columns**.
Widths and order are kept per repository.

### Focus a branch

Right-click a commit that carries a branch → **Focus *branch***: the commits of that
branch's history stay bright and every other commit is dimmed. The **Focus: … ×** button
in the toolbar ends it.

### Drag and drop

Drag a commit (or the branch on it) and drop it on another row: a menu offers **Merge
*branch* into *current***, **Rebase *current* onto *target*** and **Cherry-pick**, each
with a preview of how many commits it brings or replays. The usual confirmations and
the [undo journal](../safety/undo.md) apply.

### Scroll-bar markers

The vertical scroll bar shows where things are in the whole history: **green** =
`HEAD`, **amber** = tags, **yellow** = search matches, **blue** = the selected commit.
Click a marker to jump to it.

When a commit carries more branches and tags than fit next to its message, in relaxed
mode badges are clipped cleanly so they never overlap columns, while in **Compact** mode
they wrap up to 5 lines within 100 px with a vertical scroll bar when needed.

![Many refs on one commit at the minimum window size](/images/size-minimum-refs.png)

Hover a commit to see its full hash, author with e-mail, and exact date.

## Navigating

| Action | How |
|---|---|
| Select a commit | Click it. Its details unfold **under the row** (hash, parents, author, branches, message and changed files; click a file to open its full diff in the right-hand Commit view) and the Commit view shows the same commit. |
| Fold the details | Click the commit again, press `Esc` or click **×**. `Enter` folds / unfolds. Turn it off in *Filters → Open details under the commit*. |
| Move the selection | `↑` / `↓` after clicking in the graph. |
| Jump to the checked-out commit | `Ctrl+Shift+H` or the **⌖** button in the toolbar. |
| Load older history | Just scroll; history loads in pages of 500 commits as you approach the end. |
| Context menu | Right-click a commit. See [Graph context menu](graph-menu.md). |

## Toolbar

| Control | What it does |
|---|---|
| **Search** (`Ctrl+F`) | Highlights commits whose message, hash or author contain the text, or jumps to a tag, branch, hash prefix or date (`YYYY-MM-DD`) on `Enter`. |
| **Filters** | Opens the filter panel (below) and shows an active-filter count badge. |
| **Compact** (icon toggle) | Only the graph and the message: hides the hash, author and date columns. |
| **Collapse merged** (icon toggle) | Only `HEAD` and the branches not merged into it yet; merged branches fold into their merge commit. |
| **Focus: *branch* ×** | Shown while a branch is focused; click to see every branch again. |
| **Branch filter** | *All branches*, or only the history reachable from one branch. |
| **⌖ Jump to HEAD** | Scrolls to and selects `HEAD`. |
| **⟳ Refresh** | Re-reads status, refs and history. |
| **Fetch / Fetch all & update / Pull / Push / ⋯** | Sync with the remotes, with count badges and overflow actions. See [Fetch, pull and push](sync.md). |

### Filters

| Filter | Effect | Equivalent Git |
|---|---|---|
| **Author** | Only commits by this author (name or e-mail fragment). | `git log --author=…` |
| **Path** | Only commits touching this file or folder. | `git log -- path` |
| **First parent only** | Follows only the first parent of merges: the "main line". | `git log --first-parent` |
| **Current branch only** | Only history reachable from `HEAD`. | `git log HEAD` |
| **Hide remote branches** | Hides remote-tracking branches and their badges. | — |
| **Hide tags** | Hides tag badges. | — |
| **Stable branch colours** | A branch keeps the same color across reloads. | — |
| **Columns: Hash / Author / Date** | Show or hide each column. | — |
| **Open details under the commit** | Clicking a commit unfolds its details under the row. | — |

Filters are saved per repository.

**Examples**

- *What changed in the payment module this year?* → Filters → **Path** `src/payments`.
- *What did Ana merge into main?* → Branch filter **main**, **First parent only**, search `Ana`.
- *Find the commit that mentions JIRA-1234* → `Ctrl+F`, type `JIRA-1234`.

## Comparing two commits

Right-click a commit → **Compare from here**. Then select any other commit: the Commit
view shows the diff *between the two* (`Comparing a1b2c3 -> d4e5f6`). The base row is
outlined in the graph. **Stop comparing** in the same menu ends it.

Equivalent Git: `git diff a1b2c3 d4e5f6`.

## Detached HEAD

When no branch is checked out (after checking out a commit or a tag), the graph shows a
red `HEAD` badge and the status bar says *detached HEAD*. Create a branch there
(**New branch here…**) to keep any commits you make.

![Detached HEAD](/images/state-detached.png)

## Performance

Only the visible rows are drawn, and the lane layout is incremental, so repositories
with hundreds of thousands of commits scroll smoothly. History is read in pages, and the
graph keeps showing the current rows while a reload is in progress (no flashing after a
fetch or a commit).
