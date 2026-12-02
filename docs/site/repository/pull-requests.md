# Pull requests and CI

The **Pull requests** view (activity bar, between *Branches* and *Stashes*) shows the
open pull / merge requests of the repository and their CI, using the forge's own
command-line tool with **your existing login** — Git Herder stores no token:

| Remote on | Tool | Log in once with |
|---|---|---|
| GitHub | [`gh`](https://cli.github.com) | `gh auth login` |
| GitLab | [`glab`](https://gitlab.com/gitlab-org/cli) | `glab auth login` |
| Gitea / Forgejo / Codeberg | [`tea`](https://gitea.com/gitea/tea) | `tea login add` |

The forge is chosen from the `origin` remote's host. The tools run Git inside the
repository, which could run its hooks, so only [trusted repositories](../safety/trust.md)
are asked; the view offers **Trust this repository** otherwise.

## What you see

- Each open pull request: number, title, source branch, state (*open*, *draft*), CI
  (**✔ passed**, **✖ failed**, **… running**) and review decision.
- **Checkout** fetches and checks out the pull request (`gh pr checkout N`).
- **Open in browser**.
- **Create pull request for *branch*…** when the current branch has none: give it a
  title (the branch must be pushed).

In the [commit graph](graph.md), a branch with a pull request gets a **`#12 ✔`** badge
(coloured by its CI) and a commit with a CI run shows **`CI ✔`** / **`CI ✖`**.

Pull requests are read when the repository's tab opens and on **Refresh**.
