# Confirmations and protected branches

Actions that can lose work, or affect other people, ask first. The confirmation says
exactly what will happen and, when it applies, that it can be undone.

| Action | Confirmation |
|---|---|
| Discard changes (files, hunks, lines) | *Discard changes in N files? A safety backup is taken first.* |
| Hard reset | *Hard reset to a1b2c3? Uncommitted changes are backed up first.* |
| Delete branch | *Delete branch X? Its tip is kept as a backup ref so this can be undone.* |
| Force-delete an unmerged branch | *Force-delete branch X even though it is not merged?* |
| Delete a remote branch | *Delete remote branch X? This affects everyone using the remote.* |
| Force push | *Force-push with lease? The push is rejected if someone else pushed in the meantime.* |
| Drop a stash | *Drop stash #N?* |
| Push to a protected branch | *Push targets a protected branch.* |
| Maintenance (gc, prune, clean) | A preview of what would be done. |
| Undo | *Undo "operation"?* |
| Quit while work is running | *Git commands or terminal processes are still running.* — **Quit anyway** or cancel. |

## Protected branches

*Settings → Remotes → Protected branches* lists branch patterns that ask for
confirmation before any push. The default is:

```text
main, master, release/*
```

`*` matches any text, so `release/*` protects `release/1.4`, `release/2026-12`, etc.

## Force pushes

Git Herder only force-pushes with `--force-with-lease`: the push is refused if the
remote branch moved since your last fetch, so you cannot silently overwrite a colleague's
commits. Plain `--force` is never used.

## Rules for protected branches

Each repository can add rules for its protected branches — right-click it in the sidebar
→ **Repository settings…**:

| Rule | Refuses |
|---|---|
| **No force push** | Force pushes (even with lease) to a protected branch. |
| **Signed commits only** | Commits on a protected branch while commit signing (`commit.gpgsign`) is off. |
| **Conventional Commits only** | Commit messages on a protected branch that do not follow `type(scope): description`. |

A refused operation does not run; a message says which rule stopped it. The same window
sets the repository's auto-fetch, metrics, pull strategy and trust.
