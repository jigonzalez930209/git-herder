# Features

Everything Git Herder 0.1.0 does, by area. Changes after 0.1.0 are listed in the
[Changelog](./changelog).

## Workbench

- Native `crisol` shell: title bar drawn edge to edge, tabs, status bar and split panes;
  the window resizes from every edge and corner, crisp text and icons at fractional
  scales (80 %, 110 %, 125 %).
- 9 themes, UI zoom, high contrast; English and Spanish.
- **Activity bar** with two clusters (*Changes*, *Commit*, *Refs*, *Pull Requests*,
  *Radar* | *General*, *Tools*), count badges, segmented sub-tabs and `Ctrl+1`..`Ctrl+7`.
  A merge conflict always takes over the view; the default inspector tab is *Changes*
  when the repository is dirty and *Commit* when it is clean.
- **Interactive status bar**: branch, changes, LFS, Git queue and read-only indicators
  jump to their view or setting; only tasks running 400 ms or more are shown.
- **Multiple windows**: *Open in a new window* moves a repository into its own window;
  closing it puts it back as a tab.
- **Command palette** over commands, repositories, branches, commits, changed files,
  saved views and bulk actions; editable shortcuts with contexts.
- Unified 7-tab **Settings** (*General*, *Git*, *Terminal*, *AI*, *Plugins*, *Privacy*,
  *Shortcuts*) that apply as you change them.
- Accessibility: every control has a name for screen readers.

## Multi-repository workspace

- **Sidebar**: groups, favourites, per-project colours, drag & drop, unpushed / behind /
  dirty / in-progress indicators, filters, **saved views**, missing-repository handling.
- **Workspace dashboard** (*Overview*, *Search & Activity*, *Workspace*): global commit
  search with `git log -S` and a path filter, **Needs attention** (unpushed work, commits
  to pull, operations in progress, conflicts, detached HEAD, gone upstreams, stale
  branches, old stashes) with a fix button each, and **My activity** of the last
  1 / 7 / 30 days with *Copy as Markdown*.
- **Bulk actions** on every repository or a group: fetch, fetch and prune, fast-forward
  pull, push, stash, checkout. Results list done / skipped / failed, with **Retry failed**.
- **Workspace time machine**: dependencies between repositories (Cargo, npm, Go,
  Python, submodules, compose), snapshots to restore or compare, the workspace *N days
  ago*, **change sets** across repositories as one unit, a dependency-ordered **release
  train**, and **Undo as one step** for multi-repository actions.

## Commit graph

- Paged loading, stable lanes and colours in the Git Graph style: every branch keeps
  its lane for its whole life, lines never break where branches cross (checked on
  thousands of random histories). 20 000 commits lay out in under 5 ms.
- Ref badges with icons (local branches first; tags, stashes and PRs as icon pills with
  tooltips), commits that follow their branch, **details under the commit** with a
  preview of the selected file's changes.
- One-row responsive toolbar: fetch / pull / push with pending-count badges, unified
  **Search / Go to** (tag, branch, hash, date), filters with an active badge, *Compact*,
  *Collapse merged*, **Focus a branch**.
- Resizable, reorderable columns kept per repository; horizontal scroll; scroll-bar
  markers for HEAD, tags, selection and matches.
- **Drag & drop** a commit or branch onto another row to merge, rebase or cherry-pick;
  double-click a branch to check it out; two-commit compare; full context menus.

## Changes, commits and history

- File / hunk / line staging; commit box with 50/72 guides, amend, sign-off, co-authors,
  templates, Conventional Commits, signing status and pre-commit warnings; commit
  everything in one step; `Ctrl/⌘+Enter`.
- Diff viewer: unified / side-by-side, word-level, syntax highlighting, image preview,
  LFS pointers.
- Branches, stashes, tags, remotes, worktrees, submodules, **git notes**, file history
  and blame, **browse files** at any commit, file rename (also case-only).
- Interactive rebase planner, bisect assistant, built-in 3-way conflict view, **range
  diff**, **reflog** with lost commits.
- **Semantic Git** (tree-sitter: Rust, Python, JavaScript, TypeScript, Go, Java, C#):
  commits summarised by function, symbols ranked by logic changes, semantic blame and
  per-symbol timelines across renames.

## Safety net

- **Simulate before you act**: merges, rebases, cherry-picks, reverts and resets run
  first in a throw-away copy and show their exact result before **Run it**.
- **Conflict radar**: background merge simulations against upstream, the default branch
  and every remote branch; conflict-risk badges, hot zones, suggested integration order
  and *Rehearse rebase*.
- **Undo journal** for commit, amend, reset, discard, branch delete and stash drop.
- **Secret scan** before commit and push (keys, tokens, JWTs, credentials, `.env`).
- Protected-branch rules per repository: no force push, signed commits, Conventional
  Commits; `--force-with-lease` only.

## Remotes and forges

- Fetch / pull / push / clone with your local Git authentication (SSH keys and agent,
  credential helpers, `core.sshCommand`), live progress with cancel, fetch on start-up
  and opt-in auto-fetch, **Fetch all & update all branches**.
- **Pull requests and CI** through `gh`, `glab` or `tea`: open PRs with CI and review
  state, checkout, create one for the current branch, `#N ✔` badges in the graph.
- **Git LFS**: downloaded vs pointer files, locks, *LFS pull*.

## Tools

- **Metrics**: exact disk breakdown, commit frequency, weekday × hour heatmap, churn,
  authors, health alerts.
- **Maintenance** with previews, largest files in history, scheduled background
  maintenance.
- **Hooks**: enable / disable, run in the console, pre-commit framework.
- **Integrated console**: per-project PTY terminals (split, restart, search, links),
  Git Output monitor and Operations / Undo tab.
- **Plugins** in any language over JSON-RPC (`plugin.toml`): commands, graph badges,
  Commit view lines and event reactions, behind explicit permissions; operations are only
  proposed and run through the usual confirmations.
- **AI assistant** (opt-in, off by default) with Ollama, an OpenAI-compatible server or
  the Claude API: commit messages, PR titles, explain a commit or conflict, ask the
  history in plain words. Untrusted repositories and possible secrets are never sent.

## Read-only mode without Git

When system Git is missing or too old, a built-in reader shows the graph, refs,
stashes, remotes, commits with diffs and working-tree changes exactly as Git would;
actions that change a repository say *Needs Git*. See
[Read-only mode](../app/read-only).

## Security

- **Untrusted repositories** cannot run programs through their configuration: filter
  drivers, `core.fsmonitor`, `textconv`, hooks and similar keys are neutralised until you
  trust the repository.
- *Open* refuses launchable files; dangerous remote transports are refused; the
  single-instance socket is private to the user; diagnostics redact secrets.
- Process groups are killed on cancel or timeout, URL credentials are scrubbed, and the
  plugin host, built-in reader, AI, forge and terminal paths are hardened — see
  [Security audits](../safety/audits).
- Automatic updates, checked before they are installed and with a way back; opt-in OS
  notifications; crash reports with
  session restore and sanitized diagnostic export.

## Packages

`.deb`, `.rpm`, `.AppImage`, `.tar.gz` (Linux x86_64, glibc 2.35+), `.exe`, `.msi`
(Windows x86_64), `.dmg`, `.tar.gz` (macOS universal). Every package is installed and
launched in CI. Windows and macOS installers are not code-signed yet.
