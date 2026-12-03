# Handover — 2026-12-03

Where work stopped, for whoever picks it up on another machine.

## State

- Branch: `release/1.4.0`. Steps 1–5 done and verified (`fe4907d`, `5cc5393`, `cf23854`).
- Released: `v1.4.0-rc.1` (tag on `main`, release workflow green, packages published).
- `main` is frozen: features go on release branches; tags only on `main`, and only
  when the owner asks.
- No PR open for 1.4.0 yet — open it only when asked.

## Read-only mode (gix) — `docs/design/gix-readonly.md`

`GixRepo` (`crates/git-core/src/gixr/`, cargo feature `gix`) answers every
`RepoRead` question exactly as the Git CLI reader does, or `GitError::NeedsGit`.

| Step | What | Commit |
|---|---|---|
| 1 | equivalence harness, `RepoRead` trait | 42ab69e |
| 2 | history, refs, branches, tags, stashes, remotes | 7ed57fa |
| 3 | diffs: commit, staged, work tree, untracked (incl. `-w`) | bfa09e9 |
| 4 | status; submodules in work tree diffs | b965b5c |
| 5 | app integration: reader selection, banner, status bar, disabled controls, Needs Git in views, setting, docs, e2e | fe4907d, 5cc5393, cf23854 |

Step 5 notes:
- `engine/reader.rs` picks the reader: CLI with Git, `GixRepo` without it (or with
  `GIT_HERDER_READ_ONLY=1`); setting `builtin_reader` turns it off (read at startup).
- `Cmd::needs_git()` is the single list of commands refused without Git (`App::handle`);
  `ui/read_only.rs` draws those controls disabled.
- The built-in reader's open repositories are dropped when a repository is removed or
  relocated; an open failure is reported once per view until the repository opens.

## Rules kept so far

- Every gix read equals Git byte for byte, or answers `NeedsGit` — never different.
- Rust files ≤ 500 lines (`scripts/check-file-size.sh`); clippy `-D warnings`;
  `cargo deny check`; `cargo fmt`.
- No PNG comparisons in tests; e2e + layout probes.
- Commits end with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Checks before a commit

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
bash scripts/check-file-size.sh
cargo deny check
cargo test --workspace --all-features
# long randomized runs (release):
GIX_DIFF_ROUNDS=25 cargo test --release -p git-core --features gix \
  --test gix_diffs --test gix_equivalence --test gix_status
GIX_HUNK_ROUNDS=10 cargo test --release -p git-core --features gix --lib patch_tests
```

Git sources used as reference (diff.c, diffcore-rename.c, xdiff/, wt-status.c,
diff-lib.c, submodule.c) are Git v2.56.1 from github.com/git/git.
