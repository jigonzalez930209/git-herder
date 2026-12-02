# Commit details

Select a commit in the graph to see it in the **Commit** view.

![Commit details](/images/screen-commit-detail.png)

| Field | Content |
|---|---|
| Message | Full subject and body. |
| **Hash** | Full hash, with a copy button. |
| **Author** | Who wrote the change, and when. |
| **Committer** | Who created the commit (differs after a rebase, cherry-pick or amend by someone else). |
| **Parents** | Parent commits; click one to jump to it in the graph. Merge commits have two or more. |
| **Signature** | *Good signature (signer)*, *Bad signature* or *Not signed*. |
| **In branches** | Every branch that contains this commit (*has this fix reached `release/1.4`?*). |
| **N changed files** | The file list, with the diff of every file below. |

Click a file in the list to show only its diff; **Show all files** goes back to the
stacked list. Each file offers **File history** and **Blame**.

## Git notes

A commit's **note** (`refs/notes/commits`) is shown under its message. **Add note…**,
**Edit note** and **Remove note** change it without rewriting the commit — its hash and
everything built on it stay the same. Use notes for things learned after the fact:
*deployed to production on 2026-12-01*, a link to the incident, a review result.
Equivalent Git: `git notes add -m "…" <hash>`, `git notes remove <hash>`.

Notes are not pushed by default; push them with `git push origin refs/notes/commits`.

## Comparing

When a comparison base is set (graph → **Compare from here**), selecting another commit
shows *Comparing a1b2c3 -> d4e5f6* and the combined diff between them instead of a single
commit. See [Commit graph](graph.md#comparing-two-commits).

## Example: is the fix released?

Select the fix commit and look at **In branches**: if `release/1.4` is listed, the fix is
in that release branch. Equivalent Git: `git branch -a --contains <hash>`.

## Browse files at this commit

**Browse files** shows every file as it was at the selected commit: click folders to go
in (the breadcrumb goes back), **Open** a read-only copy with its default app or **Save
as…** a copy anywhere.
