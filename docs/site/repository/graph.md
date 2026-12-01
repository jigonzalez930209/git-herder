# Commit graph

The left half of a repository tab is the commit graph: the history of the repository,
newest first, with a lane for each line of development.

![Commit graph](/images/screen-repo-graph.png)

## Reading the graph

| Element | Meaning |
|---|---|
| Filled dot | A commit. |
| Hollow dot | A merge commit (more than one parent). |
| Hollow circle at the top | **Uncommitted changes (N)**: the working tree. Click it to open the Changes view. |
| Colored lines | Lanes. Each branch line keeps its color; curves show where branches fork and merge. |
| Green badge with branch icon | The checked-out branch (`HEAD`). |
| Blue badge | Another local branch. |
| Grey outlined badge with a cloud | A remote-tracking branch, e.g. `origin/main`. |
| Yellow badge with a tag icon | A tag. |
| Red `HEAD` badge | Detached `HEAD` (no branch checked out). |
| `stash` badge | A stash entry. |
| Columns | Summary, short hash, author, relative date. |

When a commit carries more branches and tags than fit next to its message, the extra
badges **wrap onto additional lines** and the row grows taller; the pane never gets
wider.

![Many refs on one commit at the minimum window size](/images/size-minimum-refs.png)

Hover a commit to see its full hash, author with e-mail, and exact date.

## Navigating

| Action | How |
|---|---|
| Select a commit | Click it. The Commit view shows its details and files. |
| Move the selection | `↑` / `↓` after clicking in the graph. |
| Jump to the checked-out commit | `Ctrl+Shift+H` or the **⌖** button in the toolbar. |
| Load older history | Just scroll; history loads in pages of 500 commits as you approach the end. |
| Context menu | Right-click a commit. See [Graph context menu](graph-menu.md). |

## Toolbar

| Control | What it does |
|---|---|
| **Search** (`Ctrl+F`) | Highlights commits whose message, hash or author contain the text; the others are dimmed. |
| **Filters** | Opens the filter panel (below). |
| **Branch filter** | *All branches*, or only the history reachable from one branch. |
| **⌖ Jump to HEAD** | Scrolls to and selects `HEAD`. |
| **⟳ Refresh** | Re-reads status, refs and history. |
| **Fetch / Pull / Push** | Sync with the remotes, with count badges. See [Fetch, pull and push](sync.md). |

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
