# Changelog

All notable changes to Git Herder. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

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
