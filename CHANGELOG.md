# Changelog

All notable changes to Git Herder. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/); versions follow SemVer.

## [Unreleased]

## [0.3.0] — 2026-12-24

### Added

- **Automatic updates.** Git Herder looks for a newer version at the start, downloads it in
  the background and asks before installing it. The download is checked with its SHA-256,
  the new version is tried before it replaces the old one, and the previous one comes back
  by itself if the new one does not start (or by hand, in *Settings → Privacy*).
  Version 0.2.0 cannot do this yet: install 0.3.0 over it once.

### Fixed

- The conflict radar no longer says "no conflicts" when other work interrupted it halfway.
- The conflict radar no longer stays loading for ever when other work stopped it before it began.
- The icons of the right-hand bar stay readable in a small window.

### Changed

- The update check is now on by default and asks GitHub instead of running
  `git ls-remote`. It can be turned off in *Settings → Privacy*.

## [0.2.0] — 2026-12-24

### Fixed — work that could be lost

- A checkout Git refuses no longer pops the user's latest stash, and "stash and switch"
  only re-applies a stash it really created.
- File names are never read as patterns: discarding `[id].tsx` left `d.tsx` changed.
- Pushing a branch pushes that branch, not the one that is checked out, and the secret
  scan reads what is pushed.
- `Reset --hard` during a conflict is backed up first; if a backup fails, nothing runs.
- "Commit all" refuses files still in conflict instead of committing their markers.
- Ignoring a file keeps a `.gitignore` that is not UTF-8 (it was replaced).
- Staging or discarding single lines of a file that is not UTF-8 is refused instead of
  damaging the file.
- Undoing a discard or a hard reset refuses to overwrite newer edits.
- Resolving a conflict keeps Windows line endings.
- Confirmations only promise "you can undo it" when the Operations tab can.

### Fixed — operations that did not do what they said

- "Take ours / theirs" works when that side deleted the file.
- Reword asks for the new message and applies it; interactive rebases skip merges
  instead of stopping halfway; rebases carry uncommitted changes over.
- Messages may start with `#` ("#123 fix login"); only the template's help lines go.
- Merges can be reverted and cherry-picked.
- A message typed while another commit runs is kept, and a double click commits once.
- The preview says when uncommitted changes would make the operation fail.
- The first commit, a squash merge and a discarded symbolic link can be undone.
- Unstaging a rename unstages both names; opening a remote branch that already exists
  locally switches to it; ignoring a name with brackets ignores exactly that file, also
  in linked worktrees.
- A changed shortcut replaces the default one, high contrast is remembered, and the
  command timeout is applied.
- Commits made outside the app in a linked worktree refresh the view.
- Repositories dropped in the sidebar land where the line shows.
- Metrics interrupted by a refresh are computed again instead of showing "cancelled".
- A repository list that cannot be opened is reported instead of starting empty.
- Cancelling is immediate also on a busy machine: Git and its children are stopped with a
  system call instead of starting another program.
- On Windows, cancelling a clone, a fetch or a plugin stops everything it started; the
  download went on in the background and the app waited for it.

### Changed — easier to use

- Conflicted files have their own list, and a conflict is saved only once every part has
  a choice; the view says which side is which, also during a rebase.
- Switching branches with changes that would be overwritten offers to stash them.
- Amending starts from the message of the last commit. Discard has its own button on each
  file, next to stage.
- Side by side uses both halves of the panel, with line numbers. Long diffs and conflicts
  only draw what is visible: scrolling a 16,000-line diff is fluid.
- The graph toolbar fits in one line from 1280 px; the search says it only covers the
  loaded commits.
- Without a diff open, the file list and the commit box use the whole panel; in short
  windows they scroll, so the commit button stays within reach.
- Buttons in narrow panels move to the next line instead of breaking their text.
- Branch and tag labels keep enough contrast in every theme.
- The welcome screen also offers to clone or scan a folder. Closing the clone dialog stops
  the clone.
- Removing a repository from the workspace asks first and says the files stay on disk.
- In Spanish, operations, rebase actions, states and week days are translated.

## [0.1.2] — 2026-12-07

### Security
- **Untrusted repository isolation:** closed bypasses in `DeleteRemoteBranch`, `Journal::undo` (`reset --keep`, `stash apply`, `cat-file`, `hash-object`), and app-triggered `Run in terminal` commands; neutralized `remote.*.vcs` and `commit.template`; disabled config-override caching when local `[include]` directives are present; reset trust and AI consent on repository relocation; and enforced trust checks in forge PR actions.
- **Path & temp-directory safety:** replaced predictable `/tmp` paths in interactive rebase, file previews, and simulation sandboxes with private `0700` temp directories; added `safe_repo_path` containment/symlink checks for conflict resolution and discard undo.
- **Settings, AI, credentials & process cleanup:** preserved local security-sensitive settings (`plugin_consents`, `shell`, `editor`, `diff_tool`, `merge_tool`, `ai`) on settings import; required `https://` when sending AI API keys to non-loopback hosts; scrubbed URL credentials from command summaries, `GitError::Failed`, and journal messages; tightened `0700`/`0600` file permissions on config/journal files; and fixed `kill -s KILL --` in `plugin-host`.
- **Dependencies:** updated `serde_json` to `1.0.157` (`RUSTSEC-2026-0650`).

### Fixed
- **Undo journal & Git reliability:** prevented `BranchCreate` undo from leaving `HEAD` unborn or dropping branches with new commits; aborted `DiscardLines` on backup failure and rejected symlinks/directories in `backup_files`; preserved `ResetMode` (`soft`/`mixed`/`hard`) on `Reset` undo; rolled back auto-stash when `checkout` fails; skipped linked-worktree branches in `fetch_all_branches`; and excluded `refs/git-herder/*` from `git log --all` while expiring old backup refs.
- **Panics, concurrency & performance:** fixed UTF-8 slicing panics in `short()` and terminal search highlighting, spaces in `parse_remotes`, escaped quotes in `split_git_header`, and `schema_version: 0` migrations; added `diff_generation` to ignore stale diffs, cleared loading flags on aborted tasks, prevented zombie `RepoView` leaks on removed repositories, correlated bulk/auto-fetch outcomes by `TaskId`, and eliminated the idle 20 FPS terminal repaint loop.
- **UI/UX:** rendered `app.toasts`; fixed dark-theme contrast on Activity Bar badges; fixed minimum-size (`640×420`) `vsplit` and status-bar overlaps; persisted split-terminal right-pane scrollback; enabled keyboard shortcuts in detached windows; added text-match fallback on `Enter` in graph search and a clear-compare button; added missing `ScrollArea`s to `Stashes`, `Remotes`, `Worktrees`, `Tools`, and `Hooks`; filtered progress banners by repository; added a Detached HEAD banner; opened the 3-way conflict editor directly on click; and fixed wrapping, tooltips, localized labels, and accessibility names across dialogs and inspectors.

## [0.1.1] — 2026-12-06

### Fixed
- **Settings** showed two nested scroll bars: the dialog already scrolls its content,
  so the inner scroll area is gone.
- **Text centred optically in pills and badges**: branch/tag pills in the graph, sync
  and activity-bar counters, sidebar status badges and the drag-and-drop label centre
  the cap height and the ink of the label, not its line box (which includes descender
  space), so the text no longer sits high or low inside its ring.
- **Small buttons** (*Stage all*, *Discard all*, *Run*, *Open*…) keep one point above and
  below the label instead of the frame touching the text.
- **Settings tabs** are left-aligned and centred in their row (crisol 1.16.5).

## [0.1.0] — 2026-12-05

First public release. Everything it includes is listed in
[Features](https://jigonzalez930209.github.io/git-herder/project/features).
