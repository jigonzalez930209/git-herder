# Development Roadmap: Git Herder — Native Multi-Repository Git Manager in Rust (`crisol`)

> **Target version:** `1.0.0-rc.1`
> **Stack:** 100% native Rust + [`crisol`](https://jigonzalez930209.github.io/crisol/) (`egui`/`eframe`)
> **UX inspiration:** **VS Code**-style workbench, **GitHub Desktop**-style multi-project management, and **Git Graph / GitKraken**-style branch graph.

---

## 1. Product Vision and Design Principles

Build a native, ultra-fast, low-memory desktop application written entirely in Rust to manage **all local repositories and their commits from a single workbench**, keeping the system's native Git authentication and avoiding performance collapse when dozens of repositories are open at once.

### Non-Negotiable Architectural Principles
1. **Sequential, Deterministic Git by Default:** No uncontrolled bursts of `git` subprocesses at startup. Every operation goes through a **sequential orchestrator with a priority queue**, deduplication, cooperative cancellation and incremental caching.
2. **Transparent Local Git Authentication:** The user's local environment is fully respected (`~/.gitconfig`, `~/.ssh/config`, `ssh-agent`, OS credential helpers, GPG/SSH signing keys). No proprietary OAuth flows, no parallel credential storage.
3. **Strict Model / UI Separation:** Following the `crisol` ecosystem philosophy, all Git, metrics, cache and terminal logic lives in crates independent of `egui`, enabling exhaustive automated testing without a GUI.
4. **Verified Progression ("Test-Before-Advance"):** No milestone advances without passing its automated test battery (synthetic repositories, load tests and UI tests with `egui_kittest`).
5. **Never Lose User Work:** Every destructive operation (discard, reset `--hard`, branch delete, force push, clean) requires explicit confirmation and, where possible, is recoverable through an **undo journal backed by the reflog and automatic safety stashes**.
6. **Privacy by Default:** No telemetry. No network traffic other than the Git operations the user (or an opt-in setting) triggers and the update check, which can be turned off. Diagnostics are local and sanitized before export.

---

## 2. Visual Architecture and `crisol` Mapping (v1.12+)

The application builds directly on the `crisol` workbench shell (`chrome`, `components`, `app`, `commands`, `theme`, `crisol-plot`):

```text
+-----------------------------------------------------------------------------------+
| [TitleBar: crisol::show_title_bar] Menus (File, Repo, View, Terminal) | Palette   |
+----------------------+------------------------------------------------------------+
|                      | [TabStrip: crisol::show_tab_strip]                         |
|  SIDEBAR             | [● MyApi (blue)] [● Frontend (green) •] [● Core (orange)]  |
|  (Groups / Repos /   +-----------------------------+------------------------------+
|   Worktrees)         |                             |  TOP-RIGHT PANEL             |
|                      |  LEFT HALF OF THE TAB       |  Repo Metrics & Health       |
|  [Filter / Search]   |                             |  - Disk: Total / .git /      |
|                      |  Branch Graph (Git Graph)   |    Ignored / Temporary       |
|  ▾ Work              |  + Virtualized Commit List  |  - Commit Frequency chart    |
|    ■ MyApi      •2↑  |                             |    (crisol-plot)             |
|      main (dirty: 3) |   *  a1b2c3  feat: parser   |  - Churn, branches, ahead/   |
|    ■ Frontend   •1↑  |   |\                        |    behind                    |
|      feat/ui         |   | * d4e5f6 fix: lock      +------------------------------+
|  ▾ Personal          |   |/                        |  BOTTOM-RIGHT PANEL          |
|    ■ Core            |   *  789abc  chore: init    |  Contextual Inspector        |
|      develop         |                             |  [Changes] [Commit] [Diff]   |
|    ■ Scripts (clean) |                             |  [Branches] [Stashes]        |
|  + Active worktrees  |                             |  - Stage/Unstage per file    |
|                      |                             |    and per hunk + Commit Box |
+----------------------+-----------------------------+------------------------------+
| [COLLAPSIBLE BOTTOM PANEL] Integrated Console (PTY in active project's CWD)       |
| [Terminal: MyApi] [Git Output / Audit Log] [Operations / Undo]                    |
+-----------------------------------------------------------------------------------+
| [StatusBar: crisol::show_status_bar] Repo | Branch | Git Queue: Idle (0) | Auth: SSH|
+-----------------------------------------------------------------------------------+
```

### Key `crisol` Component Details
* **Window and Chrome:** `crisol::native_options`, `ensure_undecorated`, `handle_window_edges`, `show_title_bar`, `show_tab_strip`, `show_status_bar`, `split_panes`, `banner`.
* **Multi-Repository Sidebar:** Built on `show_tree` (`TreeNode`, `TreeState`, `MaterialIcons`) extended with custom rendering for:
  * **Per-project color scheme:** Configurable color stripe/dot per repository, replicated on its tab (`TabItem`), console header and status bar.
  * **Repository groups:** User-defined, collapsible groups (e.g. *Work*, *Personal*, *Clients*), with drag & drop, pinning and favorites.
  * **Sync indicators:** Dots (`•`) and compact counters when there are local commits not pushed (`ahead`) or pending to pull (`behind`).
  * **Uncommitted-changes highlighting:** Typographic highlight/badge for repositories with modified (*unstaged*), *staged* or *untracked* files, plus a distinct badge for in-progress operations (merge/rebase/cherry-pick/bisect).
* **Left Half of the Tab (Git Graph):** High-performance native 2D rendering on `egui::Painter` with virtualized scrolling (only visible rows are drawn), deterministic lane assignment, cubic Bézier curves, badges for local/remote branches, tags and HEAD, and a full context menu.
* **Right Half of the Tab (vertical split with `split_panes`):**
  * **Top (Telemetry and Health):** Interactive charts with `crisol-plot` / `crisol::components` (commit frequency per day/week, visual disk breakdown: tracked code vs `.git` vs ignored vs temporary/untracked, loose object count, author activity).
  * **Bottom (Contextual Operations):** Multi-purpose view synced with the selection:
    * *Working Tree mode:* File and hunk staging, diff viewer, commit composition (amend, templates, validation), quick push/pull/fetch.
    * *Commit Inspection mode:* When a Git Graph node is selected, shows full metadata (hash, author, signature status, parents), changed-file tree and interactive diff.
    * *Repo Resources mode:* Stashes, Git worktrees, remotes, tags, submodules and cleanup of merged branches.
* **Integrated Console:** Real pseudo-terminal (PTY) automatically attached to the root of the active tab's project, switching instantly when tabs change, with sibling tabs **"Git Output"** (live stream of commands dispatched by the sequential engine) and **"Operations / Undo"** (journal of mutating operations with one-click undo where safe).
* **Commands and Shortcuts:** `crisol::commands` (`CommandRegistry`, `PaletteState`, `PaletteFeed`, `Keybindings`) for fast navigation across projects, branches, commits and Git actions via `Ctrl+Shift+P`, plus a quick repo switcher via `Ctrl+P`.

---

## 3. Rust Workspace Architecture and Sequential Git Engine

### 3.1. Crate Structure (Cargo Workspace)
```text
workspace/
├── Cargo.toml
├── crates/
│   ├── git-core/        # Git abstraction (CLI + gix), domain models, parsers
│   ├── git-scheduler/   # Sequential queue engine with priorities, cancellation and locks
│   ├── git-graph/       # Topological lane algorithm, colors and layout
│   ├── git-analytics/   # Disk analysis (ignored/temporary), frequency and metrics
│   ├── git-ops-journal/ # Undo journal: pre/post refs, safety stashes, reflog-based recovery
│   ├── repo-store/      # SQLite/JSON persistence (projects, groups, colors, metrics cache, session)
│   ├── term-pty/        # Cross-platform PTY abstraction + VT100/ANSI emulator state
│   ├── test-fixtures/   # Synthetic repo builders, bare remotes, large-history generators
│   └── app-desktop/     # Native app with crisol (UI, workbench, reactive state, CLI launcher)
```

### 3.2. Fine-Grained Git Strategy (The Technical Core)

To avoid deadlocks, `.git/index.lock` corruption and process storms at startup:

1. **Smart Hybrid Model (`git-core`):**
   * **Network and mutating operations (`fetch`, `pull`, `push`, `commit`, `merge`, `rebase`, `checkout`, `stash`, `gc`):** Executed through the system `git` binary (inheriting environment, `SSH_AUTH_SOCK`, `git-credential`, hooks and the user's `.gitconfig`), always with safe arguments (`--no-optional-locks` on reads, `GIT_TERMINAL_PROMPT=0` and `GIT_SSH_COMMAND` with `BatchMode=yes` on background tasks so a background process never hangs waiting for a password).
   * **Intensive local reads (massive graph, ref reading, fast status):** Progressive support via `gix` (gitoxide, pure Rust) where it delivers sub-millisecond latency without spawning OS processes, validated against `git` binary output in parity tests.
   * **Argument safety:** All paths and refs are passed after `--` and validated; no shell interpolation ever. Ref names are checked with `git check-ref-format` semantics.
   * **Repository trust:** Detect `safe.directory` / dubious-ownership errors and surface an explicit, explained prompt instead of a cryptic failure. Hooks run exactly as the user's Git would run them; hook output is captured and shown.
2. **Sequential Priority Orchestrator (`git-scheduler`):**
   * **A single sequential worker by default (`max_in_flight = 1`)** for external Git commands, eliminating disk contention, `index.lock` collisions and startup saturation. A per-repo lock guarantees that even an opt-in higher concurrency never runs two mutating commands against the same repo.
   * **Strict priority levels:**
     * `P0 (Critical / Interactive):` User-triggered actions (commit, checkout, push, open diff, open a tab). May postpone lower-priority tasks.
     * `P1 (Active Project):` Status, graph and branch refresh for the currently visible tab.
     * `P2 (Sidebar Inventory):` Sequential scan of the other projects (dirty state + ahead/behind), one after another, yielding immediately when a `P0` or `P1` task arrives.
     * `P3 (Heavy Analytics):` Disk size computation (ignored/temporary) and historical metrics. Runs in the background, auto-pauses on user activity, results cached by `(repo_id, head_oid, index_mtime)`.
   * **Deduplication (Coalescing):** If the file watcher sees 200 file changes in 500 ms (e.g. while running `cargo build`), they are debounced into a single `RefreshStatus(repo_id)` task in the queue.
   * **Per-command timeouts and watchdog:** Every command has a configurable timeout; stuck processes are terminated cleanly and reported, never left orphaned.
   * **Authentication-hang prevention:**
     * Automatic background tasks never block waiting for interaction; if a remote requires a passphrase or 2FA, the state cleanly moves to `AuthRequired` with an explicit button to run it interactively or in the integrated console.
3. **Operation Journal (`git-ops-journal`):**
   * Before any mutating operation, record the affected refs (`HEAD`, branch tips, `ORIG_HEAD`) and, for destructive working-tree operations, create a **safety stash / backup ref** (`refs/git-herder/backup/*`) with automatic expiry.
   * Exposes "Undo last operation" for commit, amend, reset, checkout, branch delete, merge (pre-push), discard and stash drop, plus a reflog browser for manual recovery.

---

## 4. Detailed Roadmap to `1.0.0-rc.1`

---

### Phase 0 — Workspace Foundations and Base Shell (`0.1.0-alpha.1`)
**Goal:** Have the multi-crate architecture compiling, the VS Code-style shell running on `crisol`, and persistent project storage.

* **Technical scope:**
  * Set up the Cargo workspace with the base crates and build profiles (`dev`, `release`), `clippy`, `rustfmt`, `cargo-deny` (licenses/advisories) and a pinned MSRV.
  * Basic CI (Linux) from day one: `fmt`, `clippy -D warnings`, tests.
  * Bring up the initial workbench in `app-desktop` using `crisol::native_options`, `show_title_bar`, `show_tab_strip`, `show_status_bar` and `split_panes`.
  * Implement `crisol` theme management (`ThemeState`, 9 bundled themes) and configuration persistence in `repo-store` (SQLite or TOML/JSON in the OS config directory) with **versioned schema migrations**.
  * Add/remove/reorder local repositories (folder picker + optional scan of a root directory to detect `.git` folders, including bare repos and worktrees).
  * **Repository groups:** create/rename/delete groups, drag & drop repos between groups, pin favorites.
  * **Per-project color palette:** automatic assignment of a distinguishable color when a repo is added, plus a manual picker per project.
  * Integrate `CommandRegistry` and the Command Palette (`Ctrl+Shift+P`) with basic navigation and window commands; quick repo switcher (`Ctrl+P`).
  * **CLI launcher and single instance:** `git-herder [path]` opens (or focuses) the running instance and adds/activates the given repository.
  * Structured logging with `tracing` to a rotating local log file.
* **Testing Gate (mandatory before advancing):**
  * Unit tests in `repo-store`: migrations, repo list persistence, groups, colors and detection of duplicates/non-existent paths.
  * UI smoke test with `egui_kittest` verifying no panics with 0 repos (using `crisol::show_empty_state`) and with 20 fake repos.
* **Deliverable:** Native app that opens, remembers repositories with their assigned color and group, and opens/closes empty per-project tabs when clicking the sidebar.

---

### Phase 1 — Sequential Git Engine and Sidebar State (`0.2.0-alpha.2`)
**Goal:** Master communication with Git without saturating the system, producing reliable indicators of local changes and remote sync for every repository.

* **Technical scope:**
  * Implement `git-core`:
    * Discovery of the local `git` binary and minimum-version check (with a clear error screen if missing/too old).
    * Strict parsers using stable machine-readable formats (`git status --porcelain=v2 --branch -z`, `-z` everywhere paths are involved).
    * Extraction of: current branch, *detached HEAD* state, `ahead`/`behind` counts, number of *staged*, *unstaged*, *untracked* files, and in-progress conflict/merge/rebase/cherry-pick/revert/bisect state.
    * Detection of Git worktrees linked to a repository (`git worktree list --porcelain`) and submodules (`git submodule status`).
    * `safe.directory` / dubious-ownership detection.
  * Implement `git-scheduler`:
    * Single sequential worker with `P0 / P1 / P2 / P3` queues, token-based cancellation, coalescing of duplicate tasks, per-repo locks and per-command timeouts.
    * Full instrumentation: record every executed command (duration, exit code, summarized stdout/stderr) to later feed the **"Git Output"** panel and show activity in the `StatusBar` (`Git Queue: Processing repo X (3 pending)`).
  * Wire the **Project Sidebar** to real states:
    * Show a dot/badge when there are unpushed commits (`ahead > 0`) and a notice when remote changes are known (`behind > 0`).
    * Visually highlight projects with a dirty working tree (uncommitted or untracked files) and projects with an operation in progress.
    * Show the project's assigned color in the sidebar and active tab.
    * Sidebar filter: by name, by group, and quick toggles (*dirty only*, *ahead only*, *behind only*).
  * Integrate `notify` (selective file watcher) with configurable debounce (e.g. 400–800 ms) that enqueues refreshes only for the modified project, ignoring heavy folders like `.git/objects`, and watching `.git/HEAD`, `.git/refs` and `.git/index` for external Git activity. Fallback to polling when watcher limits (e.g. inotify) are exhausted.
  * Handling of repos that disappear, move or become unreadable (marked as *missing* with *Locate…* / *Remove* actions).
* **Testing Gate (mandatory):**
  * Integration suite with `tempfile` (via `test-fixtures`) creating real repositories in every state: clean, untracked, unstaged, staged, ahead, behind, diverged, detached HEAD, conflicts, worktrees, submodules and empty repo (no commits).
  * **Startup stress test:** open the app with **50 real repositories** and verify via scheduler metrics that there is never more than 1 `git` process running at a time, no CPU/I/O spikes, and a stable 60 FPS UI while the queue drains progressively.
  * Fuzz/property tests for the porcelain parsers (paths with spaces, Unicode, newlines, quotes).
* **Deliverable:** Live GitHub Desktop/VS Code-style sidebar with per-project colors, groups, unpushed-change dots and uncommitted-file highlighting, backed by a 100% sequential, auditable Git engine.

---

### Phase 2 — Git Graph-Style Branch Graph (`0.3.0-alpha.3`)
**Goal:** Build the left half of the tab with a fluid, clear commit and branch graph that scales to large histories.

* **Technical scope:**
  * Implement `git-graph`:
    * Paged/incremental log reading (`git log --all --date-order` / `gix` for ultra-fast loading in blocks of e.g. 500 commits, loading more on demand while scrolling).
    * Deterministic lane assignment algorithm: straight lines for main history, Bézier curves for forks and merges, clean reuse of closed lanes to keep the width compact.
    * Branch color palette readable in both light and dark `crisol` themes; option to pin a stable color per branch name.
    * Ref modeling on each commit: `HEAD`, local branches, remote branches (`origin/*`), tags, stash entries (optional) and an optional virtual *"Uncommitted Changes"* node at the top of the graph.
    * Graph options: *first-parent only*, *current branch only*, *hide remote branches*, *show/hide tags*.
  * Rendering in the **Left Half of the Tab**:
    * Virtualized list (only renders rows inside the visible viewport).
    * Configurable columns: Graph + branch/tag pills + commit message + author (with avatar initials) + relative date + short hash.
    * Compact graph toolbar: search by message/hash/author/path, branch filter/all branches, *jump to HEAD*, and manual refresh button.
    * Commit selection (keyboard `↑`/`↓`, `Home`/`End`, `PgUp`/`PgDn` and mouse) synced with the right panel; multi-select of two commits to **compare** them.
    * Copy actions: hash, short hash, message, `git` command for the commit.
* **Testing Gate (mandatory):**
  * Deterministic topology tests in `git-graph`: linear history, simple merge, octopus merge, orphan branches, crossing branches and complex merges (verifying no visual lane collisions). Snapshot tests of the computed layout.
  * `criterion` benchmarks on a synthetic **20,000-commit** repository: layout computation `< 50 ms` for the first block and frame rendering `< 4 ms`.
* **Deliverable:** Opening any project in a tab shows a complete, interactive and fluid Git Graph in its left half.

---

### Phase 3 — Bottom-Right Panel: Staging, Commits, Diffs and Inspection (`0.4.0-alpha.4`)
**Goal:** Run the full local Git workflow directly from the bottom-right panel of the tab.

* **Technical scope:**
  * Design the **Bottom-Right Panel** with contextual sub-tabs (`Changes`, `Commit Details`, `Branches & Worktrees`, `Stashes`, `Tags`):
    * **Local Changes View (Working Tree):**
      * Separate *Staged*, *Unstaged* and *Untracked* lists with file icons (`crisol` `MaterialIcons`) and status (`M`, `A`, `D`, `R`, `C`, `U`, `?`); list and tree view toggle.
      * Per-file and bulk actions: Stage, Unstage, Discard (with `crisol::show_confirm_prompt` and a safety stash), open in external editor or OS folder, add to `.gitignore` / `.git/info/exclude`, copy path.
      * **Stage/Unstage per hunk and per line** (safely applying partial patches with `git apply --cached`).
      * **Commit Box:** title with character counter (50/72), multi-line description, *Amend* option, `Co-authored-by` helper, commit template support (`commit.template`), optional Conventional Commits linting, signing indicator (GPG/SSH/X.509) if configured in local Git, and validation before dispatching `P0`.
      * **Pre-commit safety checks (warnings, never blocking unless configured):** large files above a threshold, likely secrets (lightweight pattern scan), merge conflict markers, CRLF/LF mixing.
      * Commit hook output (`pre-commit`, `commit-msg`) shown inline when a hook fails.
    * **Integrated Diff Viewer:**
      * *Unified* and *Side-by-Side* modes, line numbers, whitespace toggle, word-level (intra-line) highlighting, binary/large file indicator, image diff preview for common formats, and lightweight syntax highlighting (`syntect` or lazy `tree-sitter`).
      * Rename/copy detection and file mode change display.
    * **Commit Inspection View:**
      * When a commit is selected in the Git Graph, show author, committer, dates, parent hashes, signature verification status, branches/tags containing the commit, list of touched files (`+X / -Y`) and their diff.
      * **Compare** two selected commits or a commit against the working tree.
    * **File History and Blame:** per-file log (`git log --follow`) and blame view with jump-to-commit.
    * **Branch and Commit Operations from the Graph Context Menu:**
      * Checkout (with auto-stash option), create branch, rename, delete (local/remote, with merged/unmerged warning), set upstream, merge (ff/no-ff/squash), rebase onto, cherry-pick, revert, reset (`soft`/`mixed`/`hard` with strict confirmation), create tag (lightweight/annotated), create/apply/pop/drop stash (including *stash untracked* and partial stash), export as patch.
  * **Undo journal v1:** `git-ops-journal` records every mutating operation from this phase; "Undo last operation" available for commit, amend, reset, discard, branch delete and stash drop.
* **Testing Gate (mandatory):**
  * End-to-end tests on temporary repositories running the full cycle: modify file -> partial hunk stage -> commit -> amend -> create branch -> merge -> stash -> pop -> undo, verifying repository integrity with `git fsck`.
  * Error-handling tests: empty commit attempt, pre-existing `.git/index.lock` (guided recovery without corrupting data), failing hooks, binary files and files with spaces/Unicode in the path.
  * Undo tests: every undoable operation restores the exact previous refs and working-tree content.
* **Deliverable:** Full commit, diff, branch, stash, blame and undo workflow running natively and safely.

---

### Phase 4 — Top-Right Panel: Metrics, Disk Usage and Telemetry (`0.5.0-beta.1`)
**Goal:** Give the top-right half of the tab deep visibility into the health, real disk weight and activity cadence of each repository.

* **Technical scope:**
  * Implement `git-analytics` (always run at `P3` priority with cancellation and a persistent cache in `repo-store`):
    * **Disk Usage Analysis (exact breakdown):**
      * Use the `ignore` + `walkdir` crates, honoring the real `.gitignore`, `.git/info/exclude` and global gitignore rules, to classify every byte without blocking the UI:
        1. **Tracked Code:** Files under version control.
        2. **`.git` Database:** Packed objects (`pack`), loose objects, LFS objects if applicable, worktree/submodule metadata.
        3. **Ignored Files:** Heavy ignored artifacts (`target/`, `node_modules/`, `dist/`, `.venv/`, etc.) with the top-5 heaviest folders.
        4. **Temporary and Untracked:** Untracked files and temporary patterns (`.tmp`, `.log`, `.cache`, `*.swp`, etc.).
      * Safe quick maintenance actions: run `git gc --auto`, `git maintenance run`, `git prune` (preview first), `git clean -n` preview, or inspect heavy ignored folders (never destructive deletion without explicit double confirmation).
    * **Commit Frequency and Activity:**
      * Interactive charts built with **`crisol-plot` / `crisol::components`**:
        * Commit frequency (range selector: 7 days, 30 days, 90 days, 1 year) and a day-of-week × hour heatmap.
        * Disk size distribution (stacked bar / distribution chart).
        * Code churn (lines added vs removed per period).
      * Author identity normalization via `.mailmap`.
    * **KPI Cards and Project Health:**
      * Total commits, active/stale branches, accumulated stashes, `ahead`/`behind` state, last commit date, top contributors and health alerts (e.g. fragmented `.git`, accidentally tracked large files, local branches already merged, branches whose upstream is gone, stale worktrees).
  * **Cross-repository dashboard (workspace view):** a dedicated tab summarizing all repos — dirty/ahead/behind matrix, total disk usage per repo, largest ignored folders across the workspace, last activity.
  * **Caching Strategy:**
    * `git-analytics` results are stored in SQLite keyed by `(repo_id, head_oid, timestamp)`. On tab switch they render immediately from cache and are recomputed at `P3` only if `HEAD` changed or the user requests a manual recompute.
* **Testing Gate (mandatory):**
  * Unit tests in `git-analytics` with folder structures containing tracked files, nested `.gitignore`, symlinks (avoiding infinite loops) and temporary files, verifying that the sum of categories matches the real on-disk size.
  * Cancellation test: rapidly switch between 10 tabs while a disk scan is running and verify previous scans are cancelled in `< 50 ms` with no thread or memory leaks.
* **Deliverable:** Top-right panel rich in real metrics, native `crisol-plot` charts, exact disk breakdown (tracked, `.git`, ignored and temporary) and a workspace-wide overview.

---

### Phase 5 — Project-Linked Integrated Console and Git Audit (`0.6.0-beta.2`)
**Goal:** Integrate a native VS Code-style terminal automatically positioned in the active project, along with the Git command audit viewer.

* **Technical scope:**
  * Implement `term-pty`:
    * Native cross-platform pseudo-terminals (`portable-pty`) using the user's default shell (`$SHELL` on Linux/macOS, configurable PowerShell/cmd/Git Bash on Windows).
    * ANSI/VT100 terminal emulation (`alacritty_terminal` or `vt100`) with 256/TrueColor, cursor, text selection, copy/paste (`Ctrl+Shift+C`/`V`), clickable links and file paths, configurable scrollback, in-terminal search, and automatic resize when the bottom `split_panes` moves.
  * **Sync with the Selected Project:**
    * Each project/tab keeps its own persistent PTY session (created lazily the first time the console is opened for that project) whose working directory (`CWD`) is the repository root.
    * When switching tabs in the workbench, the console instantly switches to the selected project's session, showing a pill with the active project's name and color.
    * Option to open multiple terminal tabs per project, split terminals, or restart the session.
    * "Run in terminal" for any Git action that needs interaction (passphrase, 2FA, editor).
  * **"Git Output / Scheduler Monitor" sub-tab:**
    * Real-time stream of every Git command dispatched by `git-scheduler`, its priority (`P0–P3`), execution time in milliseconds and raw output for immediate diagnosis; filter by repo/priority/status and copy-as-command.
  * **"Operations / Undo" sub-tab:** chronological journal of mutating operations from `git-ops-journal` with undo buttons and reflog links.
* **Testing Gate (mandatory):**
  * PTY lifecycle tests: spawn, write commands, read ANSI output, resize and clean termination of child processes when closing a tab or quitting the app (zero zombie processes).
  * Integration tests verifying that running `git commit` or `git checkout` manually from the integrated console triggers the file watcher and automatically updates the Git Graph, sidebar indicators and tab state.
* **Deliverable:** VS Code-style bottom panel with a native console linked to the selected project + Git engine activity monitor + operations journal.

---

### Phase 6 — Remote Sync, Local Authentication and Conflict Resolution (`0.7.0-beta.3`)
**Goal:** Consolidate all remote operations while respecting local Git authentication, and provide solid conflict, worktree, rebase and submodule handling.

* **Technical scope:**
  * **Safe Remote Operations (`fetch`, `pull`, `push`, `clone`):**
    * Execution with the user's local authentication environment (`ssh-agent`, `credential.helper`, proxy configuration and `includeIf` in `~/.gitconfig`).
    * Non-blocking/modal progress indicator (`crisol::show_progress` or `StatusBar` bar) parsing `--progress` output, with cancellation support (`SIGINT`/clean termination).
    * Explicit handling of authentication cases: if a `fetch`/`push` fails because of an SSH key with an unloaded passphrase or missing credentials, show a `crisol::banner` with a direct button to run the command interactively in the project's integrated console.
    * **Push safety:** `--force-with-lease` only (never bare `--force`), warning when pushing to protected-looking branches (`main`, `master`, `release/*`, configurable), and publish-branch flow for branches without upstream.
    * **Pull strategy:** respect `pull.rebase` / `pull.ff`; offer explicit *fast-forward only*, *merge* or *rebase* choices when divergence is detected.
    * **Clone dialog:** URL/path, destination folder, optional shallow/partial clone, automatic registration in a chosen group with an assigned color.
    * Remote management: add/rename/remove remotes, edit URLs, prune stale remote branches.
    * **Strictly sequential** global manual `Fetch` (one by one with progress bar and pause/cancel) + **bulk "Pull all (fast-forward only)"** across repos + opt-in periodic *auto-fetch* (off by default) with a conservative interval.
  * **Merge/Rebase Conflict Assistance:**
    * Top alert banner (`crisol::banner` in `warn_fg_color`) when the repo is in the middle of a merge/rebase/cherry-pick/revert with conflicts.
    * List of conflicted files, quick actions (*Accept ours / Accept theirs / Open in external merge tool (`merge.tool`) / Open in editor / Mark resolved*), a built-in **3-way conflict view** with per-hunk ours/theirs selection, and *Continue* / *Skip* / *Abort* buttons.
  * **Interactive Rebase UI:** reorder, squash, fixup, reword, edit and drop commits with drag & drop over a generated todo list (via `GIT_SEQUENCE_EDITOR`), refused on already-pushed commits unless confirmed.
  * **Bisect assistant:** start/good/bad/skip/reset with the current bisect range highlighted in the Git Graph.
  * **Full Git Worktree Support:**
    * Show linked worktrees under their main repository in the sidebar (dedicated icon, same project color family), create a worktree from any branch/commit, open it in its own tab, and remove/prune worktrees safely.
  * **Submodule Support:** list submodules with their status, init/update/sync, open a submodule as its own project tab.
  * **Git LFS awareness:** detect LFS, show pointer vs content state, and run LFS commands through the system `git lfs` when installed.
* **Testing Gate (mandatory):**
  * Automated tests with local remotes (`git init --bare`) simulating `push`, `pull --rebase`, `fetch --prune`, *fast-forward*, rejected *non-fast-forward*, `--force-with-lease` rejection and real conflicts.
  * Interactive rebase and bisect tests on synthetic histories, verified with `git fsck` and expected final topology.
  * Guided manual tests (checklist) validating real authentication with: SSH with `ssh-agent`, HTTPS with the OS credential helper, GPG-signed and SSH-signed commits.
* **Deliverable:** Complete, robust remote cycle using the system's native authentication, plus conflict resolution, interactive rebase, bisect, worktrees, submodules and LFS awareness.

---

### Phase 7 — VS Code-Style UX Polish, Extreme Performance and Accessibility (`0.8.0-beta.4`)
**Goal:** Raise the daily experience to the level of a professional production tool, optimizing memory, latency and keyboard workflows.

* **Technical scope:**
  * **Productivity and Keyboard:**
    * Full integration with `crisol::commands`: `KeybindingsEditorState`, remappable shortcuts, `WhenContext` (contexts such as `repo.active`, `repo.dirty`, `terminal.focused`, `graph.focused`).
    * Asynchronous `PaletteFeed` to search projects, branches, commits and files from the Command Palette without blocking any frame.
    * Fast tab navigation (`Ctrl+Tab`, `Ctrl+W`, drag & drop / reordering) and full session restoration on close/reopen (open tabs, `split_panes` ratios, console state, graph scroll position and filters).
    * **Global search across repositories:** commits (message/author/hash) and branch names across the whole workspace.
  * **Configuration Management (`crisol::show_settings_dialog`):**
    * Settings tabs: *Appearance & Themes*, *Git Engine & Concurrency*, *Remotes & Auto-fetch*, *Metrics & Disk Exclusions*, *Integrated Console*, *External Tools* (editor, diff tool, merge tool), *Keyboard Shortcuts*, *Privacy & Diagnostics*.
    * Per-repository overrides (e.g. auto-fetch disabled, analytics excluded, default pull strategy).
    * Settings import/export.
  * **Safety Guards (`crisol::app::CloseGuard`):**
    * Clean warning on close if a mutating Git command (`P0`) is running or terminals have running processes.
  * **Notifications:** non-intrusive in-app toasts (and optional OS notifications) for finished long operations, failed background fetches and repos that fell behind.
  * **Memory Optimization and Large Repositories:**
    * CPU and memory profiling with large-scale repositories (>50k commits, >100k files).
    * Memory cap on the diff cache and automatic release of heavy buffers when closing tabs.
    * Base localization using `crisol::localization` (English and Spanish from the start), with all UI strings externalized.
  * **Accessibility:**
    * Screen reader support through egui's AccessKit integration on core views (sidebar, changes list, commit box, dialogs).
    * Full keyboard operability (no mouse-only actions), visible focus indicators, high-contrast theme, UI scale/zoom (`Ctrl+=`/`Ctrl+-`), and never encoding state by color alone (icons/letters accompany every color badge).
* **Testing Gate (mandatory):**
  * Regression benchmarks (`criterion`): cold start `< 300 ms`, tab switch `< 16 ms` (1 frame), idle memory with 10 open tabs `< 150 MB` RAM.
  * Complete UI tests with `egui_kittest` covering keyboard shortcuts, resizing to minimum sizes (`640x420`, verifying `STACK_BELOW`), light/dark/high-contrast theme switches, language switch and safe close.
  * Accessibility audit of core flows with a screen reader on at least one platform.
* **Deliverable:** Polished, bilingual, accessible, fast and customizable application, comfortable for intensive daily use.

---

> **Release lines.** `main` → `1.0.0` (Phase 17: stabilization only). Branch `release/1.1.0` → `1.1.0`: Phases 8 (leftovers) – 16, one `1.1.0-rc.N` per phase, merged back into `main` after `1.0.0` ships. Fixes made on `main` are merged into `release/1.1.0` regularly.

### Phase 8 — Commit Table 2.0 (`1.0.0-rc.6`; leftovers in `1.1.0-rc.1`)
**Goal:** Make the graph readable with dozens of live branches and let the user inspect a commit without leaving it.

* **Technical scope:**
  * Each row's text starts right after the lanes that row actually uses (commits hug their branch; fewer branches → text moves left).
  * Ref badges capped and clipped: they never overlap the fixed hash/author/date columns; overflow shown as `…` with the full list on hover.
  * Sideways scroll (always-visible bars) instead of squeezing; per-column show/hide and a **Compact** mode (graph + summary only).
  * **Inline details** under the clicked row (Git Graph style): metadata, parents, message, changed files with +/−; the inspector shows the same commit. Click again / `×` / `Esc` folds, `Enter` toggles.
  * Resizable and reorderable columns persisted in `GraphPrefs`; inline file diff preview inside the unfolded panel.
  * Collapse merged branches, **branch focus mode** (one branch highlighted, the rest dimmed), vertical minimap, jump to date / tag.
  * Settings apply live (no "Done" step).
* **Testing Gate:** end-to-end layout tests (layout probe: no overlaps, text after its lanes, details under their row, sideways scroll) for wide / narrow / compact / inline states on the 3 OSes; `egui_kittest` for click-toggle, keyboard toggle and column persistence; 20k-commit frame budget unchanged.
* **Deliverable:** A graph that stays legible with 30+ branches and a two-level inspection flow.

---

### Phase 9 — Workspace Superpowers: Multi-Repository Operations (`1.1.0-rc.1`)
**Goal:** Turn the multi-repository sidebar into the product's main reason to exist: act on many repositories as easily as on one.

* **Technical scope:**
  * **Bulk actions** on a group / selection: fetch, pull, push, prune, checkout branch, stash — run through the sequential queue with a live per-repo result table (ok / conflict / auth failure / skipped) and one-click retry.
  * **"Needs attention" board:** unpushed work, repos behind their upstream, forgotten stashes, stale branches, half-finished merges/rebases, detached HEADs; each row has its fix action.
  * **Activity timeline:** my commits across every repository by day/week, exportable as Markdown for stand-ups and weekly reports.
  * **Content search across repos:** extend the global search with pickaxe (`git log -S` / `-G`) and path filters, results streamed per repo at `P3`.
  * Saved workspace views (e.g. "Backend services", "Everything dirty") usable from the palette.
* **Testing Gate:** 50-repo bulk fetch with injected failures keeps `max_in_flight = 1` and reports every outcome; cancellation of a bulk run `< 100 ms`; timeline/search results identical to per-repo CLI output.
* **Deliverable:** Daily multi-repo chores done in one action.

---

### Phase 10 — Forge Integration and Feature Parity (`1.1.0-rc.2`)
**Goal:** Close the gaps that stop GitKraken / Fork / GitHub Desktop users from switching — without new credential stores.

* **Technical scope:**
  * **Pull / merge requests through `gh` / `glab` / `tea`** (the user's own auth): list, create from a branch, checkout, view checks and review status; PR badge next to each branch in the graph.
  * **CI status badges** per branch and per commit (✓ / ✗ / running), fetched at `P3` and cached.
  * **Drag & drop in the graph:** drop a branch on another → merge / rebase / cherry-pick menu with preview.
  * **Reflog viewer** with graphical recovery of "lost" commits, tied into the undo journal.
  * **Tree at any commit:** browse, open and save files as they were.
  * **First-class submodules and LFS:** status, update/sync, LFS lock and pointer indicators.
* **Testing Gate:** forge features tested against recorded CLI fixtures (no network in CI); drag & drop covered by `egui_kittest`; reflog recovery round-trip tests.
* **Deliverable:** Everything a team workflow needs, inside the app.

---

### Phase 11 — Safety Net and Repository Hygiene (`1.1.0-rc.3`)
**Goal:** Prevent mistakes before they reach the remote, and keep repositories healthy.

* **Technical scope:**
  * **Secret scanner before commit/push:** tokens, private keys, `.env` content in the staged diff; block with explanation and one-click unstage / add to `.gitignore`.
  * **Hooks manager:** list, enable/disable, run hooks with output in the console; `pre-commit` framework detection.
  * **Guided maintenance:** turn the disk metrics into actions — `gc`, `prune`, `maintenance start`, large-file detection with history-rewrite guidance (always previewed and journaled).
  * **Protected-branch policies per repo:** no force push, required signed commits, required conventional commits.
* **Testing Gate:** scanner corpus with known true/false positives; every maintenance action reversible or previewed; untrusted-repo rules still respected by the hooks manager.
* **Deliverable:** A client that actively protects the user.

---

### Phase 12 — Local-First AI Assistant (Opt-In) (`1.1.0-rc.4`)
**Goal:** Assistance that respects the privacy principles: off by default, local model first, the user's own API key otherwise.

* **Technical scope:**
  * Commit message suggestions from the staged diff (conventional-commit aware); PR description drafts.
  * "Explain this commit / this diff / this conflict" in the inspector.
  * Natural-language history queries ("when did we change the retry logic?") translated to log/pickaxe searches the user can see and edit.
  * Provider abstraction: local runtime (e.g. Ollama / llama.cpp server) or a configured cloud API; nothing sent without explicit consent per repo.
* **Testing Gate:** no network call when disabled (enforced by test); prompts never include ignored or untrusted-repo content; deterministic fake provider for UI tests.
* **Deliverable:** Faster writing and understanding, zero privacy compromise.

---

### Phase 13 — Conflict Radar: Predictive Conflicts (`1.1.0-rc.5`) 🚀 *disruptive*
**Goal:** Know about merge conflicts **before** they happen — across branches, teammates and repositories. No mainstream Git client does this.

* **Technical scope:**
  * Background `P3` simulation with `git merge-tree --write-tree` (no worktree touched) of the current branch against its upstream, the default branch and every remote branch that touches the same files.
  * **Radar panel:** "your branch will conflict with `origin/feature-x` (by Ana) in `src/parser.rs`, lines 120–160" — updated after each fetch.
  * Graph overlay: conflict-risk markers on branches; hunk-level heatmap of files many branches are editing at once ("hot zones").
  * **Rebase rehearsal:** simulate an interactive rebase plan commit by commit and show exactly which step would stop and why.
  * Suggested resolution order for a multi-branch integration (minimise total conflicts).
* **Testing Gate:** synthetic topologies with known conflicts (100 % detection, 0 false positives on clean merges); simulation never writes refs or the index; budget `< 2 s` per branch pair on a 20k-commit repo, fully cancellable.
* **Deliverable:** Conflicts become a forecast instead of a surprise.

---

### Phase 14 — Semantic Git: Code-Aware History (`1.1.0-rc.6`) 🚀 *disruptive*
**Goal:** Understand history in terms of **functions, types and symbols** instead of lines.

* **Technical scope:**
  * `tree-sitter` parsing (Rust, TS/JS, Python, Go, Java, C# first) of both sides of a diff.
  * **Semantic diff:** "function `parse` moved to `lexer.rs` and its signature changed" instead of 200 red/green lines; whitespace/format-only changes collapsed.
  * **Symbol timeline:** select a function → its full life (created, renamed, moved between files, every edit with author), surviving renames and file moves.
  * **Semantic blame:** who last changed the *logic* of this function, ignoring formatting and moves.
  * **Refactor-aware merge assist:** when a conflict is a move + edit, propose the automatic resolution.
  * Per-symbol churn and ownership heatmaps in the metrics panel ("riskiest functions").
* **Testing Gate:** fixture corpus of renames/moves/reformats per language with expected symbol histories; parsing runs at `P3`, cached by blob oid, cancellable; graceful fallback to line diff for unknown languages.
* **Deliverable:** History you can ask questions about the code, not about text.

---

### Phase 15 — Workspace Time Machine and Cross-Repo Change Sets (`1.1.0-rc.7`) 🚀 *disruptive*
**Goal:** Treat a set of repositories as **one versioned system**.

* **Technical scope:**
  * **Dependency map between repos:** detect links from `Cargo.toml`, `package.json`, `go.mod`, `pyproject`, submodules and Docker/compose files; show which repos a change ripples to.
  * **Change sets:** one named change spanning N repos — create the same branch everywhere, commit with a shared message/trailer, push all, open the linked PRs together; status shown as one unit.
  * **Workspace snapshots:** record the HEAD/branch/dirty state of every repo as a named snapshot ("before release 2.3"), restore it (with safety stashes), diff two snapshots.
  * **Time scrubber:** a slider that shows the whole workspace at any past date (which commit each repo was at, what was released together).
  * **Cross-repo undo:** the operations journal extended so a bulk action or a change set can be undone as one step.
  * **Release train:** tag + changelog across dependent repos in dependency order.
* **Testing Gate:** snapshot → restore round-trip leaves `git fsck` clean and loses no work; change-set push with one repo failing is reported and resumable; dependency detection fixtures per ecosystem.
* **Deliverable:** Microservice/monorepo-split teams manage releases as a whole.

---

### Phase 16 — Simulate Before You Act: Operation Previews (`1.1.0-rc.8`) 🚀 *disruptive*
**Goal:** Every risky operation shows its exact result before it touches anything.

* **Technical scope:**
  * Rebase, reset, merge, cherry-pick, history rewrite and bulk operations executed first in an **ephemeral worktree / `merge-tree` sandbox**.
  * **Before/after graph preview:** the commit graph as it is and as it will be, side by side, with moved/created/dropped commits highlighted.
  * Plain-language impact summary: "3 commits will be rewritten, 1 is already pushed (teammates affected), 2 files will conflict".
  * **Ghost commits:** while composing a commit or rebase plan, the future commits appear dimmed in the real graph.
  * Learning mode: every preview shows the equivalent Git commands (teaches Git while using the GUI).
* **Testing Gate:** sandbox never mutates the real repo (verified by ref/index/worktree hashes before and after); preview equals the real result for a corpus of operations; cleanup of every sandbox guaranteed in `Drop` and on crash recovery.
* **Deliverable:** Fearless Git — the user sees the future before choosing it.

---

### Phase 17 — Stabilization, Cross-Platform Packaging and Release Candidate (`1.0.0-rc.1` → `1.0.0`)
> Packaging, security and hardening items below were delivered with rc.1–rc.6. **`1.0.0` is stabilized on `main`** (feature freeze from `1.0.0-rc.6`: fixes only); the Phases 8–16 feature track is developed on the `release/1.1.0` branch and ships as **`1.1.0`** (`1.1.0-rc.1` … `1.1.0-rc.8`).
**Goal:** Freeze new features, harden stability, audit edge cases on the three major operating systems and produce distributable binaries.

* **Technical scope:**
  * **Feature Freeze:** Only bug fixes, performance and visual polish.
  * **Edge-Case Hardening:**
    * Repositories with submodules, empty repos (freshly initialized, no commits), shallow and partial clones, sparse checkouts, very long paths on Windows, symlinks, case-insensitive filesystems, repos on network drives, repos moved or deleted while the app is open, and branch names with special characters.
    * Graceful recovery from corrupted state files (store backup + rebuild) and export of **sanitized** diagnostic logs (no sensitive paths/data exposed when the user shares a bug report).
    * Crash handler that writes a local crash report and offers to restore the previous session on next launch.
  * **Security Review:**
    * Audit of command construction (no shell injection via paths/refs/branch names), handling of untrusted repositories (hooks, `core.fsmonitor`, `core.sshCommand` in repo-local config), and `cargo audit` / `cargo deny` clean.
  * **CI/CD and Native Packaging:**
    * Automated pipelines (GitHub Actions) running `cargo fmt --check`, `cargo clippy -- -D warnings`, unit/integration tests and `egui_kittest` on **Linux, Windows and macOS**, plus benchmark regression tracking.
    * Generation of signable/installable native artifacts: `.AppImage` / `.deb` / `.rpm` (Linux), `.msi` / `.exe` (Windows) and `.dmg` / `.app` (macOS, signed and notarized), with SHA-256 checksums and reproducible release notes generated from the changelog.
    * Opt-in update check (off by default, respecting privacy principle #6) pointing to GitHub Releases.
  * **User Documentation:**
    * Installation guide, keyboard shortcuts reference, sequential scheduler architecture, undo/recovery guide, and troubleshooting for common SSH/GPG/HTTPS authentication problems.
    * Contributor documentation: architecture overview, crate boundaries, how to run tests/benchmarks, release process.
* **Final Testing Gate (`1.0.0-rc.1` Sign-Off):**
  * 0 open critical or data-loss bugs.
  * Real dogfooding for at least 2 weeks managing all everyday repositories exclusively from the app.
  * Clean-install verification on fresh Windows, macOS and Linux machines/VMs.
* **Deliverable:** Official **`v1.0.0-rc.1`** release with native binaries ready for open testing before `1.0.0`.

---

## 5. Milestone Summary Table

| Version | Main Milestone | Key Technical Focus | Mandatory Verification |
| :--- | :--- | :--- | :--- |
| **`0.1.0-alpha.1`** | Workbench Shell & Projects | `crisol` chrome, tabs, groups, per-project colors, `repo-store`, CLI launcher | Persistence tests + `egui_kittest` |
| **`0.2.0-alpha.2`** | Sequential Git Engine & Sidebar | `git-scheduler` (`P0–P3`), ahead/behind dots, dirty highlight, `notify` | 50-repo stress test (max 1 concurrent `git`) |
| **`0.3.0-alpha.3`** | Git Graph (Left Half) | Lane algorithm, virtualized `egui::Painter`, filters, commit compare | Complex topologies + 20k-commit benchmark |
| **`0.4.0-alpha.4`** | Staging, Commits & Diffs (Bottom Right) | Hunk/line staging, commit/amend, diff viewer, blame, branch actions, undo v1 | Full E2E cycle + `git fsck` + undo tests |
| **`0.5.0-beta.1`** | Metrics & Disk (Top Right) | `git-analytics` (`ignore`), `crisol-plot`, SQLite cache, workspace dashboard | Size accuracy + cancellation `< 50 ms` |
| **`0.6.0-beta.2`** | Integrated Console & Audit Log | `portable-pty` + VT100 emulator linked to active tab, operations journal | Zero zombie processes + watcher sync |
| **`0.7.0-beta.3`** | Remotes, Local Auth & Conflicts | SSH/HTTPS/GPG native, conflicts, interactive rebase, bisect, worktrees, submodules | `bare` repo tests + real auth matrix |
| **`0.8.0-beta.4`** | VS Code Polish, Performance & A11y | Async palette, settings, keybindings, i18n, accessibility, profiling | Start `< 300 ms`, `< 150 MB` RAM |
| **`1.0.0-rc.6`** | Commit Table 2.0 | Per-row lane width, fixed columns, sideways scroll, compact, inline details | Visual baselines ×3 OS + 20k-commit budget |
| **`1.1.0-rc.1`** | Workspace Superpowers | Bulk ops, attention board, timeline, content search across repos | 50-repo bulk run, sequential, every outcome reported |
| **`1.1.0-rc.2`** | Forges & Parity | `gh`/`glab` PRs, CI badges, drag & drop, reflog, tree at commit, LFS | Recorded CLI fixtures, no network in CI |
| **`1.1.0-rc.3`** | Safety Net & Hygiene | Secret scanner, hooks manager, guided maintenance, branch policies | Scanner corpus + reversible maintenance |
| **`1.1.0-rc.4`** | Local-First AI (opt-in) | Commit/PR drafts, explain diff, NL history queries | Zero network when disabled |
| **`1.1.0-rc.5`** | 🚀 Conflict Radar | `merge-tree` simulation, hot zones, rebase rehearsal | 100 % detection, never writes refs |
| **`1.1.0-rc.6`** | 🚀 Semantic Git | `tree-sitter` semantic diff, symbol timeline, semantic blame | Per-language rename/move corpus |
| **`1.1.0-rc.7`** | 🚀 Workspace Time Machine | Repo dependency map, change sets, snapshots, time scrubber, cross-repo undo | Snapshot round-trip + `git fsck` |
| **`1.1.0-rc.8`** | 🚀 Simulate Before You Act | Sandbox previews, before/after graph, ghost commits | Real repo untouched (hash-verified) |
| **`1.0.0-rc.1`** | Stabilization & Packaging | Edge cases, security review, cross-platform CI, `.deb`/`.msi`/`.dmg` | 2-week dogfooding + 0 critical bugs |

---

## 6. Technical Risk Matrix and Mitigations

| Risk | Impact | Mitigation Strategy |
| :--- | :--- | :--- |
| **`git` process storm when opening 50+ repos** | OS freeze, high CPU, `.git/index.lock` failures | Strictly sequential queue (`max_in_flight = 1`), `P0–P3` priorities, `--no-optional-locks` on reads and lazy scanning. |
| **Disk scan blocking I/O on `node_modules` or `target`** | Slow computation of ignored/temporary space | Always run at `P3`, cache by `(repo_id, head_oid)`, immediate cooperative cancellation and optional depth limit/timeout. |
| **Hidden SSH/HTTPS password prompts** | Sequential worker hanging forever on `stdin` | Force `GIT_TERMINAL_PROMPT=0` and `BatchMode=yes` on automatic tasks + strict per-command timeout; delegate explicit interaction to the integrated console. |
| **Slow graph on giant monorepos** | FPS drops while scrolling | Incremental commit paging + per-block lane computation + virtualized rendering of only the visible range. |
| **PTY incompatibility on Windows vs Unix** | Broken console or orphaned processes | `portable-pty` wrapped in `term-pty` with automated CI tests on all 3 OSes and guaranteed cleanup in `Drop`. |
| **Data loss from destructive operations** | Lost user work, loss of trust | Strict confirmations, safety stashes/backup refs, undo journal, `--force-with-lease` only, preview before `clean`/`prune`. |
| **Malicious or untrusted repository config** | Arbitrary code via hooks/`core.fsmonitor`/`core.sshCommand` | Respect `safe.directory`, warn on untrusted repos, never execute repo-local config in background reads beyond what Git itself does, security review in Phase 17. |
| **File watcher limits exhausted (inotify, FSEvents)** | Stale UI state | Watch only key paths, fallback to periodic polling at `P2`, surface a status hint. |
| **Scope creep before rc.1** | Delayed release | Hard feature freeze for `1.0.0` from rc.6 (Phase 17); the Phases 8–16 feature track lives on `release/1.1.0`; non-essential ideas go to the post-1.0 backlog (§8). |

---

## 7. Final Checklist up to `1.0.0-rc.1`

Each box must be checked (with its Testing Gate green) before moving to the next phase.

### Phase 0 — `0.1.0-alpha.1`
- [x] Cargo workspace with all crates compiling (`git-core`, `git-scheduler`, `git-graph`, `git-analytics`, `git-ops-journal`, `repo-store`, `term-pty`, `test-fixtures`, `app-desktop`)
- [x] `rustfmt`, `clippy -D warnings`, `cargo-deny` and pinned MSRV configured
- [x] Linux CI running fmt + clippy + tests
- [x] Workbench shell: title bar, tab strip, status bar, split panes
- [x] Theme management with the 9 `crisol` themes, persisted
- [x] `repo-store` with versioned schema migrations
- [x] Add / remove / reorder repositories + root-directory scan
- [x] Repository groups (create/rename/delete, drag & drop, favorites)
- [x] Automatic + manual per-project color
- [x] Command Palette (`Ctrl+Shift+P`) + quick repo switcher (`Ctrl+P`)
- [x] CLI launcher `git-herder [path]` + single-instance behavior
- [x] `tracing` logging to a rotating local file
- [x] ✅ Gate: `repo-store` unit tests + `egui_kittest` smoke (0 and 20 repos)

### Phase 1 — `0.2.0-alpha.2`
- [x] `git` binary discovery + minimum-version check + error screen
- [x] Porcelain v2 `-z` parsers (branch, detached HEAD, ahead/behind, staged/unstaged/untracked, in-progress operations)
- [x] Worktree and submodule detection
- [x] `safe.directory` / dubious-ownership detection
- [x] Sequential scheduler: `P0–P3`, cancellation, coalescing, per-repo locks, timeouts
- [x] Command instrumentation feeding status bar activity
- [x] Sidebar: ahead/behind dots, dirty highlight, in-progress badge, color
- [x] Sidebar filter (name, group, dirty/ahead/behind toggles)
- [x] `notify` watcher with debounce + polling fallback
- [x] Missing/moved repo handling (*Locate…* / *Remove*)
- [x] ✅ Gate: integration suite for all repo states
- [x] ✅ Gate: 50-repo stress test (never > 1 concurrent `git`, stable 60 FPS)
- [x] ✅ Gate: parser fuzz/property tests

### Phase 2 — `0.3.0-alpha.3`
- [x] Paged/incremental log loading (500-commit blocks)
- [x] Deterministic lane algorithm with lane reuse
- [x] Theme-aware branch palette + stable per-branch color option
- [x] Ref badges: HEAD, local, remote, tags, uncommitted-changes node
- [x] Graph options: first-parent, current branch only, hide remotes, tags toggle
- [x] Virtualized rendering with configurable columns
- [x] Toolbar: search (message/hash/author/path), branch filter, jump to HEAD, refresh
- [x] Keyboard/mouse selection synced with the right panel; two-commit compare
- [x] Copy actions (hash, message, command)
- [x] ✅ Gate: topology tests + layout snapshots
- [x] ✅ Gate: 20k-commit benchmark (layout `< 50 ms`, frame `< 4 ms`)

### Phase 3 — `0.4.0-alpha.4`
- [x] Changes view: staged/unstaged/untracked, list/tree toggle
- [x] Per-file and bulk actions (stage, unstage, discard with safety stash, ignore, open, copy path)
- [x] Hunk-level and line-level staging
- [x] Commit box: 50/72 counter, amend, co-authors, template, Conventional Commits lint, signing indicator
- [x] Pre-commit warnings: large files, secrets, conflict markers, line endings
- [x] Hook output displayed on failure
- [x] Diff viewer: unified/side-by-side, word-level, whitespace toggle, syntax highlighting, binary/image handling, renames
- [x] Commit inspection with signature status and containing branches
- [x] Commit compare (commit ↔ commit, commit ↔ working tree)
- [x] File history and blame
- [x] Graph context menu: checkout, branch CRUD, upstream, merge, rebase onto, cherry-pick, revert, reset, tags, stash, export patch
- [x] Undo journal v1 (commit, amend, reset, discard, branch delete, stash drop)
- [x] ✅ Gate: full E2E cycle + `git fsck`
- [x] ✅ Gate: error-handling tests (empty commit, `index.lock`, hooks, binary, Unicode paths)
- [x] ✅ Gate: undo restoration tests

### Phase 4 — `0.5.0-beta.1`
- [x] Disk breakdown: tracked, `.git` (pack/loose/LFS), ignored (top-5), temporary/untracked
- [x] Safe maintenance actions with previews (`gc`, `maintenance`, `prune`, `clean -n`)
- [x] Commit frequency chart with ranges + weekday/hour heatmap
- [x] Disk distribution and churn charts
- [x] `.mailmap`-aware author stats
- [x] KPI cards and health alerts (large files, merged/gone branches, stale worktrees)
- [x] Cross-repository workspace dashboard
- [x] SQLite analytics cache keyed by `(repo_id, head_oid, timestamp)`
- [x] ✅ Gate: size-accuracy tests (nested ignores, symlinks)
- [x] ✅ Gate: cancellation `< 50 ms` with no leaks

### Phase 5 — `0.6.0-beta.2`
- [x] `term-pty` with user's default shell on all OSes
- [x] Emulator: TrueColor, selection, copy/paste, links, scrollback, search, resize
- [x] Lazy per-project PTY session with project pill and instant switching
- [x] Multiple/split terminals per project + restart
- [x] "Run in terminal" for interactive Git actions
- [x] Git Output monitor with filters and copy-as-command
- [x] Operations / Undo sub-tab
- [x] ✅ Gate: PTY lifecycle tests (zero zombie processes)
- [x] ✅ Gate: console Git commands refresh graph/sidebar automatically

### Phase 6 — `0.7.0-beta.3`
- [x] fetch / pull / push / clone with native auth and progress + cancel
- [x] `AuthRequired` banner with "run in console" action
- [x] `--force-with-lease` only + protected-branch warnings + publish branch
- [x] Pull strategy handling (ff-only / merge / rebase)
- [x] Clone dialog (shallow/partial, group, color)
- [x] Remote management (add/rename/remove/edit/prune)
- [x] Sequential global fetch + bulk "Pull all (ff-only)" + opt-in auto-fetch
- [x] Conflict banner, conflict list, quick actions, built-in 3-way view, continue/skip/abort
- [x] Interactive rebase UI
- [x] Bisect assistant
- [x] Worktrees: sidebar display, create, open in tab, remove/prune
- [x] Submodules: status, init/update/sync, open as tab
- [x] Git LFS awareness
- [x] ✅ Gate: bare-remote tests (ff, non-ff, lease rejection, conflicts)
- [x] ✅ Gate: interactive rebase + bisect tests
- [x] ✅ Gate: auth matrix (SSH key, SSH agent, HTTP credential helper, wrong credentials fail fast, GPG and SSH signing) *(automated in `git-core/tests/auth.rs` against real servers on 127.0.0.1: everything on Linux and macOS CI; HTTP credential helper, wrong credentials and SSH signing also on Windows CI)*

### Phase 7 — `0.8.0-beta.4`
- [x] Keybindings editor + `WhenContext` contexts
- [x] Async palette search (projects, branches, commits, files)
- [x] Tab navigation + full session restore
- [x] Global cross-repository search
- [x] Settings dialog (all tabs) + per-repo overrides + import/export
- [x] `CloseGuard` for running Git commands and terminals
- [x] Toasts + optional OS notifications
- [x] Large-repo profiling + diff cache memory cap *(20k commits: layout 4.6 ms, frame 0.97 ms; cap enforced)*
- [x] English + Spanish localization, all strings externalized
- [x] Accessibility: AccessKit, keyboard-only operation, focus rings, high contrast, UI zoom, no color-only state
- [x] ✅ Gate: cold start `< 300 ms`, tab switch `< 16 ms`, `< 150 MB` with 10 tabs *(headless harness: 11 ms / 1.2 ms / 34 MB — confirm RSS with the GPU renderer)*
- [x] ✅ Gate: full `egui_kittest` suite (shortcuts, `640x420`, themes, language, safe close)
- [x] ✅ Gate: screen-reader audit of core flows *(automated AccessKit audit in `tests/a11y.rs`: every control on every screen and dialog has a name; a live NVDA / VoiceOver walkthrough is still recommended before 1.0.0)*

### Phase 8 — `1.0.0-rc.6` Commit Table 2.0 *(unchecked items move to `1.1.0-rc.1`)*
- [x] Per-row lane width (text hugs its branch)
- [x] Badges clipped before fixed columns, `…` overflow with hover list
- [x] Sideways scroll with always-visible bars; per-column toggles; Compact mode
- [x] Inline details under the clicked commit (click / `Esc` / `Enter`)
- [x] Live settings (no "Done" step)
- [x] Resizable + reorderable columns persisted *(1.1.0: header, drag to resize, right-click to move/reset — `e2e_graph::columns_resize_and_reorder_from_the_header`)*
- [x] Inline file diff preview in the unfolded panel *(1.1.0)*
- [x] Collapse merged branches, branch focus mode, minimap, jump to date/tag *(1.1.0: minimap = markers on the scroll bar for HEAD, tags, selection and search matches; `tests/e2e_graph_nav.rs`)*
- [x] ✅ Gate: end-to-end layout tests (wide / narrow / compact / inline) + `egui_kittest` interactions, no screenshot comparison *(`tests/e2e_graph.rs`, `tests/e2e_settings.rs`)*

### Phase 9 — `1.1.0-rc.1` Workspace Superpowers
- [x] Bulk fetch/pull/push/prune/checkout/stash with per-repo result table + retry *(all repositories or one group; bulk push to protected branches asks once — `tests/e2e_bulk.rs`)*
- [x] "Needs attention" board with fix actions *(`app/attention.rs`, `tests/e2e_attention.rs`)*
- [x] Activity timeline + Markdown export *(`ui/timeline.rs`, `tests/e2e_search_timeline.rs`)*
- [x] Content search across repos (pickaxe, path filters)
- [x] Saved workspace views *(sidebar menu + command palette, `tests/e2e_views.rs`)*
- [x] ✅ Gate: 50-repo bulk run, `max_in_flight = 1`, cancellation `< 100 ms` *(`tests/e2e_bulk_stress.rs`: 50 repositories, 10 broken remotes, every outcome reported)*

### Phase 10 — `1.1.0-rc.2` Forges & Parity
- [x] PRs/MRs via `gh` / `glab` / `tea` (list, create, checkout, checks) *(`forge/`, trusted repositories only)*
- [x] CI status badges per branch/commit
- [x] Drag & drop merge/rebase/cherry-pick in the graph *(with a preview of what each brings / replays)*
- [x] Reflog viewer + recovery *(Tools view; "lost" = reachable from no ref)*
- [x] Tree at any commit *(Commit view → Browse files; open / save as)*
- [x] Submodules + LFS first-class *(LFS files / pointers, locks, lock / unlock / force unlock, LFS pull, pointer notice in diffs)*
- [x] ✅ Gate: recorded CLI fixtures, `egui_kittest` drag & drop *(parsers on recorded gh / glab / tea JSON; `e2e_forge` with a recorded `gh` stand-in; `e2e_graph_nav::drag_a_branch_onto_another_row_and_merge_it`; `e2e_history` reflog round trip; `e2e_lfs` where git-lfs is installed)*

### Phase 11 — `1.1.0-rc.3` Safety Net & Hygiene
- [x] Secret scanner before commit/push *(`ops/secrets.rs`; bulk pushes are not scanned yet)*
- [x] Hooks manager *(Tools view; enable / disable by renaming, run in the console, pre-commit framework; trusted repositories only)*
- [x] Guided maintenance (gc, prune, large files) *(largest blobs in history with filter-repo guidance — never run by the app; scheduled `git maintenance start` / unregister, previewed)*
- [x] Per-repo branch policies *(Repository settings: no force push, signed commits only, Conventional Commits only on protected branches)*
- [x] ✅ Gate: scanner corpus, reversible maintenance, untrusted rules kept *(12 true / 15 false positives; hooks disabled by rename, never deleted; untrusted repositories list and run no hooks — `tests/e2e_safety.rs`)*

### Phase 12 — `1.1.0-rc.4` Local-First AI
- [x] Commit message + PR description drafts *(commit message from the staged changes; pull-request title)*
- [x] Explain commit / diff / conflict
- [x] Natural-language history queries (visible, editable search) *(the answer fills the search fields; the user runs it)*
- [x] Local + cloud provider abstraction with per-repo consent *(Ollama, OpenAI-compatible servers, Claude API; key read from an environment variable, never saved; trusted repositories only; files with possible secrets and .env files never sent)*
- [x] ✅ Gate: zero network when disabled, fake provider for UI tests *(`tests/e2e_ai.rs` counts requests; deterministic `Fake` provider)*

### Phase 13 — `1.1.0-rc.5` 🚀 Conflict Radar
- [x] Background `merge-tree` simulation vs upstream, default and overlapping remote branches *(P3, re-queued when pre-empted, re-run after every fetch; Git 2.38+)*
- [x] Radar panel (who, which file, which lines) *(Conflict radar view)*
- [x] Graph risk markers + hot-zone heatmap *("conflict risk" badge; hot zones = files several remote branches edit)*
- [x] Rebase rehearsal *(in memory with merge-tree + unreferenced commit objects)*
- [x] Suggested integration order *(clean merges first, smallest first; then by fewest conflicting files)*
- [x] ✅ Gate: 100 % detection / 0 false positives on corpus; never writes refs or index; `< 2 s` per pair *(`git-core/tests/radar.rs`: conflicting / same-file-other-lines / other-file topologies, refs + index + status compared, rehearsal step, 20k-commit pair; `e2e_radar` with a teammate's pushed branch)*

### Phase 14 — `1.1.0-rc.6` 🚀 Semantic Git
- [x] `tree-sitter` parsing (Rust, TS/JS, Python, Go, Java, C#) *(new crate `git-semantic`)*
- [x] Semantic diff (moves, signature changes, format-only collapse) *(also renames; Commit view summary)*
- [x] Symbol timeline across renames and file moves *(git log --follow + move detection in the commit's other files)*
- [x] Semantic blame *(last commit that changed the logic — reformats and moves don't count)*
- [x] Refactor-aware merge assist *(conflict view: "ours renamed / moved X; theirs changed it", copy the changed version)*
- [x] Per-symbol churn/ownership heatmaps *(File view → Symbols: riskiest first, churn bar, who changed the logic last)*
- [x] ✅ Gate: per-language corpus, cached by blob oid, line-diff fallback *(`git-semantic/tests/corpus.rs`, `e2e_semantic` on a real history; unsupported languages keep the line diff)*

### Phase 15 — `1.1.0-rc.7` 🚀 Workspace Time Machine
- [x] Cross-repo dependency map *(Cargo, npm, Go, Python, submodules, compose; ripple on hover)*
- [x] Change sets (branch, commit, push, PRs as one unit) *(`Change-Set:` trailer; per-repository status; secret scan per repository)*
- [x] Workspace snapshots (save / restore / diff) *(restore stashes uncommitted work first; diff against another snapshot or now)*
- [x] Time scrubber *(the workspace N days ago)*
- [x] Cross-repo undo *("Undo as one step" for the last multi-repository action, through each repository's journal)*
- [x] Release train in dependency order *(notes since each repository's last tag; annotated tags)*
- [x] ✅ Gate: snapshot round-trip `git fsck` clean, resumable partial failures *(`tests/e2e_workspace.rs`; dependency fixtures per ecosystem in `workspace/deps.rs`)*

### Phase 16 — `1.1.0-rc.8` 🚀 Simulate Before You Act
- [x] Sandbox execution (ephemeral worktree / `merge-tree`) for risky ops *(a throw-away `git clone --shared` with the same refs; merge, rebase, interactive rebase, cherry-pick, revert, reset run there with the same code first — `ops/sandbox.rs`; Settings switch, on by default)*
- [x] Before/after graph preview *(kept / rewritten / dropped / new)*
- [x] Plain-language impact summary *(rewritten, dropped, new, already pushed, files that would conflict)*
- [x] Ghost commits while composing *(the commit being written on the uncommitted-changes row; an interactive-rebase plan is previewed before it runs)*
- [x] Learning mode (equivalent Git commands)
- [x] ✅ Gate: real repo hash-verified untouched; preview == result on corpus; sandbox cleanup on crash *(`tests/e2e_simulate.rs`: refs + index + status + HEAD compared; trees and subjects equal for rebase / reset / cherry-pick / revert / merge; conflict predicted without a rebase in progress; stale sandboxes removed at start)*

### Phase 17 — `1.0.0-rc.1` → `1.0.0` Stabilization
- [x] Feature freeze declared *(from `1.0.0-rc.6`; new features go to `release/1.1.0`)*
- [x] Edge cases hardened (submodules, empty/shallow/partial/sparse repos, long Windows paths, symlinks, case-insensitive FS, moved/deleted repos, special branch names) *(`git-core/tests/edge.rs` on Linux, Windows and macOS CI: >300-character paths, case-only renames; network drives need real hardware and remain a manual check)*
- [x] Corrupted state recovery + sanitized diagnostic export
- [x] Crash handler + session restore after crash
- [x] Security review: command construction, untrusted repo config, `cargo audit`/`cargo deny` clean *(rc.3 audit: untrusted repositories run Git with their executable config neutralised; reveal/open never runs repository files; private single-instance socket; command transports refused; see `tests/security.rs`, `git-core/tests/untrusted.rs`)*
- [x] Cross-platform CI (Linux, Windows, macOS) + benchmark regression tracking
- [ ] Packages: `.AppImage`/`.deb`/`.rpm`, `.msi`/`.exe`, signed + notarized `.dmg`/`.app`, checksums *(all built, install-tested and checksummed in CI since rc.2; signing and notarization are in the Release workflow and turn on with the publisher's certificates as secrets — `docs/signing.md`)*
- [x] Opt-in update check (off by default)
- [x] User documentation (install, shortcuts, scheduler, undo/recovery, auth troubleshooting)
- [x] Contributor documentation (architecture, tests, release process)
- [x] CHANGELOG and release notes *(release notes are the CHANGELOG entry of each tag)*
- [x] ✅ Gate: 0 open critical or data-loss bugs *(no open issues on 2026-12-01; the critical findings of the security audit are fixed and covered by tests)*
- [ ] ✅ Gate: 2 weeks of real dogfooding
- [x] ✅ Gate: clean install verified on fresh Windows, macOS and Linux *(every Release installs each package on fresh CI machines and minimal Debian and Fedora containers, opens it on a demo repository that Git must load, and uninstalls it)*

### `1.0.0-rc.1` Release Acceptance Criteria
- [x] All configured repositories load in the sidebar with their color, group, unpushed-change dot and uncommitted-file highlight, without uncontrolled parallel Git requests. *(`ui_smoke.rs::twenty_repositories_load_sequentially_and_open`)*
- [x] Clicking a repository focuses its existing tab or opens a new one with the exact layout: Git Graph on the left, metrics/disk usage top-right, inspector/staging/diff bottom-right. *(`ui_smoke.rs`, visual suite `screen-repo-graph`)*
- [x] The disk breakdown accurately separates tracked code, `.git`, ignored and temporary files, with native commit-frequency charts in `crisol-plot`. *(`git-analytics/tests/accuracy.rs`)*
- [x] The integrated console opens in the selected project's directory and its changes sync automatically with the UI. *(`term-pty/tests/lifecycle.rs`, `ui_smoke.rs::external_git_activity_refreshes_graph_and_sidebar`)*
- [x] `push`, `pull`, `fetch` and signed commits work transparently with the local Git configuration and authentication. *(`git-core/tests/auth.rs`, `states.rs::remote_cycle_with_bare_repo`)*
- [x] Every destructive operation is confirmed and every undoable operation can be undone from the Operations journal. *(`app-desktop/tests/ops.rs`, `git-ops-journal/tests/undo.rs`)*
- [x] Conflicts, interactive rebase, worktrees and submodules can be handled end-to-end without leaving the app. *(`states.rs::interactive_rebase_and_bisect`, `worktree_and_submodule_operations`)*
- [x] The "Git Output" monitor confirms sequential, ordered behavior free of silent errors. *(`git-scheduler/tests/stress.rs`)*
- [x] Full unit, integration, benchmark and `egui_kittest` suites green on Linux, Windows and macOS.
- [ ] Signed installers published as **`v1.0.0-rc.1`** on GitHub Releases.

---

## 8. Post-1.0 Backlog (Out of Scope for rc.1)

Explicitly deferred to protect the rc.1 scope (PR/MR integration, CI badges and AI suggestions moved to Phases 10 and 12):
* ~~Multi-window support (detach a tab into its own window).~~ *(done on `release/1.2.0`)*
* ~~Plugin/extension API.~~ *(done on `release/1.4.0`: `crates/plugin-host`, *File → Plugins…*, `docs/site/guide/plugins.md`, examples in `examples/plugins/`)*
* ~~Partial `gix`-only mode (no system `git` dependency) for read-only use.~~ *(done on `release/1.4.0`: `git-core::gixr::GixRepo`, `docs/site/app/read-only.md`, `GIT_HERDER_READ_ONLY=1`)*
* ~~Git notes and `git range-diff` viewers.~~ *(done on `release/1.2.0`: notes in the Commit view, range diff in the Tools view)*
