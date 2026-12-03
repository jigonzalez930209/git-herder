# Plugins

Plugins add **commands**, **badges** and **reactions** to Git Herder: open the ticket
named in a commit message, show a commit as a patch, post to chat after a push. A plugin
is a small program in its own folder, written in any language; Git Herder starts it
when one of its features is first needed and talks to it over its standard input and
output.

## Installing and turning on a plugin

1. **File → Plugins…** (or `Ctrl+Shift+P` → *Plugins…*) and **Open folder**.
2. Copy the plugin's folder there — the folder holds a `plugin.toml` and the program.
3. Press **Reload**. The plugin is listed with **what it runs** and **its permissions**.
4. Tick it to turn it on.

A plugin is **off until you tick it**. If an update changes its command or its
permissions, it is turned off again and marked *changed* until you review it and tick
it again.

::: warning A plugin is a program you installed
It runs as you, like any program. Its permissions say what it may ask *Git Herder* for;
they are not a sandbox. Install plugins you trust, as you would any tool.
:::

Two examples ship in the repository, under
[`examples/plugins`](https://github.com/jigonzalez930209/git-herder/tree/main/examples/plugins)
(both need Python 3):

| Plugin | What it does |
|---|---|
| **Ticket links** | A badge for every ticket id (`PROJ-123`) in a commit message, linked to your tracker (set `TICKET_URL`, e.g. `https://example.atlassian.net/browse/{id}`), and *Open ticket* in the commit menu. |
| **Copy as patch** | *Show as patch* in the commit menu: the commit as `git format-patch` output in a window you can copy from. |

## What plugins can add

| Where | What you see |
|---|---|
| **Command palette** | `> Plugin name: Command` entries for the active repository. |
| **Commit menu** (right-click a commit in the graph) | **Plugins ▸** with the plugin's commit and branch commands. |
| **Changed files** (right-click a file) | **Plugins ▸** with file commands. |
| **Repository menu** (right-click a repository in the sidebar) | **Plugins ▸** with repository commands. |
| **Graph** | A badge with a puzzle icon next to a commit's branches and tags. |
| **Commit view** | A line under the message, after the commit's note, starting with the plugin's name. |

A command's answer appears as a notification, or in a window for longer text. A plugin
can also **propose an operation** (fetch, checkout, create a branch or tag, add a note,
cherry-pick, revert): you see it in a dialog first, and when you continue it runs like
any other operation — protected branches, *Simulate before you act*, the journal and
**Undo** all apply.

## Safety rules

- **Off until you turn it on**, and again after its command or permissions change.
- **Never for untrusted repositories**: no command, badge or event reaches a plugin for
  a repository you have not [trusted](../safety/trust.md).
- **Permissions** gate every request a plugin makes to Git Herder:

  | Permission | Allows |
  |---|---|
  | `read-repo` | Reading history, a commit, the status and the refs. |
  | `write-repo` | Proposing an operation (you confirm it). |
  | `notify` | Showing a notification. |
  | `open-url` | Opening an `http(s)` link in your browser. |

- **Plain text only**: what a plugin shows is stripped of control characters, cut to
  length (badges: 24 characters) and always labelled with the plugin's name. Links must
  be `http(s)`.
- **Never freezes the app**: plugins run in their own processes. Badges not ready within
  2 seconds are skipped; commands wait up to 30 seconds. After **three timeouts in a
  row** a plugin is suspended for the session (shown in *Plugins*; tick it again to
  retry). A plugin that crashes is restarted the next time it is needed.
- Its error output is shown under **Plugin output** in the *Plugins* window.

## Writing a plugin

A plugin is a folder `<config>/plugins/<id>/` with a `plugin.toml`:

```toml
id = "jira-links"              # lowercase letters, digits and '-'; unique
name = "Jira links"
version = "0.1.0"
api = 1                        # protocol version
description = "Badges for Jira tickets."
command = ["python3", "main.py"]   # run in the plugin's folder
permissions = ["read-repo", "open-url"]

[[contributes.commands]]
id = "open-ticket"
title = "Open Jira ticket"
when = "commit"                # palette | commit | branch | file | repo

[[contributes.decorations]]
kind = "commit-badge"          # commit-badge | commit-line

[[contributes.events]]
on = ["after-commit", "after-fetch"]
```

On Windows the command runs directly, not through a shell: write
`["python", "main.py"]` or ship an `.exe`.

### Protocol

JSON-RPC 2.0, **one JSON message per line** on standard input (from Git Herder) and
standard output (to Git Herder). Standard error goes to the plugin output log. Messages
over 1 MiB are dropped.

**Git Herder → plugin**

| Method | Params | Answer |
|---|---|---|
| `initialize` | `{api, app_version, language}` | `{capabilities: {}}` (within 5 s) |
| `command/run` | `{command, context}` | `{result?: {text, long?}, ops?: [Op]}` |
| `decorate/commits` | `{repo, oids: [..]}` | `{badges: {oid: [Badge]}}` |
| `decorate/commit-lines` | `{repo, oids: [..]}` | `{badges: {oid: [Badge]}}` |
| `event` (notification) | `{name, repo, detail}` | — |
| `shutdown`, then `exit` | — | `null` |

`context` holds only what the command's `when` implies: `repo` (the repository's
folder) and, as relevant, `commit`, `branch` or `path`.

A **Badge** is `{text, tooltip?, tone?: "info"|"ok"|"warn"|"error", url?}`; up to three
per commit and plugin. Badges are cached per repository and commit until its history
changes (commit, fetch, pull, merge).

Events: `after-commit`, `after-fetch`, `after-checkout`, `after-push`, `after-pull`,
`after-merge`; `detail.label` names the operation.

**Plugin → Git Herder** (requests; each needs its permission)

| Method | Params | Answer |
|---|---|---|
| `repo/log` | `{repo, max?, rev?}` | `{commits: [{oid, parents, author, email, time, summary}]}` |
| `repo/show` | `{repo, oid}` | The commit's details (message, author, committer, parents, branches). |
| `repo/status` | `{repo}` | Branch, upstream, ahead/behind and changed files. |
| `repo/refs` | `{repo}` | `{branches, tags}` |
| `ui/notify` | `{text}` | `null` |
| `ui/open-url` | `{url}` | `null` |
| `ops/request` | `{repo, op}` | `{proposed: true}` — the user decides. |

An **Op** is `{kind, ...}`:

| `kind` | Fields |
|---|---|
| `fetch` | `remote?`, `prune?` |
| `checkout` | `target` |
| `create-branch` | `name`, `start?`, `checkout?` |
| `create-tag` | `name`, `rev?` (default `HEAD`), `message?` |
| `set-note` | `rev`, `text` |
| `cherry-pick`, `revert` | `rev` |

A request for a method the plugin has no permission for is answered with error
`-32001`; an unknown method with `-32601`.

### A minimal plugin (Python)

```python
import json, sys

def send(m):
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()

for line in sys.stdin:
    msg = json.loads(line)
    method, mid, p = msg.get("method"), msg.get("id"), msg.get("params") or {}
    if method == "exit":
        break
    if mid is None:
        continue
    if method == "initialize":
        result = {"capabilities": {}}
    elif method == "command/run":
        result = {"result": {"text": "Hello from " + p["context"]["commit"][:7]}}
    elif method == "decorate/commits":
        result = {"badges": {o: [{"text": "hi", "tone": "ok"}] for o in p["oids"]}}
    else:
        result = None
    send({"jsonrpc": "2.0", "id": mid, "result": result})
```

The full design, with the reasons behind each rule, is in
[`docs/design/plugins.md`](https://github.com/jigonzalez930209/git-herder/blob/main/docs/design/plugins.md).
