# Workspace time machine

The **Workspace time machine** section of the [dashboard](dashboard.md) treats your
repositories as one system.

## Dependencies

**Read manifests** finds which repository depends on which, from `Cargo.toml`,
`package.json`, `go.mod`, `pyproject.toml`, `.gitmodules` and docker compose files
(package names, path dependencies, git URLs, build contexts). Hover a line to see every
repository a change would ripple to.

## Snapshots

**Take snapshot…** records, under a name, the branch and commit of every repository
(and whether it had uncommitted changes).

- **Restore** brings every repository back: its uncommitted work is **stashed first**,
  then its branch is checked out — or, if the branch moved on since, the recorded
  commit (detached), so nothing is lost.
- **Compare with now** / **with the next** lists the repositories that changed and by
  how many commits.

## Time machine

Drag **days ago** to see which commit each repository was at on that date.

## Change sets

A change set is one piece of work across several repositories: a name, a branch, a
commit message and the repositories. Its buttons run each step in every repository:
**Create branch**, **Commit all** (the message gets a `Change-Set: <name>` trailer;
the [secret scan](../safety/secrets.md) stops a repository with possible secrets),
**Push** (sets the upstream) and **Open pull requests**. Below it, each repository's
status: on the branch or not, uncommitted changes, commits to push, its pull request.

If a step fails in one repository the others go on; the result lists which failed and
why — fix it and press the step again.

## Release train

Pick repositories and a tag, press **Plan**: they are put in **dependency order** (what
others depend on comes first) with each one's changes since its last tag. **Create
*tag* in each** creates the annotated tags in that order.

## Undo as one step

After a restore, a change-set step or a release, **Undo as one step** undoes what it did
in every repository (through each repository's [operations journal](../safety/undo.md)).
