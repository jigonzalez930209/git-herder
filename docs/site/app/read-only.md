# Read-only mode (without Git)

Git Herder runs your own `git` for everything. When Git is not installed (or is older
than 2.36), it no longer stays empty: it opens your repositories in **read-only mode**
and reads them with a built-in reader.

## What you can do

- Browse the commit graph, with branches, tags and remote branches on the commits.
- See the branches, tags, stashes and remotes of each repository.
- Open a commit and its diff.
- See the working tree's changes — staged, unstaged and untracked files — and their diffs.

The built-in reader shows **exactly** what Git shows. Where it cannot be sure to match
Git byte for byte, it does not guess: that view shows *Needs Git — install it to make
changes* instead.

## What needs Git

Every change to a repository: commit, stage, checkout, fetch, pull, push, merge, rebase,
stash, tags, notes… Trying one shows *Needs Git — install it to make changes* and nothing
runs. Some views built on Git commands also stay empty: comparing two commits, blame,
file history, the conflict radar, range diff, bisect, hooks, LFS, maintenance and disk
metrics.

## How you know

- A banner at the top: *Git was not found: read-only mode*.
- The status bar shows **Read-only (no Git)**.

Install Git 2.36+ (see [Installation](../getting-started/installation.md)) and restart
the app to go back to the full app.

## Trying it with Git installed

Start the app with the environment variable `GIT_HERDER_READ_ONLY=1` to force read-only
mode even if Git is installed:

```sh
GIT_HERDER_READ_ONLY=1 git-herder
```

The built-in reader never runs a program: no hooks, no filter drivers, no `textconv`,
no credential helpers. It only reads the repository's files.
