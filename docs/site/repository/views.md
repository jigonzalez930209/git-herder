# The activity bar views

The right side of a repository tab shows **one view at a time**, chosen from the icon
column on the right edge (the *activity bar*), in the style of VS Code. Hover an icon to
see its name and what it is for.

| Icon | View | What it is for |
|---|---|---|
| 〰 | [General](general.md) | Metrics, health alerts, disk usage and maintenance. The default view. |
| ± | [Changes](changes.md) | Working tree: stage files, hunks or lines, write the commit, view diffs. Shows a count badge. |
| ⊸ | [Commit](commit-details.md) | Details and files of the commit selected in the graph. |
| ⑂ | [Branches](branches.md) | Local and remote branches: checkout, merge, rebase, rename, delete, upstream. |
| ▭ | [Stashes](stashes.md) | Saved stashes: show, apply, pop, drop. |
| 🏷 | [Tags](tags.md) | Tags: push and delete. |
| ☁ | [Remotes](remotes.md) | Configured remotes: add, fetch, prune, remove. |
| 🗀 | [Worktrees](worktrees.md) | Linked worktrees and submodules. |
| ⟲ | [File](file.md) | History and blame of a file. |
| 🔧 | [Tools](tools.md) | Interactive rebase planner, bisect assistant, risky configuration. |

Some views open by themselves when they are what you need: selecting a commit shows
**Commit**, clicking *Uncommitted changes* shows **Changes**, *File history* or *Blame*
shows **File**. During a **merge conflict**, the conflict editor always takes over the
view until it is resolved.

The chosen view and the divider between the graph and the view are remembered.
