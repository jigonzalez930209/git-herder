# First steps

The first time you open Git Herder the workspace is empty:

![Welcome screen](/images/screen-welcome.png)

## 1. Add repositories

There are three ways to bring repositories into the workspace:

| How | Where | What it does |
|---|---|---|
| **Add repository…** (`Ctrl+O`) | *File* menu, sidebar `+` button, welcome screen | Pick a folder. Any folder inside a repository works: Git Herder resolves the repository root. |
| **Scan folder for repositories…** | *File* menu, sidebar `+` | Pick a root folder (e.g. `~/code`); every repository below it is added. Useful the first time. |
| **Clone repository…** (`Ctrl+Shift+O`) | *File* menu, sidebar `+` | Clone a URL into a folder and add it. |

You can also pass a path on the command line: `git-herder ~/code/my-project`
(see [Command line](../app/cli.md)).

### Example: cloning

![Clone dialog](/images/dialog-clone.png)

1. Press `Ctrl+Shift+O`.
2. Paste the URL, e.g. `https://github.com/rust-lang/mdBook.git` or
   `git@github.com:me/project.git`.
3. Choose the destination folder and, optionally, a group.
4. Optional: **Shallow** with a depth (only the last *N* commits) or **Partial clone
   (blobless)** (all history, file contents downloaded on demand). Both make large
   repositories much faster to clone.
5. Press **Clone**. Progress is shown live, and the clone can be cancelled.

Equivalent Git: `git clone --depth 1 <url> <folder>` or `git clone --filter=blob:none <url> <folder>`.

## 2. Organize

Right-click a repository in the sidebar to **rename** it (display name only), pick a
**color**, add it to **favorites** or **move it to a group**. Create groups with
**File → New group…**. Drag repositories to reorder them or move them between groups.
See [Repositories, groups and the sidebar](../workspace/sidebar.md).

## 3. Open a repository

Click a repository to open it in a tab. The tab shows the [commit graph](../repository/graph.md)
on the left and, on the right, the view chosen in the [activity bar](../repository/views.md)
(metrics by default). The integrated [console](../app/console.md) opens with `Ctrl+J`.

## 4. Make your first commit

1. Edit a file in your editor. Git Herder notices the change by itself (file watcher).
2. Click the **Changes** icon in the activity bar (it shows a badge with the number of changes).
3. Stage what you want: a whole file with **+**, a hunk with **Stage hunk**, or single
   lines by clicking their line numbers. See [Changes](../repository/changes.md).
4. Type a message and press **Commit** (or `Ctrl+Enter`). If nothing is staged, the
   button becomes **Commit all N changes**.
5. Push with the push button in the graph toolbar. See [Fetch, pull and push](../repository/sync.md).

Made a mistake? Open **Operations / Undo** in the console and undo the commit.
See [Undo and recovery](../safety/undo.md).

## 5. Learn the shortcuts

`Ctrl+Shift+P` opens the [command palette](../workspace/palette.md): every command,
repository, branch, commit and changed file, searchable. `Ctrl+K` lists all
[keyboard shortcuts](../app/shortcuts.md).

> On macOS, `Ctrl` in this documentation means `Cmd`.
