# Read-only mode without system Git (gix) — design (1.4.0)

Status: **in progress** — steps 1–4 done, step 5 in review. Roadmap §8, "Partial `gix`-only
mode (no system `git` dependency) for read-only use".

## 1. Goal and non-goals

**Goal.** When `git` is not installed (or too old), Git Herder still opens repositories
and lets you **look**: the graph, branches and tags, a commit with its diff, the working
tree's changes and their diffs, a file at any commit. Today it shows a banner and every
view stays empty.

**Non-goals.**

- Any change to a repository: commit, stage, checkout, fetch, push, merge, rebase,
  stash, tags, notes… stay with system Git. In read-only mode they are disabled with
  *"Needs Git — install it to make changes"*.
- Replacing the CLI where Git is installed. With Git present nothing changes: the CLI
  stays the single source of truth (its behaviour is what users expect, hooks and all).
- Features built on Git porcelain with no gix equivalent yet: conflict radar
  (`merge-tree`), range diff, rebase planner, bisect, hooks, LFS, maintenance,
  reflog recovery, `count-objects` disk metrics. They show *"Needs Git"*.

## 2. What the spike measured (gix 0.91, `default-features = false`,
features `revision`, `status`, `blob-diff`, `index`, `sha1`)

- Builds with the project's toolchain; **+1.9 MB** release binary (stripped, thin LTO),
  **~150 crates** in the tree (`cargo deny` must pass: licenses are MIT/Apache).
- Opening a repository, walking history by commit time and listing refs works.

## 3. The hard part: identical results

The UI was built and tested against the CLI's output. A second reader is only safe if
it returns **the same data**, or the graph, badges and diffs silently differ. The
known traps:

| Area | CLI today | Risk with gix | Plan |
|---|---|---|---|
| **History order** | `git log --date-order` (children before parents, then by date) | gix sorts by commit time only; the graph layout *requires* children before parents | Our own date-order walk on top of gix's commit graph (Kahn's algorithm with a date heap), the order `git` documents. |
| **Refs on commits** | `%D` decorations (HEAD, branches, remotes, tags, stash) | Peeled tags, `HEAD -> branch`, remote HEAD | Build the same `RefLabel`s; compare in tests. |
| **Diff hunks** | Myers, `diff.renames` default, 3 lines of context | imara-diff defaults to histogram; rename rules differ | Force Myers + 3 lines; renames: exact + similarity 50 % as Git's default; tests compare hunks line by line. |
| **Status** | porcelain v2: staged / unstaged / untracked / conflicts / renames, ignored rules, submodules | Index–worktree vs tree–index merge, untracked dirs, `core.autocrlf` | gix `status` with the same untracked mode; fixtures for each case. |
| **Binary / large files** | Git's binary detection | different heuristic | Same rule as `git-core::binary` (NUL in first 8 KB). |
| **Untrusted repositories** | config that runs programs neutralised | gix may run **filter drivers** while computing status | Never run drivers: open with filters disabled; untrusted repos read with repository config ignored where it can execute anything. |

**Equivalence harness (the gate):** for every fixture repository (merges, octopus, tags
annotated / light, detached HEAD, renames, binary, unicode paths, CRLF, submodule,
conflicts, empty repo, shallow), call each read through the CLI and through gix and
require **equal results** after normalisation. A difference is a bug in the gix reader,
never "close enough". The harness runs in CI on Linux, Windows and macOS.

## 4. Architecture

- `git-core` gains a `RepoRead` trait with only the reads read-only mode supports:
  `log`, `status`, `commit_details`, `diff_commit`, `diff_worktree`, `diff_staged`,
  `diff_untracked`, `branches`, `tags`, `remotes`, `stashes`, `show_file`, `head_oid`,
  `rev_parse`, `file_history`.
- `impl RepoRead for Repo` (the CLI, unchanged behaviour) and a new
  `git-core::gixr::GixRepo` behind a cargo feature `gix` (on in the app).
- The engine asks for a reader: the CLI when Git is available, `GixRepo` otherwise.
  Everything else keeps using `Repo` and, without Git, fails with a typed
  `GitError::NeedsGit` the UI shows as *"Needs Git"*.
- A hidden switch `GIT_HERDER_READ_ONLY=1` forces read-only mode on machines that have
  Git, so the e2e tests and anyone can try it.

## 5. In the app

- Banner: *"Git was not found: read-only mode. You can browse history and changes;
  install Git to make changes."* with a link to the installation page.
- Every action that changes a repository is disabled (buttons, menus, palette,
  shortcuts, drag & drop, plugins' proposed operations) with the reason as tooltip.
- Status bar shows **Read-only (no Git)**.
- File watcher and refresh work as now.

## 6. Steps (one rc each)

1. **Reader trait + CLI impl** (no behaviour change) and the **equivalence harness**
   with the CLI against itself (proves the harness).
2. **GixRepo, history**: open, refs, `RefLabel`s, date-order log, commit details, show
   file — equal to the CLI on every fixture.
3. **GixRepo, diffs**: commit, staged, worktree, untracked — equal hunks.
4. **GixRepo, status** — equal on every fixture, filters never run.
5. **App**: reader selection, `NeedsGit`, disabled actions, banner, status bar, e2e in
   forced read-only mode; docs page.

Each step is mergeable alone; until step 5 nothing is visible to users.

## 7. Risks

- **Effort**: steps 2–4 are where the time goes; status (4) is the riskiest. If a step
  cannot reach equality on a case, that case is listed as *"Needs Git"* rather than
  shown differently.
- **Dependency weight**: +150 crates, +1.9 MB. Acceptable for a desktop app; reviewed
  by `cargo deny` like every dependency.
- **gix API churn**: pinned to one minor version; updates are deliberate.

## 8. Notes from step 2

- `walk::date_order` reproduces Git's two passes (`limit_list` + `sort_in_topological_order`);
  with a commit-graph file and `--first-parent`, Git's generation walk counts only
  first-parent edges, so the reader does the same. Checked against Git on random
  histories (fast-import, many equal dates, octopus merges), with and without a
  commit-graph, including commits newer than the graph file.
- Signatures: the reader reports *cannot check* (verifying needs gpg / ssh).
- Log filters (author, grep, path, dates, pickaxe, collapse) and revision ranges answer
  `NeedsGit`.

## 9. Notes from step 3 (diffs)

- The reader writes the patch text Git would print and parses it with the CLI reader's
  `parse_diff`: one path for headers, `index` abbreviations, modes and hunks.
- Hunks: imara-diff's Myers plus Git's indent heuristic, ported position by position
  from `xdiffi.c` (imara's own heuristic differs from Git when only blank lines follow
  a split, and cannot work with `-w`, where equal lines may be indented differently).
  Hunk grouping, context and the `@@` function line follow `xemit.c`.
- Renames: `diffcore-rename.c` step by step — exact (unused source, same basename
  first, 100 candidates), unique-basename pairs at 75 %, then the 4-candidate matrix
  with Git's `spanhash` similarity and `diff.renameLimit`.
- `NeedsGit`: diff drivers (`diff=<name>`), filters / `ident` / encodings, CRLF
  conversion of a file that has CR, `diff.*` settings that change the output, glob
  pathspecs. (Populated submodules were refused here until step 4.)
  Unmerged paths are skipped, as the CLI reader's parser skips Git's combined diffs.
- Tests: corpus, 1 000 random file histories (each rule counted, so the generator is
  known to reach it), 30 000 hunk comparisons with `git diff --no-index` (with and
  without `-w`), every commit of this repository, edge cases (`gix_diff_edges`).

## 10. Notes from step 4 (status)

- Collected as `wt-status.c` does: the work tree against the index (`diff-files`), the
  index against HEAD (`diff-index --cached`, with renames — `status.renames` /
  `diff.renames` off are honoured, `copies` refused), unmerged paths by stage mask
  (`DD AU UD UA DU AA UU`), untracked files with gix's directory walk (`-uall`; a nested
  repository is shown as `dir/`, ignore rules from `.gitignore`, `info/exclude`,
  `core.excludesFile`).
- Header as `--branch --show-stash`: unborn and detached HEAD, upstream (shown without
  counts when it is gone or the branch has no commit), ahead / behind, stash count;
  the operation in progress from the same `detect_operation` the CLI reader uses.
- Submodules: a populated submodule's own status is read (recursively) and split into
  modified and untracked content as `is_submodule_modified` reads the porcelain lines;
  `status` shows either, `git diff` only modified content (`-dirty`) and new commits.
  Any `ignore` setting for submodules (`.gitmodules`, config, `diff.ignoreSubmodules`)
  answers `NeedsGit`.
- Speed: stat data is trusted unless racily clean (then the content is hashed), `lstat`
  runs on several threads like `core.preloadIndex`, and a valid cache tree equal to
  HEAD's tree skips the index comparison. On 20 000 files: as fast as `git status`.
- Tests: corpus and every random file history now include status; `gix_status` covers
  ignore rules, nested repositories, every unmerged shape, merge and rebase stopped on
  conflicts, renames on / off, racy edits, unborn / detached / gone upstream / stash,
  dirty submodules in each state, and a 3 000-file tree on the parallel path.
