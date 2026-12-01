# Remotes

A **remote** is another copy of the repository you sync with, usually on a server
(`origin`). The **Remotes** view lists each remote with its URL.

## Add a remote

**Add remote…**: enter a name and URL.

![Add remote dialog](/images/dialog-add-remote.png)

```text
Name: upstream
URL:  https://github.com/original-owner/project.git
```

Equivalent Git: `git remote add upstream https://github.com/original-owner/project.git`.

## Per-remote actions

| Action | What it does | Equivalent Git |
|---|---|---|
| **Fetch** | Fetches only this remote. | `git fetch upstream` |
| **Prune** | Removes remote-tracking branches that no longer exist on the remote. | `git remote prune upstream` |
| **Remove** | Removes the remote from the configuration (your commits are not touched). | `git remote remove upstream` |

## Example: keep a fork up to date

1. Add `upstream` pointing at the original project.
2. **Fetch** `upstream`.
3. In the graph, right-click `upstream/main` → **Merge into current branch** (or
   **Rebase current branch onto this**) while on your `main`.
4. Push to `origin`.
