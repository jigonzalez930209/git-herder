# Tools: interactive rebase and bisect

## Interactive rebase planner

Rewrite a series of commits — reorder, squash, reword or drop them — with a visual
plan instead of editing a text file.

1. Right-click the commit **before** the first one you want to change →
   **Interactive rebase from here…**.
2. The **Tools** view shows *Interactive rebase onto a1b2c3* with one row per commit,
   oldest first.
3. For each commit choose an action and use **Move up / Move down** to reorder.
4. **Start rebase**.

| Action | Effect |
|---|---|
| **Keep** (`pick`) | Keep the commit as is. |
| **New message** (`reword`) | Keep the changes and write a new message in the row. |
| **Edit** (`edit`) | Stop after this commit so you can amend it. |
| **Squash** (`squash`) | Merge into the previous commit, combining the messages. |
| **Fixup (drop message)** (`fixup`) | Merge into the previous commit, discarding this message. |
| **Drop** (`drop`) | Remove the commit. |

If the rebase stops (conflict, *edit*), a banner offers **Continue / Skip / Abort**.
The branch's previous tip is recorded, so the whole rebase can be undone from
**Operations / Undo**.

### Example: clean up before opening a pull request

```text
pick   a1b2c3  feat: add export
fixup  d4e5f6  fix typo
fixup  789abc  oops, forgot a file
reword 0fedcb  wip
```

Result: two clean commits, the second with a proper message.

Equivalent Git: `git rebase -i a1b2c3`.

## Range diff: what changed in a rebased series

**Range diff** (`git range-diff`) compares two versions of the same series of commits —
typically your branch before and after a rebase, or your branch against its upstream
after you rewrote it. **Branch vs upstream** fills both ranges in one click.

<GitGraph caption="feature before the rebase (faded, as origin/feature) and after it" :commits="[
  { id: 'n2', parents: ['n1'], msg: 'feat: export to CSV', refs: ['feature'], head: true, mark: '≠ changed' },
  { id: 'n1', parents: ['b'], msg: 'feat: export button', mark: '= same' },
  { id: 'o2', parents: ['o1'], msg: 'feat: export to CSV', remotes: ['origin/feature'], dim: true },
  { id: 'b', parents: ['a'], msg: 'fix: login timeout', refs: ['main'] },
  { id: 'o1', parents: ['a'], msg: 'feat: export button', dim: true },
  { id: 'a', parents: [], msg: 'release 1.4' },
]" />

Each pair is marked **same**, **changed**, **added** or **removed**. A changed pair
unfolds to the diff of its two patches, so you see exactly what the rebase (or your
fix-up) changed in each commit. Equivalent Git:
`git range-diff origin/feature...feature`.

## Bisect assistant

Find the commit that introduced a bug by binary search: Git checks out a commit halfway
between a *good* and a *bad* one, you say whether the bug is there, and it halves the
range again until the culprit is found. With 1 000 commits it takes about 10 steps.

1. Open **Tools → Bisect assistant**.
2. Set **Bad:** a commit where the bug exists (often `HEAD`), and **Good:** one where it
   did not. You can select a commit in the graph and use **Selected commit is bad /
   good**.
3. **Start bisect**. Git checks out a commit in the middle.
4. Test it, then press **Good**, **Bad** or **Skip** (can't test this one).
5. Repeat until Git names the first bad commit.
6. **Reset** (or **End bisect** in the banner) returns you to where you started.

While bisecting, the current *good*/*bad* marks are listed and the graph shows the
checked-out commit.

Equivalent Git: `git bisect start; git bisect bad HEAD; git bisect good v1.2.0; …`.

## Repository config that can run programs

Lists the settings in this repository's own configuration that can execute programs
(filter drivers, `core.fsmonitor`, `textconv`, hooks, `core.sshCommand`…) and whether
they are currently active. See [Trusted repositories](../safety/trust.md).

## Reflog: recover lost commits

**Reflog** lists where `HEAD` has been (newest first): commits, resets, checkouts,
rebases. An entry marked **lost** is a commit that no branch, tag or remote reaches any
more — typically what a `reset --hard`, a rebase or a deleted branch left behind. Git
keeps it only until the reflog expires (90 days by default).

For any entry: **Create branch here…** keeps it for good, **Checkout (detached)** looks
at it, **Browse files** shows its files.

**Example:** you ran *Reset → Hard* one commit too far. Open *Tools → Reflog → Load
reflog*, find the commit marked **lost** and press **Create branch here…**.

## Hooks

**Hooks** lists the repository's Git hooks (from `core.hooksPath` or `.git/hooks`;
`*.sample` files are not listed). Untick one to disable it — it is renamed to
`<name>.disabled`, never deleted — and tick it to enable it again. **Run** runs a hook in
the integrated console. When the repository uses the
[pre-commit](https://pre-commit.com) framework, **Run on all files** runs
`pre-commit run --all-files`.

Git Herder never runs the hooks of an [untrusted repository](../safety/trust.md); the
section offers to trust it.
