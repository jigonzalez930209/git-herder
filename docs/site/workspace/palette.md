# Command palette and Go to repository

## Command palette — `Ctrl+Shift+P`

One search box for everything. Type a few letters; results are fuzzy-matched.

![Command palette](/images/dialog-command-palette.png)

What it finds:

| Kind | Example | What happens |
|---|---|---|
| Commands (prefixed with `>`) | `> Fetch all` | Runs the command. Its shortcut is shown on the right. |
| Repository actions (active tab) | `> Pull`, `> Push`, `> Stage all changes`, `> New branch…`, `> Stash changes`, `> Undo last operation`, `> Open terminal` | Runs it on the active repository. |
| Repositories | `api` | Opens the repository. |
| Branches (active tab) | `Checkout feature/login` | Checks the branch out. |
| Changed files (active tab) | `Open src/main.rs` | Shows the file's diff. |
| Commits (active tab, loaded history) | `3866d38 fix: lock` | Selects the commit in the graph. |

Use `↑`/`↓` to move, `Enter` to run, `Esc` to close.

**Examples**

- `Ctrl+Shift+P`, type `fea log`, `Enter` → checks out `feature/login`.
- `Ctrl+Shift+P`, type `>und`, `Enter` → undoes the last operation.

## Go to repository — `Ctrl+P`

The same palette, limited to repositories: the fastest way to jump between many
repositories.

![Go to repository](/images/dialog-quick-open.png)
