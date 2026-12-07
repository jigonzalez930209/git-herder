# Undo and recovery

Every operation that changes a repository is recorded in a journal. Open it in the
console: **Operations / Undo** (`Ctrl+J`, then the tab).

![Operations / Undo](/images/screen-console-operations.png)

Each entry shows when it ran, what it was and its outcome. **Undo** is offered for the
operations that can be safely reverted; *Repository → Undo last operation* (also in the
command palette) undoes the most recent one.

## What can be undone

| Operation | Undo does |
|---|---|
| **Commit** / **Amend** | Moves the branch back to the previous commit; the changes stay **staged**. |
| **Reset** (soft, mixed, hard) | Moves the branch back to where it was, preserving the reset mode (a hard reset also restores backed-up uncommitted changes). |
| **Merge**, **Rebase**, **Cherry-pick**, **Revert** | Moves the branch back to its tip before the operation. |
| **Checkout** | Returns to the previous branch or commit. |
| **Create branch** | Deletes the branch again if it has not moved (switching back first if checked out). |
| **Delete branch** | Recreates it at its old tip. |
| **Discard changes** / **Delete file** | Restores the files byte for byte from the safety backup. |
| **Drop stash** | Restores the stash. |

Fetch, pull, push, tag, stash push/pop and renames are recorded for reference but not
undone (a push, for example, cannot be taken back from the server).

## How it works

- **Backup refs.** Before moving or deleting a branch, its previous tip is saved under
  `refs/git-herder/backup/…`. Commits are never really lost.
- **File backups.** Discarded or deleted files are copied aside before Git touches them.
- **Stash records.** A dropped stash's commit is recorded so it can be restored.

## Safety rule: undo never overwrites newer work

Undo refuses if newer work happened on top — for example, you committed, then made
another commit, and try to undo the first. It explains why instead of overwriting
anything. Undo the newer operation first, or use the graph to reset by hand.

## Retention

Backups are kept for 30 days by default (setting `backup_retention_days` in
`workspace.json`).

## Example

You ran **Discard all** on the wrong repository.

1. `Ctrl+J` → **Operations / Undo**.
2. The top entry is *Discard changes*. Press **Undo**, confirm.
3. Every file is back exactly as it was.
