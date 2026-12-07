# Trusted repositories

## The risk

A repository's own configuration (`.git/config` and any file it includes) can make
ordinary Git commands **run programs**:

| Setting | Runs on |
|---|---|
| filter drivers (`filter.<name>.clean/smudge/process`) | `status`, `add`, `checkout` |
| `core.fsmonitor` | `status` |
| `diff.<driver>.textconv` | `diff`, `blame` |
| hooks (`.git/hooks/*`, `core.hooksPath`) | `commit`, `merge`, `push`… |
| `core.sshCommand`, `remote.<name>.vcs` | `fetch`, `pull`, `push` |
| `commit.template` | `commit` (reads local files into the message box) |

A repository you download as an archive or copy from someone else brings that
configuration with it. A Git GUI refreshes status automatically, so simply *opening* such
a repository could run its programs.

## What Git Herder does

Until you trust a repository, **every Git command runs with those settings turned off
and hooks disabled**. Your own global configuration — credential helpers, Git LFS,
signing — is not affected.

When a repository defines such settings, a banner names them:

> *This repository's own config runs programs (filter.lfs, core.fsmonitor). They stay off
> until you trust it.*

Press **Trust repository** to turn them back on for that repository only. **Tools →
Repository config that can run programs** lists them at any time.

Trust only repositories whose configuration you know — typically ones you cloned
yourself.

## What is not affected

- Repositories without such settings work normally; there is nothing to trust.
- The [integrated terminal](../app/console.md) is your own shell: commands you type there
  use the repository's configuration as Git normally would. App-triggered **Run in
  terminal** actions are blocked on untrusted repositories (except the `safe.directory`
  trust fix).
- Relocating a missing repository resets its trust and AI consent so a new directory is
  never implicitly trusted.

## `safe.directory` is different

Git itself refuses repositories **owned by another user** (`safe.directory`). That is a
separate check; see [the sidebar](../workspace/sidebar.md#repositories-owned-by-another-user).
