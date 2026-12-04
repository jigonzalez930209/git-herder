# Changelog

All notable changes to Git Herder. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

## [1.5.0-rc.3] — 2026-12-04

### Fixed
- **Cancelling or timing out a Git command no longer risks killing the whole desktop
  session on Ubuntu 22.04**: the process-group kill used `kill -KILL -<pid>`, which
  procps-ng 3.3 misreads; it now uses `kill -s KILL -- -<pid>` and never signals pid 0/1.
  This was also what took down the Linux release runner.

## [1.5.0-rc.2] — 2026-12-04

### Fixed
- **Windows build**: a Unix-only import no longer breaks compilation with `-D warnings`.
- **Windows tests**: the diff equivalence test no longer demands quoted paths (impossible
  there), and the shell-quoting test expects `cmd.exe` double quotes.
- **Release (Linux)**: the packaging job frees runner disk space and builds tests without
  debug info, so the runner no longer dies during the test step.

## [1.5.0-rc.1] — 2026-12-04

### Security
- **Comprehensive security & resource-leak audit** (documented in `docs/site/safety/audits.md`):
  - Preserved case-sensitive subsection matching in untrusted-repository config neutralization, added `gpg.ssh.defaultKeyCommand` / `uploadpack.packObjectsHook` / `submodule.*.update`, and fixed linked-worktree/bare cache invalidation.
  - Hardened `plugin-host` and app plugin integration: enforced `write-repo` on `command/run` `ops`, bounded concurrent JSON-RPC host calls, rejected BiDi/control characters in manifests and URLs, scrubbed sensitive environment variables, bounded channels/caches, throttled `ui/open-url`, fixed spawn races and exit shutdown, and cleaned trust on repository removal/relocation.
  - Hardened the built-in `gix` reader: rejected path traversal, intermediate symlinks, FIFOs/devices and oversized worktree files; bounded submodule and tree recursion depths; fixed a TOCTOU panic in status; capped `GixCache`.
  - Hardened AI, Forge, diagnostics, terminal, and file opening: added secret scanning and size limits to `ExplainConflict`, rejected `curl -K` newline injection and non-HTTP(S) AI URLs, fixed pipe-buffer deadlocks in AI and Forge CLIs, killed full process groups and scrubbed URL credentials in `git-core`, improved secret redaction in diagnostics, checked symlink targets in `is_launchable` and reaped detached processes, and fixed `term-pty` bracketed-paste sanitization and `Drop` ordering.

### Added
- **Read-only mode without Git**: when system Git is missing or too old, Git Herder no
  longer stays empty. A built-in reader shows the graph, branches, tags, stashes,
  remotes, commits with their diffs and the working tree's changes, exactly as Git
  shows them. Buttons, menus and palette entries that change a repository are greyed
  out with *Needs Git — install it to make changes*, and views that need Git (blame,
  file history, metrics, radar…) say so instead of staying empty. A banner and
  **Read-only (no Git)** in the status bar tell you; the built-in reader never runs
  hooks, filters or any other program. *Settings → Git → Read-only mode when Git is
  missing* turns it off; `GIT_HERDER_READ_ONLY=1` forces it on a machine that has Git.
- **Fetch all & update all branches**: repository-level sync button (with a warning
  confirmation dialog) that fetches all remotes and fast-forwards tracking local branches.
- **Interactive status bar**: click branch, dirty changes, LFS, Git queue, or Read-only
  indicators to jump directly to the matching view or setting.
- **Activity bar shortcuts (`Ctrl+1`..`Ctrl+7`)** and explicit **Simulate…** submenus
  on branch and commit menus.

### Changed
- **1.5.0 UI/UX redesign**:
  - Single repository action bar with a `⋯` sync overflow menu.
  - 1-row responsive graph toolbar with unified Search/Go-to, active-filter badge, icon
    toggles for *Compact* and *Collapse merged*, and automatic hiding of the *Date* column
    below 620 px unless pinned.
  - Grouped 2-cluster Activity Bar (`Changes`, `Commit`, `Refs`, `Pull Requests`, `Radar` |
    `General`, `Tools`) with count badges and segmented sub-tabs for `Refs` and `Tools`.
  - 3-tab Workspace Dashboard (*Overview*, *Search & Activity*, *Workspace*) with
    2-column Workspace Systems cards and bulk actions exposed in the Command Palette.
  - Unified 7-tab Settings dialog (*General*, *Git*, *Terminal*, *AI*, *Plugins*,
    *Privacy*, *Shortcuts*), centered multi-field dialogs, smart default inspector tab
    (*Changes* when dirty, *Commit* when clean), auto-loaded lazy views (*Radar*,
    *Reflog*, *Hooks*), and a dismissible active Saved View chip.
- **Commit graph ergonomics**: double-click branch pills or branch list items to
  checkout; local branches stay leftmost while tags/releases/stashes/PRs render as
  icon-only pills with full hover tooltips and bounded 100 px × 5-line scroll in
  compact mode; clicking a changed file in an unfolded commit opens it directly in the
  right-hand Commit view.

### Fixed
- **Detached windows on Wayland**: switched native detached windows to deferred
  viewports (`ViewportClass::Deferred`) and immediately hide/minimize them on
  close/re-attach so they stay responsive and close cleanly even when the main window is
  occluded.
- Fixed active-tab color stripe offset and removed duplicate sequencer banners and bulk
  progress modals.

## [1.4.0-rc.1] — 2026-12-02

### Added
- **Plugins** (*File → Plugins…*): small programs in any language, in their own folder
  with a `plugin.toml`, talking JSON-RPC over standard input / output. They add commands
  (palette, commit, branch, file and repository menus), badges in the graph, lines in
  the Commit view, and reactions to commits, fetches, pulls, pushes, merges and
  checkouts. A plugin is off until you turn it on (again after its command or
  permissions change), never runs for untrusted repositories, asks Git Herder for
  things only with the matching permission (`read-repo`, `write-repo`, `notify`,
  `open-url`), and can only *propose* operations — you confirm them and they run
  through the usual confirmations, preview and undo. A plugin that hangs is skipped
  (badges after 2 s, commands after 30 s) and suspended after three timeouts in a row.
  Two examples in `examples/plugins/`: *Ticket links* and *Copy as patch*.

### Changed
- **Commit graph drawn like Git Graph**: every branch keeps its lane and color for its
  whole life. The first parent always continues straight down in the commit's own lane
  and lines that wait for the same parent converge into it there, instead of one line
  jumping into the other's lane early — `main` no longer switched lane and color below
  the point where a feature branch started.
- **Graph lines no longer break where branches cross**: a merge line joining a lane
  that runs on (several branches open at once) cut that lane at the merge's height, and
  a root commit at the tip of its own branch left a phantom line below it. Every line
  is now continuous, checked on thousands of random histories, whole and page by page.
- **crisol 1.16.3** (from 1.15): crisp text and icons at fractional scales (80 %, 110 %,
  a 1.25 desktop factor); the window resizes from every edge and corner, with the
  resize cursor on hover; on Windows the restored window no longer shows black bands on
  the top and left.

### Documentation
- Branch diagrams in the Git Graph style (same lanes, colors and badges as the app) in
  *Commit graph*, *Branches* (merge vs rebase) and *Tools* (range diff).
- New sections for git notes, range diff and multiple windows; screenshots regenerated.

## [1.2.0-rc.1] — 2026-12-02

Development line `1.2.0` (branch `release/1.2.0`): the post-1.0 backlog of the roadmap.

### Added
- **Git notes** in the Commit view: a commit's note is shown under its message; add,
  edit or remove it without rewriting the commit (`refs/notes/commits`).
- **Range diff** in the Tools view (`git range-diff`): compare two versions of a series
  of commits — before and after a rebase, or the branch against its upstream in one
  click. Each pair is marked same, changed, added or removed; a changed pair unfolds to
  the diff of its two patches.
- **Multiple windows**: *Open in a new window* (tab strip button, or the repository
  menu) moves a repository into its own window with its graph, metrics and inspector;
  the main window goes on with the other tabs. Opening it again brings its window
  forward; closing it, or *Back to the main window*, puts it back as a tab. Dialogs and
  the console stay in the main window.

## [1.1.0-rc.1] — 2026-12-02

Development line `1.1.0` (branch `release/1.1.0`): Phases 8 (leftovers) – 16 of the
roadmap, one `1.1.0-rc.N` per phase. `main` keeps the `1.0.0` line (fixes only).

### Added
- **Bulk actions** on all repositories or one group (dashboard *Bulk actions ▾*, group
  right-click *Actions on this group*): fetch, fetch and prune, fast-forward pull, push,
  stash, checkout a branch. A results window lists every repository as done, skipped
  (with the reason) or failed (authentication, conflict, not fast-forward…), and
  **Retry failed** reruns only those. A bulk push to protected branches asks once first.
- **Needs attention** on the dashboard: work not pushed, commits to pull, merges or
  rebases in progress, conflicts, detached HEAD, deleted upstreams, stale branches, old
  stashes — most urgent first, each with its fix button.
- **My activity** on the dashboard: your commits of the last 1 / 7 / 30 days in every
  repository, by day, with **Copy as Markdown**.
- **Search in changes** (`git log -S`) and a **path** filter in the search across
  repositories.
- **Saved views** of the sidebar filter, applied from the sidebar or the command palette.
- Graph **column header**: drag a column's edge to resize it, right-click to move it or
  reset; widths and order are kept per repository.
- **Focus a branch** (right-click a commit → *Focus …*): its history stays bright, the
  rest is dimmed; the toolbar button ends it.
- **Go to** field in the graph toolbar: a tag, branch, hash prefix or date
  (`YYYY-MM-DD`).
- **Collapse merged**: only HEAD and the branches not merged into it, merged ones
  folded into their merge commit.
- **Scroll-bar markers** for HEAD, tags, the selection and search matches; click one to
  jump there.
- The details unfolded under a commit **preview the selected file's changes**.
- **Pull requests and CI** (new activity-bar view) through `gh`, `glab` or `tea` with
  your own login: open pull requests with CI and review state, checkout, open in the
  browser, create one for the current branch; `#N ✔` badges in the graph. Trusted
  repositories only.
- **Drag & drop** a commit or branch onto another row in the graph: merge, rebase or
  cherry-pick, with a preview of how many commits each brings or replays.
- **Reflog** (Tools view) marking the commits no branch reaches any more, with *Create
  branch here*, *Checkout* and *Browse files*.
- **Browse files** at any commit (Commit view): open a read-only copy or *Save as…*.
- **Secret scan before commit and push**: private keys, cloud and forge tokens, JWTs,
  credentials in URLs, password assignments and `.env` files stop the operation; the
  findings window (masked) offers *Unstage file*, *Ignore file*, *Continue anyway*.
  *Settings → Git → Commits* turns it off.
- **Hooks** (Tools view): enable / disable each hook (renamed, never deleted), run it
  in the console, run the pre-commit framework. Trusted repositories only.
- **Largest files in history** and **scheduled background maintenance** in the
  Maintenance menu, previewed; removing a file from history is explained, never run.
- **Repository settings…** (right-click a repository): auto-fetch, metrics, pull
  strategy, trust, and rules for its protected branches — no force push, signed
  commits only, Conventional Commits only.
- **Simulate before you act**: merges, rebases (also interactive), cherry-picks,
  reverts and resets first run in a throw-away copy of the repository and show their
  exact result — the branch before and after (kept / rewritten / dropped / new), *3
  commits rewritten, 1 of them already pushed, 2 files would conflict*, and the Git
  command it will run — before **Run it** changes anything. *Settings → Git → Preview
  risky operations first* (on by default). The commit being written shows as a ghost
  on the uncommitted-changes row of the graph.
- **Workspace time machine** (dashboard): the **dependencies** between your
  repositories read from Cargo, npm, Go, Python, submodules and compose files (and
  what a change in one ripples to); **snapshots** of every repository's branch and
  commit — restore one (uncommitted work is stashed first), compare it with another or
  with now; the workspace **N days ago**; **change sets** that create the same branch,
  commit (with a `Change-Set:` trailer), push and open pull requests in several
  repositories as one unit, failures reported and resumable; a **release train** that
  tags repositories in dependency order with the changes since their last tag; and
  **Undo as one step** for the last multi-repository action.
- **Semantic Git** (tree-sitter; Rust, Python, JavaScript, TypeScript, Go, Java, C#):
  the Commit view summarises a commit by function and type (*parse moved to
  lexer.rs*, *run: signature changed*, *fmt: formatting only*, renames); the File view's
  **Symbols** lists a file's functions by how often their logic changed, who changed it
  last (semantic blame, reformats ignored) and each one's timeline across renames and
  moves; the conflict view helps when one side moved or renamed what the other edited.
- **Conflict radar** (new view, Git 2.38+): your branch's merges with its upstream, the
  default branch and every remote branch touching the same files are simulated in the
  background (nothing is changed) and re-checked after each fetch — *would conflict
  with origin/feature-x (last commit by Ana): src/parser.rs lines 120–160*. A
  **conflict risk** badge marks those branches in the graph; **hot zones** list the
  files several branches edit at once; a **suggested integration order**; and **Rehearse
  rebase** says at which step a rebase would stop and why.
- **AI assistant (opt-in, off by default)** with a local model (Ollama, any
  OpenAI-compatible server such as llama.cpp or LM Studio) or the Claude API: draft a
  commit message or pull-request title, explain a commit or a conflict, ask the history
  in plain words (the answer fills the search fields for you to check and run). Each
  repository asks before anything is sent; untrusted repositories, files with possible
  secrets and `.env` files are never sent; the API key stays in an environment variable.
- **Git LFS** section (Worktrees view): files downloaded or still pointers, locks with
  their owner, lock / unlock / force unlock, *LFS pull*; diffs of LFS pointers say so.
### Fixed
- The last graph column (date) sat past the visible edge with a needless sideways
  scroll: the table counted the always-visible vertical scroll bar as its own width.

## [1.0.0-rc.6] — 2026-12-01

### Added
- **Commits follow their branch** in the graph: each row's text starts right after its
  own branch lines and moves back left where fewer branches run. *Settings → General →
  Commits follow their branch* (on by default) switches back to one aligned column.
- **Details under the commit** (Git Graph style): clicking a commit unfolds its hash,
  parents, author, branches, message and changed files under the row, while the Commit
  view shows the same commit. Click again, `Esc` or **×** folds them; `Enter` toggles;
  *Filters → Open details under the commit* turns it off.
- **Compact** toggle in the graph toolbar: only the graph and the message.
- **Horizontal scroll** in the graph when the pane is too narrow, with always-visible
  scroll bars, instead of squeezing or hiding columns.
- Roadmap: Phases 8–16 before the feature freeze (multi-repository operations, forges,
  safety net, local AI, Conflict Radar, Semantic Git, Workspace Time Machine, operation
  previews).

### Changed
- **Settings apply as you change them**; *Done* only closes the dialog.
- Hash, author and date columns have a fixed width and nothing overlaps them; the graph
  is no longer cut at 40 % of the pane.
- Testing: layout is checked by end-to-end tests with a layout probe (no overlaps, text
  after its lanes, details under their row, sideways scroll) instead of per-OS
  screenshot comparison; screenshots are still produced for review.

## [1.0.0-rc.5] — 2026-12-01

### Added
- **Fetch, pull and push buttons** next to *Refresh* in the graph toolbar (icons only).
  Count badges show what is new: solid blue = commits to pull and solid green = commits
  to push on the current branch; an outlined grey count means other local branches have
  something pending. The tooltip names each branch and its count.
- **Fetch on start-up** (Settings → Remotes, on by default): every repository is
  fetched once in the background when the app opens, so the badges are current. The
  periodic automatic fetch is unchanged; automatic fetches no longer show a toast or a
  system notification per repository.

### Fixed
- Commits with several branches or tags overlapped the rest of the row, and scrolling
  to them widened the graph pane. Extra badges now wrap onto more lines and the row
  grows taller instead.
- Image diffs flickered and never finished loading when a commit changed several
  images and all its changes were shown stacked: each image now has its own cache
  entry instead of evicting the others.
- The window could freeze after a status refresh with staged files: the commit
  warnings (`git diff --cached`) ran on the UI thread; they now run on the worker.
- The status bar flashed short-lived Git tasks ("queued 1 / 0") whenever the mouse
  moved; it now shows only tasks running for 400 ms or more.

## [1.0.0-rc.4] — 2026-12-01

### Changed
- **Activity bar.** The right column is now one view chosen from a VS Code-style icon
  bar on the right edge: *General* (metrics, health, disk, maintenance; the default),
  *Changes*, *Commit*, *Branches*, *Stashes*, *Tags*, *Remotes*, *Worktrees*, *File* and
  *Tools*. Hovering an icon shows its name and a short explanation; *Changes* carries a
  count badge. A merge conflict always takes over the view.
- **Changes view:** the file list / commit box and the diff are split by a draggable,
  remembered divider, so the diff can use most of the height. Co-authors are collapsed
  behind an arrow (marked with "•" when filled in).
- **Title bar** drawn edge to edge: window controls are full height and flush with the
  corner, the stray separator is gone, and all free space between the menus and the
  controls drags the window (double-click maximizes).

### Fixed
- Ubuntu / GNOME offered *Force Quit* whenever a file or folder dialog was open: native
  dialogs now run off the UI thread.
- The commit graph flashed twice after push, pull, fetch or refresh; it now keeps its
  rows until the reloaded history arrives.
- Clicking the text of a graph row showed a text cursor and did nothing; the whole row
  is clickable again.
- Branch lanes in the graph were drawn with gaps between rows; they are continuous.

## [1.0.0-rc.3] — 2026-12-01

### Security
- **Untrusted repositories cannot run programs through their own configuration.**
  Opening a repository ran its `.git/config`: `status` executed filter drivers and
  `core.fsmonitor`, `diff`/`blame` executed `textconv`, commits ran its hooks. Until a
  repository is trusted, every Git command neutralises the executable keys it sets
  (including included files) and disables its hooks; the user's global configuration is
  untouched. A banner names what was turned off; *Trust repository* restores it.
- *Reveal* never opens the file itself, and *Open* refuses files that can run a program
  (`.exe`, `.bat`, `.lnk`, `.desktop`, scripts, executable bit), showing them instead.
- The single-instance socket is private to the user (Unix: a file in a `0700` folder);
  other local users could open repositories in someone else's window.
- Remote URLs with command transports (`ext::`, `fd::`) or option-like values are
  refused; the update check runs outside any repository; diagnostics redact secrets in
  query strings.

### Fixed
- A `core.sshCommand` in the user's configuration (a key, port or proxy) was ignored by
  fetch / pull / push; it is used and kept non-interactive.
- Paths longer than 260 characters on Windows (`core.longpaths`).
- The sidebar's *Trust (safe.directory)* now runs the real `safe.directory` fix.
- Small windows: the metrics pane shows its header instead of clipped cards.

### Added
- **Rename files**, including case-only renames on macOS and Windows.
- **Commit everything in one step** when nothing is staged; **Ctrl/⌘+Enter** commits.
- Proper singular / plural wording; clearer commit-signing status with a tooltip.
- Accessibility: every control has a name for screen readers (combo boxes, form fields,
  rebase planner buttons, palette search).
- Automated tests: authentication matrix (SSH key and agent, HTTP credential helper,
  GPG and SSH signing), screen-reader audit, untrusted-repository attack, Windows long
  paths and case-only renames.

## [1.0.0-rc.2] — 2026-11-30

Second release candidate: complete set of packages, each installed and opened in CI,
and the visual fixes found by the new cross-platform screenshot tests.

### Added
- **Packages**: Linux `.rpm` and `.AppImage`; macOS portable `.tar.gz` (universal) next
  to the `.dmg`. The full set: `.deb`, `.rpm`, `.AppImage`, `.tar.gz` (Linux x86_64),
  `.exe`, `.msi` (Windows x86_64), `.dmg`, `.tar.gz` (macOS universal).
- **Install tests**: every package is installed, launched and uninstalled in CI; `.deb`
  and `.rpm` on minimal Debian and Fedora images. `git-herder --smoke-test [PATH]` opens
  the real window, renders and exits (`GIT_HERDER_SMOKE_SHOT` saves a screenshot).
- **Visual regression suite**: 43 scenes (screens, dialogs, repository states, themes,
  high contrast, zoom, Spanish, minimum and 1024×768 sizes) compared with per-OS
  baselines on Linux, Windows and macOS.

### Fixed
- The right column (metrics and inspector) no longer runs past the window edge at
  1024 px: the graph drops the author and hash columns on narrow panes, its toolbar
  wraps, and metric cards flow onto new rows.
- The window title no longer covers the menus on narrow windows or in Spanish.
- The sidebar header is shortened with "…" instead of overlapping its buttons.
- Turning high contrast off restores the theme immediately.
- Health alerts are translated.
- Status bar: "1 change" instead of "1 changes".
- Linux packages run on older and stable distributions (built against glibc 2.35) and
  declare the window and OpenGL libraries they load; the app no longer panics at start
  on a minimal system (`libxkbcommon-x11.so` missing).
- `.rpm` builds with pre-release versions (`1.0.0~rc.2`).

### Known open items before 1.0.0
- Manual authentication matrix (SSH agent, HTTPS helper, GPG / SSH signing) and a
  screen-reader audit of the core flows.
- Windows / macOS installers are **not code-signed** yet.
- Two weeks of real-world use.

## [1.0.0-rc.1] — 2026-11-30

First release candidate, distributed privately for evaluation.

### Known open items before 1.0.0
- Manual authentication matrix (SSH agent, HTTPS helper, GPG / SSH signing) and a
  screen-reader audit of the core flows.
- Windows / macOS: edge cases (long paths, case-insensitive file systems, network
  drives) and clean-install verification; installers are **not code-signed** yet.
- Two weeks of real-world use.

### Added
- **Workbench**: native `crisol` shell with title bar, tabs, status bar and split panes;
  9 themes, UI zoom, high contrast; English and Spanish.
- **Multi-repository sidebar**: groups, favourites, per-project colours, drag & drop,
  unpushed / behind / dirty / in-progress indicators, filters, missing-repo handling.
- **Sequential Git engine**: one prioritised queue (`P0`–`P3`) with coalescing,
  cancellation, timeouts and a full command log; never more than one `git` process.
- **Commit graph**: paged loading, deterministic lanes, ref badges with icons, search
  and filters, configurable columns, stable branch colours, keyboard navigation,
  two-commit compare and a full context menu.
- **Inspector**: file / hunk / line staging, commit box (50/72, amend, sign-off,
  co-authors, templates, Conventional Commits, signing status, pre-commit warnings),
  diff viewer (unified / side-by-side, word-level, syntax highlighting, image preview),
  commit details, branches, stashes, tags, remotes, worktrees, submodules, file history
  and blame, interactive rebase planner, bisect assistant, built-in 3-way conflict view.
- **Undo journal** for commit, amend, reset, discard, branch delete and stash drop.
- **Metrics**: exact disk breakdown, commit frequency, weekday × hour heatmap, churn,
  authors, health alerts, maintenance with previews, SQLite cache; workspace dashboard
  with global commit search.
- **Integrated console**: per-project PTY terminals (split, restart, search, links),
  Git Output monitor and Operations / Undo tab.
- **Remotes**: fetch / pull / push / clone using the local Git authentication, live
  progress with cancel, `--force-with-lease` only, protected branches, bulk fetch and
  fast-forward pull, opt-in auto-fetch, "run in terminal" for interactive auth.
- Command palette over commands, repositories, branches, commits and changed files;
  editable shortcuts with contexts.
- Opt-in OS notifications and update check (both off by default); diff cache memory cap.
- Application icon for Linux (hicolor + desktop entry), Windows (`.ico` in the `.exe`)
  and macOS (`.icns`).
- Crash reports with session restore, corrupted-workspace recovery and sanitized
  diagnostic export.

### Fixed
- Endless refresh loop caused by file *access* events from the app's own Git reads.
- Missing glyphs (now Lucide icons and bundled symbol fonts) and touching controls.
- Repository-controlled names are shell-quoted before reaching the integrated terminal.
- Bundled SQLite upgraded for RUSTSEC-2026-0459.

### Performance (measured)
- Graph layout of 20 000 commits: 4.6 ms; workbench frame: 0.97 ms.
- Cold start 11 ms, tab switch 1.2 ms, 34 MB resident with 10 tabs (headless harness).
