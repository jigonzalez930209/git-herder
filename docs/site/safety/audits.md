# Security audits

Git Herder treats repositories, plugin processes, AI prompts and external CLIs as untrusted boundaries:

- **Untrusted repositories** never execute hooks, filter drivers, `textconv`, `fsmonitor` or custom SSH/GPG commands until you explicitly trust them (see [Trusted repositories](./trust.md)).
- **Plugins** run in separate processes, stay off until consented, never run for untrusted repositories, and are gated by explicit permissions (see [Plugins](../guide/plugins.md)).
- **Every finding** from an audit is fixed and covered by automated tests before closing.

---

## 2026-12-03 — Security & Resource Leak Audit (`1.5.0-rc.0`)

Deep audit across `git-core`, `plugin-host`, `term-pty` and `app-desktop` (AI, forge, diagnostics, file opening and built-in `gix` reader). All findings below were resolved on `release/1.5.0`.

| ID | Severity | Area | Finding | Resolution |
|---|---|---|---|---|
| `AUD-2026-01` | Critical | Untrusted repos (`git-core`) | Case-insensitive deduplication in `overrides_for` could skip a second subsection differing only in case (e.g. `filter.a.clean` vs `filter.A.clean`); `gpg.ssh.defaultKeyCommand`, `uploadpack.packObjectsHook` and `submodule.*.update` were not neutralised; cache key missed linked worktrees and bare repositories. | Preserved subsection case when deduplicating config keys, added the three missing keys to `overrides_for`, and resolved `gitdir`/`commondir` for cache invalidation (`crates/git-core/src/repo/trust.rs`). |
| `AUD-2026-02` | High | Plugins (`plugin-host`, `app-desktop`) | `command/run` responses returning `ops` bypassed `Permission::WriteRepo` checks. | Stripped `ops` in `PluginHost::run_command` and gated `Done::Command` handling when `WriteRepo` is absent. |
| `AUD-2026-03` | High | Plugins (`plugin-host`) | Unbounded OS thread spawning per incoming JSON-RPC `"method"` line allowed a thread-bomb DoS. | Bounded concurrent host calls per plugin (`MAX_HOST_CALLS = 8`) with an RAII guard and JSON-RPC error on overflow (`crates/plugin-host/src/rpc.rs`). |
| `AUD-2026-04` | High | Plugins (`plugin-host`) | Plugin manifest fields (`name`, `version`, `description`, `command`, command `title`) were not checked for Unicode BiDi overrides or control characters shown in consent UI. | Validated length limits and rejected control/BiDi characters in `Manifest::validate()`. |
| `AUD-2026-05` | High | AI assistant (`app-desktop`) | `AiTask::ExplainConflict` sent raw `base`/`ours`/`theirs` contents without `.env` exclusion, secret scanning or `MAX_DIFF_CHARS` truncation. | Added `ai::conflict_text()` running `ops::secrets::scan` and enforcing `MAX_DIFF_CHARS`. |
| `AUD-2026-06` | High | AI transport (`app-desktop`) | `curl -K` config quoting did not reject `\r`/`\n`/`\0` (config directive injection), and `base_url` allowed non-HTTP(S) schemes. | Enforced `http://`/`https://` scheme and rejected `\r`, `\n` and `\0` in URL and headers before writing `curl.cfg`. |
| `AUD-2026-07` | High | Built-in `gix` reader (`git-core`) | `diff_untracked_impl` joined unvalidated paths; intermediate directory symlinks could escape the worktree; `worktree::read` did not reject non-regular files (FIFOs/devices) or oversized files. | Added `safe_worktree_path()` rejecting traversal and intermediate symlinks, required `meta.is_file()`, and capped worktree reads at 64 MiB. |
| `AUD-2026-08` | High | Built-in `gix` reader (`git-core`) | `status::submodule` and `diffs::flatten` had no recursion depth limit or cycle detection. | Added `MAX_SUBMODULE_DEPTH = 16` with canonical path cycle tracking and `MAX_TREE_DEPTH = 256`. |
| `AUD-2026-09` | High | Terminal quoting (`app-desktop`) | `ops::shell_quote` used PowerShell single-quoting on Windows even when `%COMSPEC%` is `cmd.exe`, and did not strip `\r`/`\n`. | Stripped `\r`/`\n`/`\0` and switched Windows quoting to `cmd.exe`-safe escaping. |
| `AUD-2026-10` | High | AI & Forge CLIs (`app-desktop`) | `ai::transport::ask` and `ForgeCli::run` waited for child exit before draining `stdout`/`stderr`, risking pipe-buffer deadlocks on large outputs. | Drained `stdout` and `stderr` concurrently on bounded (4 MiB) reader threads before waiting. |
| `AUD-2026-11` | Medium | Plugins (`plugin-host`) | Plugin subprocesses inherited all parent environment variables (API keys, tokens, `SSH_AUTH_SOCK`). | Scrubbed sensitive environment variables (`*_API_KEY`, `*_TOKEN`, `*_SECRET`, `AWS_*`, `GH_*`, `GITLAB_*`, `OPENAI_*`, `ANTHROPIC_*`, `SSH_AUTH_SOCK`) on spawn. |
| `AUD-2026-12` | Medium | Plugins (`plugin-host`, `app-desktop`) | `ui/open-url` allowed ASCII control characters and unthrottled browser launches; channels were unbounded; concurrent plugin startup had a spawn race, orphan grandchildren, missing `shutdown()` on app exit, unbounded caches, and stale trust on remove/relocate. | Rejected control chars in `clean_url`, bounded `ui`/`done` channels (`256`), throttled `OpenUrl` (1/s), serialized/re-checked plugin startup, used process groups, called `host.shutdown()` on exit, capped `PluginHost::cache` (`4096`), and cleaned trust/cache on remove/relocate. |
| `AUD-2026-13` | Medium | Git runner (`git-core`) | Cancel/timeout killed only the direct `git` PID (risking blocked pipe-reader threads on descendants), and `GitCommand::display()` logged embedded URL credentials verbatim. | Added `kill_tree()` (Unix process-group kill) and `scrub_url_creds()` in `crates/git-core/src/proc_util.rs`. |
| `AUD-2026-14` | Medium | Diagnostics (`app-desktop`) | `diagnostics::sanitize` did not split on `=`/`:` or match JWTs and common provider token prefixes (`sk-`, `ghp_`, `AKIA`). | Extended `scrub()` to split `=`/`:` key-value pairs and redact JWTs and prefixed tokens. |
| `AUD-2026-05b` | Medium | File opening (`app-desktop`) | `open::is_launchable` checked extensions before resolving symlinks, and `OpenInEditor`/`reveal` left unreaped child processes. | Checked `canonicalize()` target in `is_launchable` and reaped detached children via `spawn_detached()`. |
| `AUD-2026-15` | Medium | Integrated terminal (`term-pty`) | `Terminal::paste` did not strip `\x1b[201~` in bracketed paste; `Drop` waited for reader EOF before dropping `master`/`writer`; spawn errors leaked the child process. | Stripped bracketed-paste escape markers, dropped `writer`/`master` before joining `reader`, and killed/waited `child` on spawn failure. |
| `AUD-2026-16` | Medium | Built-in `gix` reader (`git-core`, `app-desktop`) | TOCTOU `.expect("exists")` panic in `worktree_changes` and unbounded `GixCache` map. | Handled `None` from `worktree::read` as deleted and capped `GixCache` at `MAX_OPEN = 16`. |
| `AUD-2026-17` | Low | Forge CLI (`app-desktop`) | `ForgeCli::create` passed `--head` and `--title` as separate arguments without branch validation. | Validated `branch` with `validate_branch_name` and used `--head=`/`--title=`/`--source-branch=` flags. |

---

## 2026-12-01 — Pre-1.0 Security Review (`1.0.0-rc.3`)

- Neutralised executable local/worktree Git configuration for untrusted repositories (`crates/git-core/tests/untrusted.rs`).
- Prevented launching repository executables or scripts via *Reveal* / *Open* (`crates/app-desktop/src/app/open.rs`, `tests/security.rs`).
- Secured single-instance local socket and refused unsafe Git remote transports (`ext::`, option injection).
