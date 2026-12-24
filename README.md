# Git Herder

Native, multi-repository Git manager written in Rust. One window holds all your local
repositories: a sidebar listing every repository with its status, one tab per
repository (commit graph, metrics and inspector), and an integrated terminal.

![Git Herder: commit graph, metrics and activity bar](docs/site/public/images/screen-repo-graph.png)

## Highlights

- **Many repositories, one window.** You can group repositories, give each one a colour and
  mark favourites. The sidebar shows how many commits are waiting to be pushed or pulled,
  how many files changed, and whether an operation is in progress.
- **Commit graph** with branch lanes, ref badges, search, filters, and a full context menu:
  checkout, branch, tag, merge, rebase, cherry-pick, revert, reset and compare.
- **Fetch, pull and push** from the graph toolbar, with badges for the commits to pull or
  push on the current branch and on other branches. Repositories are fetched in the
  background when the app starts, and again on an interval if you turn that on.
- **Changes and commits:** stage files, hunks or single lines, then commit. The commit box
  warns about large files, likely secrets and conflict markers, and shows signing status.
  The diff viewer offers unified and side-by-side layouts, word-level highlights and
  before/after image previews.
- **Sequential Git queue:** every Git command goes through one prioritized queue.
  Opening dozens of repositories never starts a burst of `git` processes.
- **Never lose work:** destructive actions ask for confirmation and are recorded in an
  undo journal backed by backup refs, file backups and safety stashes.
- **Your Git setup is respected:** `~/.gitconfig`, SSH agent, credential helpers and
  GPG/SSH signing keys all work unchanged. Repositories are untrusted until you trust
  them: until then, their own configuration cannot run programs (filters,
  `core.fsmonitor`, hooks).
- **Private by default:** no telemetry. The only network traffic is the Git operations
  you trigger and the check for a newer version (it can be turned off).
- Integrated terminal (PTY), metrics and repository health checks, light, dark and
  high-contrast themes, and English and Spanish.

## Install

Download a package from the [releases page](https://github.com/jigonzalez930209/git-herder/releases).

| Platform | Packages |
|---|---|
| Linux (x86_64) | `.deb`, `.rpm`, `.AppImage`, `.tar.gz` |
| Windows (x86_64) | `.msi` installer, standalone `.exe` |
| macOS (Apple Silicon + Intel) | `.dmg`, portable `.tar.gz` |

Requires **Git 2.36 or newer** on `PATH`.

```
git-herder [PATH]     open (or focus) the window and add / activate PATH
git-herder --version
```

**Documentation:** <https://jigonzalez930209.github.io/git-herder/> — every feature,
with examples and the equivalent Git commands: installation, the graph, staging,
syncing, undo, trusted repositories, settings, shortcuts and the changelog.

## Building from source

Requires the Rust toolchain pinned in `rust-toolchain.toml` (MSRV 1.95).

```
cargo run --release -p git-herder
cargo test --workspace
```

The architecture, the project rules and the test suites (including the end-to-end layout tests
on Linux, Windows and macOS) are described in [CONTRIBUTING.md](CONTRIBUTING.md).
Release signing is described in [docs/signing.md](docs/signing.md).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution you submit for
inclusion in the work, as defined in the Apache-2.0 license, is dual licensed as above,
without any additional terms or conditions.
