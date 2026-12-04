# Fetch, pull and push

## The sync buttons

The graph toolbar has four sync buttons next to **Refresh**, plus a **⋯** (*More actions*) overflow menu:

| Button | What it does | Equivalent Git |
|---|---|---|
| ☁↓ **Fetch** | Downloads new commits and branches from every remote, and prunes deleted remote branches. Does not change your files. | `git fetch --all --prune` |
| ⟳ **Fetch all & update all branches** | Fetches all remotes and fast-forwards every local branch that tracks an upstream (asks for confirmation first). | `git fetch --all --prune` + fast-forward local branches |
| ⤓ **Pull** | Brings the upstream's new commits into the current branch, using your pull strategy. | `git pull` (see strategies) |
| ⤒ **Push** | Uploads the current branch's commits. If the branch has no upstream yet, the icon becomes a cloud and the button **publishes** the branch. | `git push` / `git push --set-upstream origin <branch>` |

![Pull and push badges on a diverged branch](/images/state-diverged.png)

### Count badges

The buttons carry small badges so you know what is waiting without opening anything:

| Badge | Meaning |
|---|---|
| **Blue, solid** on Pull | Commits on the upstream of the **current branch** that you have not pulled. |
| **Green, solid** on Push | Commits on the **current branch** that are not on its upstream. |
| **Grey, outlined** | The current branch is up to date, but **other local branches** have commits to pull (or push). |

Hover a button for the detail, for example:

```text
Pull: 3 new commits on main
Other branches with commits to pull:
  release/1.4: 2
  feature/login: 5
```

Badges are counted against what Git knows about the remotes, which is why Git Herder
fetches automatically (below).

## Pull strategies

| Strategy | Behaviour | Equivalent Git |
|---|---|---|
| **Git config** (default) | Whatever `pull.rebase` / `pull.ff` say in your Git configuration. | `git pull` |
| **Fast-forward only** | Only moves your branch forward; refuses if you have diverged. Safest. | `git pull --ff-only` |
| **Merge** | Creates a merge commit when the branches diverged. | `git pull --no-rebase` |
| **Rebase** | Replays your local commits on top of the upstream. | `git pull --rebase` |

Set the default in **Settings → Git → Default pull strategy**. For a one-off pull
with another strategy use the **⋯** menu on the graph sync toolbar (**Pull (Fast-forward
only)**, **Pull (Merge)**, **Pull (Rebase)**).

## More push options

In the **⋯** (*More actions*) menu on the graph sync toolbar:

| Item | What it does | Equivalent Git |
|---|---|---|
| **Force push (with lease)** | Overwrites the remote branch, but only if nobody pushed since your last fetch. Asks for confirmation. | `git push --force-with-lease` |
| **Push tags** | Pushes all tags. | `git push --tags` |

Plain `--force` is never used. Pushes to **protected branches** (default: `main`,
`master`, `release/*`) ask for confirmation. See
[Confirmations](../safety/confirmations.md).

## Automatic fetch

| Setting | Default | What it does |
|---|---|---|
| **Fetch on start-up** | On | A few seconds after the app opens, every repository is fetched once in the background, so the badges and the sidebar are current. |
| **Automatic fetch** | Off | Fetches every repository periodically. |
| **Fetch interval** | 30 min | How often, between 5 and 1440 minutes. |

Automatic fetches run one at a time at low priority through the [Git queue](../app/queue.md),
so they never slow down what you are doing, and they are **silent**: no notification per
repository.

## Fetch and pull everything

- **Fetch all** (`Ctrl+Shift+F`, *Repository → Fetch all*).
- **Pull all (fast-forward)** (*Repository → Pull all*): updates every repository that
  can fast-forward and skips the rest.

See [Workspace dashboard](../workspace/dashboard.md#bulk-actions).

## Progress, cancel and errors

Fetch, pull, push and clone show live progress (`Receiving objects 45%`) in a banner with
**Cancel**. When something fails, the message is translated into a clear reason:

| Message | Meaning | What to do |
|---|---|---|
| *authentication required* | The remote needs a password, passphrase or 2FA. | **Run in terminal** and answer there. See [Authentication](../safety/authentication.md). |
| *rejected, pull first* | The remote has commits you don't have (non-fast-forward). | Pull, then push. |
| *the remote changed since your last fetch* | A force-with-lease was refused because someone pushed. | Fetch, review, try again. |
| *another Git process holds the lock* | `index.lock` exists. | Wait, or remove the stale lock if no Git is running. |
| *a hook rejected the operation* | A `pre-push` hook failed. | Read the output in **Git Output**. |
