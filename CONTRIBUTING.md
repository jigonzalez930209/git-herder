# Contributing to Git Herder

## Architecture

A Cargo workspace; all Git, analytics, storage and terminal logic lives in crates that do
not depend on `egui`, so it is tested without a GUI.

| Crate | Responsibility |
|---|---|
| `git-core` | Safe `git` runner (no shell, `--` before paths, validated revisions, timeouts, cancellation, live progress) and porcelain v2 `-z` parsers; `Repo` operations. |
| `git-scheduler` | The single sequential queue: priorities `P0`–`P3`, coalescing keys, per-repo locks, deadlines, cancellation, command log. |
| `git-graph` | Incremental, deterministic lane layout for the commit graph. |
| `git-analytics` | Disk breakdown, activity, churn, authors, health alerts. |
| `git-ops-journal` | Undo journal: backup refs, file backups, stash records. |
| `repo-store` | `workspace.json` (versioned migrations, backups) and the SQLite analytics cache. |
| `term-pty` | PTY sessions with a `vt100` screen model. |
| `test-fixtures` | Real temporary repositories in every state, hermetic Git environment. |
| `app-desktop` | The `git-herder` binary: `app/` (state, commands, jobs, frame), `engine/` (bridge to the scheduler), `ops/` (journaled operations), `ui/` (views), `watcher`, `i18n`. |

Data flow: UI → `Cmd` → `App::handle` → `Engine` submits a task → the scheduler runs
it on its worker → `Job` result → `App::apply_job` updates `RepoView` → next frame.
The UI never runs Git on its own thread.

## Rules

- **Never more than 500 lines per Rust file** (`scripts/check-file-size.sh`, enforced in CI).
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo deny check`.
- Every visible string goes through `i18n::t` / `tf` and exists in English and Spanish
  (`strings_a.rs` / `strings_b.rs`, sorted; tests enforce it).
- UI glyphs must exist in the bundled fonts (test `glyphs`); prefer Lucide icons via
  `ui::style`.
- Spacing comes from `ui::style` tokens (4 px grid); never colour-only state.
- Values from repositories that reach the integrated terminal go through
  `ops::shell_quote`.
- One commit per file, Conventional Commits messages.

## Building and testing

Heavy commands run with hard resource limits (3 GB RAM, 6 cores, idle disk I/O):

```
scripts/limited.sh cargo test --workspace
scripts/limited.sh cargo clippy --workspace --all-targets -- -D warnings
scripts/trim-target.sh            # reclaim disk from build artifacts
```

| Suite | What it covers |
|---|---|
| `git-core/tests/states.rs` | Every repository state, full operation cycles with `git fsck`, remotes, rebase, bisect. |
| `git-core/tests/fuzz.rs` | Property tests for the porcelain parsers. |
| `git-scheduler` tests | Ordering, coalescing, cancellation; 50 repositories never run Git concurrently. |
| `app-desktop/tests/ops.rs` | Operations through the journal: line staging, undo of every destructive action. |
| `app-desktop/tests/ui_smoke.rs`, `ui_suite.rs` | `egui_kittest`: empty and 20-repo workspaces, external Git activity, shortcuts, themes, safe close, cache cap. |
| `app-desktop/tests/perf.rs` (ignored) | Cold start, tab switch and memory gates: `cargo test --release -p git-herder --test perf -- --ignored --nocapture`. |
| `app-desktop/tests/visual.rs` (ignored) | Screenshot gallery (review only, never compared): every screen, dialog, repository state, theme, high contrast, zoom, Spanish and the minimum size, saved to `$SCREENSHOTS_DIR/<os>/`. See [Visual testing](#visual-testing). |
| `app-desktop/tests/e2e_graph.rs`, `e2e_settings.rs` | End-to-end layout and interaction rules via the layout probe (no screenshots). See [Visual testing](#visual-testing). |
| Benches | `cargo bench -p git-graph` (layout), `cargo bench -p git-herder --bench ui` (frame time). |

CI runs one job per OS (`linux`, `windows`, `macos`) that builds once and runs, in
sequence, tests (including the end-to-end layout tests), screenshots, the performance gates and the large-repository gate.
OS-independent checks run in parallel Ubuntu jobs: `lint` (file size, fmt, clippy,
cargo-deny), `MSRV 1.95` and, on manual runs only, `benchmarks`. A failing stage does not stop the
next ones; each job's summary lists its stages as ok or failed, and the job fails if any
stage failed.

## Documentation

The documentation site (<https://jigonzalez930209.github.io/git-herder/>) is built with
VitePress from `docs/site` and published by the *Docs* workflow on every push to `main`
that touches it, `CHANGELOG.md` or this file. A change that adds or alters something
visible in the app updates the matching page in the same pull request. Preview locally
with `cd docs/site && npm ci && npm run dev`; `npm run build` fails on dead links.

## Visual testing

There are **no pixel comparisons**: screenshots differ between fonts, renderers and OSes,
and a baseline per OS was slow to maintain. Layout is checked by rules instead.

1. **End-to-end layout tests** (`tests/e2e_*.rs`, part of `cargo test`, every OS). The app
   runs on a real repository and is driven through its accessibility tree (click a row
   by its name, press keys, toggle buttons). While the **layout probe** is on
   (`ui::probe::enable`), views record the rectangles they draw — rows, lanes, commit
   dots, ref badges, summary, columns, unfolded details, graph viewport and content — and
   the tests assert rules on them: nothing overlaps, text starts after its row's lanes,
   details sit between their row and the next, a narrow pane scrolls instead of
   squeezing, compact mode has no columns, settings apply live. A new view should record
   its regions with `probe::record` and get rules in an `e2e_*` test.
   ```
   cargo test -p git-herder --test e2e_graph --test e2e_settings
   ```
   Before trusting a new rule, break the code on purpose and check that the test fails.
2. **Screenshot gallery** (`tests/visual.rs`, stage *Screenshots (review only)* of the CI
   job of each OS). Every screen, dialog, state, theme, language and size is rendered
   with the real renderer and saved, never compared; the *Visual review report* artifact
   shows them side by side for the three OSes. Locally:
   ```
   SCREENSHOTS_DIR=/tmp/shots cargo test -p git-herder --test visual -- --ignored
   ```
3. **Native window** (`git-herder --smoke-test [PATH]`): the real window and OpenGL
   renderer draw 60 frames and exit; `GIT_HERDER_SMOKE_SHOT=file.png` also saves a
   screenshot. `packaging/smoke-test.sh BINARY [LABEL]` runs it on a demo repository
   (under Xvfb when there is no display).
4. **Installed packages** (Release workflow): every package (`.deb`, `.rpm`, `.AppImage`,
   `.tar.gz`, `.msi`, `.exe`, `.dmg`, macOS `.tar.gz`) is installed, run, smoke-tested and
   uninstalled; the *native-review* artifact shows the installed app's window per package.
   Run it on a branch without publishing: *Run workflow* → tag = branch, upload off.

`scripts/visual-report.py OUT COLUMN=DIR …` builds the side-by-side HTML report locally.

## Icons

`packaging/icons/generate.py` (Pillow) generates every icon from one geometry: SVGs,
PNGs 16–1024 px (a simplified mark at ≤ 32 px), `.ico` and `.icns`. Re-run it after
changing the design and commit the outputs.

## CI and branch rules

- `main` is protected: changes land only through a pull request with green CI; no
  direct pushes, force pushes or deletion.
- **CI** runs only on pull requests into `main` (and *Run workflow* by hand). Pushes to
  other branches and the merge into `main` start nothing. Every job has a
  `timeout-minutes`, so a stuck runner is stopped instead of waiting for GitHub's 6 h.
- **Release** runs only when a `v*` tag is pushed, and publishes only a tag whose commit
  is already on `main`. Order: open the PR → green CI → merge → update `main` locally →
  `git tag -a vX.Y.Z[-rc.N]` on `main` → `git push origin vX.Y.Z[-rc.N]`. A tag pushed on
  a branch starts the workflow immediately (merging later does not start it again) and
  is rejected by the *The tag is on main* step.
- `CHANGELOG.md` must have a `## [X.Y.Z[-rc.N]]` section before tagging, or the release
  stops at its first step.

## Release process

Nothing is pushed, tagged or published before `1.0.0-rc.1` gates in `ROADMAP.md` pass.

1. All checklist items and gates of the target version are checked.
2. Green CI on Linux, Windows and macOS (fmt, clippy, tests, MSRV, file size, `cargo deny`).
3. Update `CHANGELOG.md` and the workspace version.
4. Build packages: `cargo deb`, `cargo generate-rpm`, AppImage, MSI (WiX), signed and
   notarized `.app` / `.dmg` (`cargo bundle`); publish SHA-256 checksums.
5. Verify a clean install on fresh Windows, macOS and Linux, then tag `vX.Y.Z[-rc.N]`.
