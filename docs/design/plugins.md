# Plugin API — design (1.3.0)

Status: **implemented in 1.4.0** (`crates/plugin-host`, user guide: `docs/site/guide/plugins.md`). Roadmap §8, "Plugin/extension API".
Open questions were settled as proposed below: plugins are enabled globally; nothing runs
for untrusted repositories; on Windows the command runs directly. Additions found while
building it: `decorate/commit-lines` (the `commit-line` kind), and the operations a
plugin may propose are a fixed list (see the guide).

## 1. Goals and non-goals

**Goals**

- Let users add **actions** to Git Herder (palette, commit / branch / file menus) that
  run their own scripts or tools with the repository context (selection, branch, paths).
- Let a plugin **decorate** what the app already shows: a badge on a graph row, a column
  value, a line in the commit view, a status-bar item.
- Let a plugin **react to events** (after commit, fetch, checkout, push) — notifications,
  checks, ticket links.
- Keep the app's guarantees: a plugin can never freeze the UI, never run without the
  user's consent, never bypass the operation journal (undo), never see a repository the
  user has not trusted.

**Non-goals (1.3.0)**

- Arbitrary custom UI (free-form panels drawn by the plugin). egui has no stable widget
  ABI and an immediate-mode callback from another process would cost a round trip per
  frame. Plugins describe content declaratively; the app draws it (§5).
- A marketplace or automatic downloads. Plugins are folders the user installs.
- Replacing the Git engine or the scheduler.

## 2. Options considered

| Option | For | Against |
|---|---|---|
| **A. External process, JSON-RPC over stdio** (LSP-style) | Any language; crash and hang isolation (kill the process); no ABI; same pattern as `gh` / `glab` / `tea` and the AI transport already in the app | Startup cost per plugin; data is copied |
| B. WebAssembly (wasmtime / extism) | Strong sandbox, capability-based; portable | +10–15 MB binary and a big dependency tree; plugin authors need a WASM toolchain; I/O (running tools, HTTP) needs host functions anyway |
| C. Native dynamic libraries (`cdylib`) | Fastest | No stable Rust ABI; a crash takes the app down; no sandbox; per-OS builds |
| D. Scripting embedded (Lua / Rhai) | Small, simple | A new language for users; still needs a host API; sandboxing an interpreter is its own project |

**Recommendation: A.** It matches what the app already does with forge CLIs and the AI
transport, keeps every plugin out of the UI process, and lets authors use a shell
script, Python or Node. B stays possible later behind the same protocol (a WASM runner
is just another plugin host).

## 3. Packaging and discovery

A plugin is a folder in `<config_dir>/plugins/<id>/` with a `plugin.toml`:

```toml
id = "jira-links"            # [a-z0-9-], unique
name = "Jira links"
version = "0.1.0"
api = 1                       # protocol version
command = ["python3", "main.py"]   # run in the plugin folder
# What the plugin may do; shown to the user before the first run.
permissions = ["read-repo", "notify"]

[[contributes.commands]]
id = "open-ticket"
title = "Open Jira ticket"
when = "commit"               # palette | commit | branch | file | repo

[[contributes.decorations]]
kind = "commit-badge"         # commit-badge | commit-line | status-item

[[contributes.events]]
on = ["after-commit", "after-fetch"]
```

Discovery runs at start-up and on *Settings → Plugins → Reload*. Invalid manifests are
listed with their error; they never stop the app.

## 4. Lifecycle and protocol

- **Start lazily**: a plugin process starts the first time one of its contributions is
  needed (command run, a decorated view opened, a subscribed event), not at app start.
- **Transport**: JSON-RPC 2.0, one message per line on stdin / stdout; stderr goes to the
  Git Output log under the plugin's name.
- **Handshake**: `initialize {api, app_version, language}` → `{capabilities}`.
- **Calls from the app** (requests, with timeouts):
  - `command/run {command, context}` → `{result?: Message, ops?: [GitOpRequest]}`
  - `decorate/commits {repo, oids[]}` → `{badges: {oid: [Badge]}}` — batched per visible
    page, cached per (repo, oid, plugin version).
  - `event {name, repo, detail}` — notification, no answer expected.
- **Calls from the plugin** (host API, each gated by a permission):
  - `repo/log`, `repo/show`, `repo/status`, `repo/refs` (`read-repo`) — answered by the
    app's own `git-core`, through the scheduler at P2, with the repository's trust
    policy applied.
  - `ui/notify`, `ui/open-url` (`notify`, `open-url`).
  - `ops/request {op}` (`write-repo`) — see §6.
- **Timeouts**: 2 s for decorations (late answers are dropped, the row shows nothing),
  30 s for commands (a progress toast with *Cancel*). Three timeouts in a row disable the
  plugin for the session with a banner.
- **Shutdown**: `shutdown` on app exit, then kill after 1 s. Child processes are owned by
  the app like terminal processes (same kill-on-exit path as `term-pty`).

`context` carries only what the contribution's `when` implies: the commit oid, branch
name or file path, the repository root — never the whole state.

## 5. UI contributions (declarative)

The app draws everything; plugins return data:

- **Commands**: palette entries and context-menu items, labelled with the plugin name.
- **Commit badge**: `{text ≤ 24 chars, tooltip, tone: info|ok|warn|error, url?}` drawn
  like the existing `#N ✔` PR badges.
- **Commit line**: a line of text (and optional link) in the Commit view, under the
  message — the same slot as the note added in 1.2.0.
- **Status item**: short text in the status bar with an optional command on click.
- **Message**: a command result is a toast, or a read-only text window (Markdown subset)
  for longer output.

Text from plugins is plain text (no markup that could imitate app UI), truncated, and
always shown next to the plugin's name.

## 6. Safety

- **Consent**: a plugin is off until the user enables it in *Settings → Plugins*, which
  shows its command line and permissions. Changing the manifest's command or
  permissions turns it off again until confirmed.
- **Trust**: plugins never run for repositories that are not trusted (same rule as hooks
  and the AI assistant). The host API applies the repository's untrusted policy anyway.
- **Writes go through the app**: a plugin cannot run Git itself through the host API;
  `ops/request` returns a `GitOp` the app shows for confirmation and runs through the
  normal path — journal, undo, branch policies, secret scan, *Simulate before you act*.
  (A plugin can still run any program as the user — it is a program the user installed;
  the permission list documents intent, it is not an OS sandbox. The settings page says
  so.)
- **Resources**: one process per plugin, scheduler slot P2, output capped (1 MB per
  message), and the per-plugin timeouts above.
- **Privacy**: no data leaves the app through the host API; what the plugin does with
  its own network access is its own, stated in the consent dialog.

## 7. Implementation plan

1. `crates/plugin-host`: manifest parsing and validation, process spawn / kill, JSON-RPC
   framing, timeouts; tested with a fake plugin (a small Rust test binary).
2. App: *Settings → Plugins* (list, enable, permissions, errors, reload); commands in the
   palette and context menus; command results as toasts.
3. Decorations: commit badges (batched per page, cached) and the commit-view line.
4. Events after operations (`op_done`) and `ops/request` through the confirmation path.
5. Docs: `docs/site/guide/plugins.md` with a Python and a shell example; two sample
   plugins in `examples/plugins/` (ticket links from commit messages; "copy as patch").

Each step ships behind *Settings → Plugins* and is usable on its own; 1–2 make
`1.3.0-rc.1`.

## 8. Open questions

1. Per-repository enablement, or global only? (Proposal: global, with a per-repository
   off switch in the repository's settings.)
2. Should decorations be allowed for untrusted repositories if the plugin only has
   `read-repo`? (Proposal: no, keep one rule.)
3. Windows: run `command` directly or through the shell? (Proposal: directly; authors
   write `["python", "main.py"]` or ship an `.exe`.)
