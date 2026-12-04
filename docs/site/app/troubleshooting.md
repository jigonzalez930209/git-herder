# Troubleshooting

## Git

| Problem | Solution |
|---|---|
| Banner *Git was not found: read-only mode* | You can browse but not change anything ([Read-only mode](read-only.md)). Install Git 2.36+ and make sure `git --version` works in a terminal. On macOS: `xcode-select --install` or Homebrew. Restart the app. |
| *authentication required* | See [Authentication](../safety/authentication.md); use **Run in terminal**. |
| *Git refuses this repository: owned by another user* | Use the banner's **Copy fix command** (`git config --global --add safe.directory <path>`). |
| *another Git process holds the lock* | Another Git (an IDE, a terminal) is running. If none is, a crash left `.git/index.lock`; delete it. |
| *rejected, pull first* | The remote has new commits. Pull, then push. |
| *a hook rejected the operation* | Read the hook's output in **Git Output**. *Skip hooks* bypasses commit hooks if you must. |
| Filters / LFS / hooks do not run | The repository is not trusted. See [Trusted repositories](../safety/trust.md). |

## Repositories

| Problem | Solution |
|---|---|
| A repository shows **missing** | It was moved or deleted. **Locate…** or **Remove**. |
| Counts in the sidebar are stale | Counts compare with what was last fetched. `Ctrl+Shift+F` (Fetch all). |
| Changes made outside the app do not appear | Press `F5`. On network or unusual file systems, watching may not work and polling (every 30 s) is used. |
| A huge repository is slow to open | History loads in pages; metrics run in the background. Consider a [partial clone](../getting-started/first-steps.md#example-cloning). |

## The app

| Problem | Solution |
|---|---|
| Window is too small / text too big | `Ctrl+0` resets zoom; *Settings → General → UI scale*. |
| The app crashed | Restart it: your session is restored. Please attach the report from `crashes/` and an export of diagnostics to an issue. |
| Settings got corrupted | The app restores `workspace.json` from its last backup automatically and tells you. |
| Want a clean start | Quit, then move the [configuration folder](privacy.md#where-data-lives) away. |

## Reporting a bug

Open an issue on [GitHub](https://github.com/jigonzalez930209/git-herder/issues) with:

1. Version (*Help → About*) and OS.
2. Steps to reproduce.
3. The diagnostics file (*File → Export diagnostics…*, sanitized automatically).
