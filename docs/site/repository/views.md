# The activity bar views

The right side of a repository tab shows **one view at a time**, chosen from the
two-cluster icon column on the right edge (the *activity bar*) or with `Ctrl+1`..`Ctrl+7`.
Hover an icon to see its name and what it is for.

## Primary cluster (`Ctrl+1`..`Ctrl+5`)

| Shortcut | View | What it is for |
|---|---|---|
| `Ctrl+1` | [Changes](changes.md) | Working tree: stage files, hunks or lines, write the commit, view diffs. Shows a count badge. |
| `Ctrl+2` | [Commit](commit-details.md) | Details and files of the commit selected in the graph. |
| `Ctrl+3` | Refs | Segmented view for [Branches](branches.md) · [Tags](tags.md) · [Stashes](stashes.md) · [Remotes](remotes.md). |
| `Ctrl+4` | [Pull Requests](pull-requests.md) | Open pull/merge requests and CI status. Shows a count badge. |
| `Ctrl+5` | [Radar](radar.md) | Overlapping work across local and remote branches. Shows a count badge. |

## Secondary cluster (`Ctrl+6`..`Ctrl+7`)

| Shortcut | View | What it is for |
|---|---|---|
| `Ctrl+6` | [General](general.md) | Metrics, health alerts, disk usage, repository settings shortcut, and maintenance. |
| `Ctrl+7` | [Tools](tools.md) | Segmented view for Reflog · Rebase / Bisect · Range diff · Hooks · [Worktrees](worktrees.md) · [File](file.md). |

Some views open by themselves when they are what you need: opening a repository picks
**Changes** when the working tree is dirty or **Commit** when clean; selecting a commit
shows **Commit**; clicking *Uncommitted changes* shows **Changes**; *File history* or
*Blame* shows **Tools → File**. During a **merge conflict**, the conflict editor always
takes over the view until it is resolved.

The chosen view and the divider between the graph and the view are remembered.
