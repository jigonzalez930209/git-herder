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
| `app-desktop/tests/screenshots.rs` (ignored) | Renders the workbench to PNG for visual review: `GH_SHOTS=/tmp/shots cargo test -p git-herder --test screenshots -- --ignored`. |
| Benches | `cargo bench -p git-graph` (layout), `cargo bench -p git-herder --bench ui` (frame time). |

## Icons

`packaging/icons/generate.py` (Pillow) generates every icon from one geometry: SVGs,
PNGs 16–1024 px (a simplified mark at ≤ 32 px), `.ico` and `.icns`. Re-run it after
changing the design and commit the outputs.

## Release process

Nothing is pushed, tagged or published before `1.0.0-rc.1` gates in `ROADMAP.md` pass.

1. All checklist items and gates of the target version are checked.
2. Green CI on Linux, Windows and macOS (fmt, clippy, tests, MSRV, file size, `cargo deny`).
3. Update `CHANGELOG.md` and the workspace version.
4. Build packages: `cargo deb`, `cargo generate-rpm`, AppImage, MSI (WiX), signed and
   notarized `.app` / `.dmg` (`cargo bundle`); publish SHA-256 checksums.
5. Verify a clean install on fresh Windows, macOS and Linux, then tag `vX.Y.Z[-rc.N]`.
