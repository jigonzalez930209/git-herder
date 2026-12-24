# Settings

Open with `Ctrl+,` (*File → Settings*). The unified Settings window has seven tabs:
**General**, **Git**, **Terminal**, **AI**, **Plugins**, **Privacy**, and **Shortcuts**.
Changes apply immediately and are saved with the workspace.

![Settings](/images/dialog-settings.png)

## General

### Appearance

| Setting | Default | What it does |
|---|---|---|
| **Theme** | GitHub Dark | One of nine themes: GitHub Light, GitHub Dark, GitHub Dark Dimmed, Dracula, Dracula Soft, Alucard, One Dark Pro, One Dark Pro Darker, One Dark Pro Light. |
| **Follow system light/dark** | On | Switches between a light and a dark theme with your OS. |
| **Language** | English | English or Español. |
| **UI scale** | 100% | 75%, 90%, 100%, 110%, 125%, 150%, 175%, 200%. |
| **Reduce motion** | Off | Turns off animations. |
| **Commits follow their branch** | On | In the commit graph, each row's text starts right after its own branch lines, so commits sit next to their branch. Off: every row's text starts in one aligned column after the widest lane. |
| **External editor** | (system default) | Command used by *Open in editor*, e.g. `code`, `subl`, `idea`, `gedit`. |

## Git

### Git scheduler

| Setting | Default | What it does |
|---|---|---|
| **Concurrent Git processes** | 1 | How many `git` processes may run at once (1–4). **1 keeps Git strictly sequential and is recommended.** |
| **Command timeout** | 120 s | A Git command running longer is cancelled (5–3600 s). |
| **File watcher debounce** | 600 ms | How long to wait after file changes before refreshing (50–5000 ms). Raise it if a build tool writes many files. |

### Remotes

| Setting | Default | What it does |
|---|---|---|
| **Fetch on start-up** | On | Fetches every repository once, in the background, when the app opens. |
| **Automatic fetch** | Off | Fetches every repository periodically. |
| **Fetch interval** | 30 min | 5–1440 minutes. |
| **Default pull strategy** | Git config | *Git config*, *Fast-forward only*, *Merge* or *Rebase*. See [pull strategies](../repository/sync.md#pull-strategies). |
| **Protected branches** | `main, master, release/*` | Pushes to matching branches ask for confirmation. |

### Commits

| Setting | Default | What it does |
|---|---|---|
| **Lint Conventional Commits** | Off | Checks the subject against `type(scope): description`. |
| **Add Signed-off-by by default** | Off | Pre-checks *Sign-off* in the commit box. |
| **Warn about staged files larger than** | 5 MB | 1–4096 MB. |

### Analytics

| Setting | Default | What it does |
|---|---|---|
| **Compute repository metrics** | On | Turns the [General view](../repository/general.md) metrics on or off. |

## Terminal

| Setting | Default | What it does |
|---|---|---|
| **Shell** | (login shell) | Program for the integrated terminal, e.g. `/bin/zsh`, `pwsh`, `bash`. Empty uses your login shell. |
| **Scrollback lines** | 10 000 | Lines kept per terminal (100–200 000). |

## AI

Configure optional AI commit message and conflict explanation helpers (see [AI helpers](ai.md)).

## Plugins

Manage installed plugins, inspect permissions, and enable or reload them (see [Plugins](../guide/plugins.md)).

## Privacy

| Setting | Default | What it does |
|---|---|---|
| **Check for updates** | On | At the start, asks GitHub for the newest version. See [Updates](updates.md). |
| **Download updates automatically** | On | Downloads it in the background too. Installing always asks first. |
| **OS notifications** | Off | System notifications when a long operation (fetch, pull, push) finishes or fails while the window is not focused. |

Also here:

- **Export settings… / Import settings…** — save your settings to a file and load them on
  another machine (importing preserves local security-sensitive settings such as `shell`,
  `editor`, `diff_tool`, `merge_tool`, `AI`, and `plugin_consents`).
- **Export diagnostics…** — see [Privacy, files and diagnostics](privacy.md).

## Shortcuts

Every shortcut can be changed: click a command and type a chord such as `Ctrl+Shift+P`.
Invalid chords are shown in red. Pressing `Ctrl+K` opens Settings directly on this tab.
See [Keyboard shortcuts](shortcuts.md).

## Advanced (workspace file)

A few settings have no UI yet and can be edited in `workspace.json` while the app is
closed:

| Key | Default | Meaning |
|---|---|---|
| `poll_interval_secs` | 30 | Polling interval for repositories that cannot be watched. |
| `analytics_max_commits` | 50 000 | History depth analyzed for metrics. |
| `diff_cache_mb` | 64 | Memory for cached diffs of background tabs. |
| `backup_retention_days` | 30 | How long undo backups are kept. |
