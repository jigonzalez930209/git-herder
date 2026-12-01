# Git Herder — User Guide

Git Herder manages all your local Git repositories from one native window: a sidebar
with every repository, one tab per repository (commit graph on the left, metrics
top-right, inspector bottom-right) and an integrated terminal.

## Install

| Platform | Package | Notes |
|---|---|---|
| Linux | `.deb`, `.rpm`, `.AppImage` | Installs `git-herder`, a desktop entry and icons. |
| Windows | `.msi` / `.exe` | The executable carries the application icon. |
| macOS | `.dmg` with `Git Herder.app` | Signed and notarized. |

Requirements: **Git 2.36 or newer** on `PATH`. If Git is missing or too old, the app
shows a banner with the detected version instead of failing silently.

Command line:

```
git-herder [PATH]     open (or focus) the running window and add / activate PATH
git-herder --version
```

Only one instance runs at a time; a second invocation forwards `PATH` to it.

## First steps

1. **Add repositories**: `Ctrl+O` (a folder), *Scan folder for repositories…* (a root
   folder, recursively), or *Clone repository…* (`Ctrl+Shift+O`).
2. **Organise**: right-click a repository to rename it, pick a colour, add it to
   favourites or move it into a group. Drag repositories to reorder or regroup them.
3. **Read the sidebar**: a coloured stripe per repository, `⬆N` unpushed commits,
   `⬇N` commits to pull, the branch and the number of changed files, and a red badge
   when a merge / rebase / cherry-pick / bisect is in progress. Missing repositories
   offer *Locate…* and *Remove*.

## Working in a repository tab

- **Graph**: search by message, hash or author; filter by author, path or branch;
  first-parent, current-branch-only, hide remotes / tags, stable branch colours and
  visible columns (*Filters*). `Ctrl+Shift+H` jumps to `HEAD`. Right-click a commit
  for checkout, branch, tag, merge, rebase, cherry-pick, revert, reset, compare and
  copy actions.
- **Changes**: stage / unstage files, hunks or single lines (click line numbers to
  select lines). Discard always keeps a backup. The commit box shows the 50/72
  counters, Conventional Commits hints, signing status, co-authors and warnings for
  large files, likely secrets, conflict markers and mixed line endings.
- **Diff viewer**: unified or side-by-side, word-level highlights, whitespace toggle,
  lightweight syntax highlighting and a before/after preview for images.
- **Other tabs**: Commit details (signature, containing branches), Branches, Stashes,
  Tags, Remotes, Worktrees & submodules, File history / blame, Tools (interactive
  rebase planner, bisect assistant, risky repository configuration).
- **Conflicts**: a banner offers *Continue / Skip / Abort*; the built-in 3-way view
  resolves each conflicting hunk with *Ours / Theirs / Both*.
- **Metrics**: disk usage (tracked, `.git`, ignored, untracked, temporary), commit
  frequency, weekday × hour activity, churn, authors (`.mailmap`-aware) and health
  alerts. Maintenance actions (`gc`, `prune`, `clean`) always show a preview first.

## The sequential Git queue

Every Git command the app runs goes through **one prioritised queue**: never more than
one `git` process at a time (configurable in *Settings → Git*). What you click runs
first; background refreshes and analytics wait. The status bar shows the queue, and
the **Git Output** tab of the bottom panel lists every command with its duration and
exit code (filter, copy as command). Long commands (fetch, pull, push, clone) show
live progress in a banner with a **Cancel** button.

## Undo and recovery

Every mutating operation is recorded in the **Operations / Undo** tab. Commit, amend,
reset, discard, branch delete and stash drop can be undone:

- refs are restored from backup refs under `refs/git-herder/backup/`;
- discarded files are restored byte-for-byte from a safety backup;
- undo refuses to run if newer work happened on top, so it never overwrites it.

Destructive actions (hard reset, discard, deleting branches, force push) always ask
for confirmation. Pushes to protected branches (*Settings → Git*) ask as well, and
force pushes use `--force-with-lease` only.

## Authentication

Git Herder uses your own Git setup: `~/.gitconfig`, `~/.ssh/config`, `ssh-agent`, OS
credential helpers and GPG / SSH signing keys. It never stores credentials.

Background commands cannot answer prompts. When a remote needs a password, passphrase
or 2FA, a banner offers **Run in terminal**: the same command runs in the integrated
terminal, where you can answer interactively.

Troubleshooting:

| Symptom | Check |
|---|---|
| "authentication required" | `ssh-add -l` lists your key; `git fetch` works in a normal terminal. |
| HTTPS asks every time | Configure a credential helper (`git config --global credential.helper …`). |
| Signed commits fail | `git config commit.gpgsign`, `gpg.format`, `user.signingkey`; test `git commit -S` in the terminal. |
| "dubious ownership" | Use the banner's *Copy fix* / *Run in terminal* (`safe.directory`). |
| `index.lock` exists | Another Git process is running, or crashed; the error names the lock file. |

## Trusted repositories

A repository's own configuration (`.git/config` and the files it includes) can make
ordinary Git commands run programs: filter drivers on `status`, `textconv` on `diff`
and `blame`, `core.fsmonitor`, hooks on commit, `core.sshCommand` on fetch. A repository
received as an archive or copied folder brings that configuration with it.

Until you trust a repository, Git Herder runs every Git command with those settings
turned off and its hooks disabled. Your own global configuration (credential helpers,
Git LFS, signing) is not affected. When a repository defines such settings, a banner
names them; **Trust repository** turns them back on for that repository only.
Trust only repositories whose configuration you know.

The integrated terminal is your own shell: commands you type there use the repository's
configuration as Git normally would.

## Keyboard shortcuts

`Ctrl` is `Cmd` on macOS. All shortcuts can be changed in *Settings → Shortcuts*;
*Help → Keyboard shortcuts* (`Ctrl+K`) shows where each one applies.

| Shortcut | Action |
|---|---|
| `Ctrl+Shift+P` | Command palette (commands, repositories, branches, commits, changed files) |
| `Ctrl+P` | Go to repository |
| `Ctrl+B` / `Ctrl+J` | Toggle sidebar / console |
| `Ctrl+,` | Settings |
| `Ctrl+K` | Keyboard shortcuts |
| `Ctrl+O` / `Ctrl+Shift+O` | Add repository / Clone |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` / `Ctrl+W` | Next / previous / close tab |
| `Ctrl+Shift+D` | Workspace dashboard |
| `Ctrl+Shift+F` / `F5` | Fetch all / Refresh all |
| `Ctrl+F` / `Ctrl+Shift+H` | Search commits / Jump to HEAD |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Ctrl+Shift+C` | High contrast |
| `Ctrl+Q` | Quit |

## Privacy and files

No telemetry. Network traffic happens only for Git commands you trigger, the opt-in
automatic fetch and the opt-in update check (both off by default).

Data lives in the configuration folder (`GIT_HERDER_CONFIG_DIR` overrides it):
Linux `~/.config/git-herder`, macOS `~/Library/Application Support/git-herder`,
Windows `%APPDATA%\git-herder`.

| File | Purpose |
|---|---|
| `workspace.json` | Repositories, groups, colours, settings and session (versioned, migrated automatically; a corrupt file is kept aside and restored from backup). |
| `journal.json` | Undo journal. |
| `analytics.sqlite` | Metrics cache (safe to delete). |
| `logs/` | Rotating logs. |
| `crashes/` | Crash reports; after a crash the session is restored. |

*Settings → Privacy → Export diagnostics* writes a report with paths, user names and
e-mail addresses removed.
