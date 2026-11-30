# Changelog

All notable changes to Git Herder. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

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
