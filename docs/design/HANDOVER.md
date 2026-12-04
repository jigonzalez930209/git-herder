# Handover — 2026-12-03

Where work stopped, for whoever picks it up on another machine.

## State

- **Branch:** `release/1.5.0` (version `1.5.0-rc.0`, branched from `release/1.4.0` after Step 5 of read-only mode).
- **Previous line (`release/1.4.0`):** PR #7 (`1.4.0: read-only mode without Git (steps 3–5)`) is open into `main`; `v1.4.0-rc.1` was released on `main`.
- `main` is frozen: features go on release branches; tags only on `main`, and only when the owner asks.

## Completed on `release/1.5.0`

Security & resource-leak audit (`docs/site/safety/audits.md`, `AUD-2026-01` .. `AUD-2026-18`), all verified green:

| Commit | What |
|---|---|
| `7314026` | Start `1.5.0-rc.0` line (`Cargo.toml`, `Cargo.lock`) |
| `b22c3aa` | `git-core`: untrusted config case-sensitive subsection dedup + extra keys + worktree/bare cache (`trust.rs`); `gixr` path traversal/symlink/FIFO/64 MiB guards (`worktree.rs`), submodule/tree depth limits & TOCTOU fix (`status.rs`, `diffs.rs`); process-group kill & URL credential scrubbing (`proc_util.rs`, `runner.rs`) |
| `89a9f58` | `plugin-host` & app plugins: `WriteRepo` check on `command/run` `ops`, bounded RPC concurrency (`8`), BiDi/control char validation in manifests & `clean_url`, sensitive env var scrubbing, process groups, bounded channels/caches, `OpenUrl` throttling, `App::shutdown()` hook, trust/cache cleanup on remove/relocate |
| `984dd90` | AI/Forge/Diagnostics/PTY/Open: `ExplainConflict` secret scan & truncation, `curl -K` newline/scheme checks, concurrent pipe draining in AI & Forge, diagnostics `=`/`:`/JWT/token redaction, `is_launchable` symlink resolution & detached child reaping, `shell_quote` newline & Windows `cmd.exe` quoting, `term-pty` bracketed paste & `Drop` ordering, `GixCache` cap (`16`) |
| `400b716`, `732767c` | `docs/site/safety/audits.md`, VitePress sidebar link, `CHANGELOG.md` `[1.5.0-rc.0]` entry |

## Next up

- **UI/UX Redesign (`docs/design/ui-redesign.md`):** start with **Wave 1 — Quick Wins & Bug Fixes** (active-tab stripe bug in `chrome.rs:276-283`, remove duplicate sequencer banner in `changes.rs` and duplicate bulk modal in `dialogs/mod.rs`, smart default `InspectorTab`, surface `RepoSettings`, auto-load `Radar`/`Reflog`/`Hooks`, active Saved View chip), then Waves 2–4.
- **Cross-platform CI check:** open a PR or push `release/1.5.0` to validate Windows (`cmd.exe` quoting, `spawn_detached`) and macOS builds in GitHub Actions.

## Rules kept so far

- `unsafe_code = "deny"` workspace-wide.
- Rust files ≤ 500 lines (`scripts/check-file-size.sh`); clippy `-D warnings`; `cargo deny check`; `cargo fmt`.
- No PNG comparisons in tests; e2e + layout probes (`egui_kittest`).
- Every gix read equals Git byte for byte, or answers `NeedsGit` — never different.

## Checks before a commit

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
bash scripts/check-file-size.sh
cargo deny check
cargo test --workspace --all-features
cargo test -p git-core --no-default-features
npm --prefix docs/site run build
# long randomized runs (release):
GIX_DIFF_ROUNDS=25 cargo test --release -p git-core --features gix \
  --test gix_diffs --test gix_equivalence --test gix_status
GIX_HUNK_ROUNDS=10 cargo test --release -p git-core --features gix --lib patch_tests
```
