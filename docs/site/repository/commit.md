# Writing a commit

The commit box sits in the [Changes](changes.md) view, under the file lists.

## The message

Write the **subject** on the first line, a blank line, then the **body**:

```text
fix(sync): keep badges after a failed fetch

The badge counts were cleared when a fetch failed, so the sidebar showed
the repository as up to date. Keep the last known counts instead.
```

The counter under the box (`32/50`) tracks the subject length. A subject over 50
characters or body lines over 72 characters are flagged, following the common Git
convention, so the history stays readable in `git log --oneline` and in e-mail patches.

Press **Commit** or `Ctrl+Enter` (`⌘+Enter` on macOS) inside the message.

### What the commit button does

| Situation | Button | What it commits |
|---|---|---|
| Some files staged | **Commit N files** | Only what is staged. |
| Nothing staged | **Commit all N changes** | Stages **everything** (new files included) and commits it. |
| **Amend** checked | **Amend last commit (N staged)** | Rewrites the last commit with the staged changes and the new message. |

## Options

| Option | What it does | Equivalent Git |
|---|---|---|
| **Amend** | Replaces the last commit with the staged changes and the message in the box, which starts as the message of that commit. | `git commit --amend` |
| **Sign-off** | Adds `Signed-off-by: Your Name <you@example.com>` (required by some projects, e.g. DCO). Default in *Settings → Commits*. | `git commit -s` |
| **Skip hooks** | Does not run `pre-commit` / `commit-msg` hooks. | `git commit --no-verify` |
| **Co-authors** | Adds `Co-authored-by:` trailers. Enter `Name <email>, Name <email>`. Collapsed behind an arrow; marked with `•` when filled. | trailers in the message |

### Example: pair programming

Open **Co-authors** and enter `Ana López <ana@example.com>`. The commit message gets:

```text
Co-authored-by: Ana López <ana@example.com>
```

GitHub and GitLab then credit both of you.

## Checks before you commit

Git Herder scans what is **staged** and warns (it never blocks):

| Warning | Triggered by |
|---|---|
| *file is large (N MB)* | A staged file bigger than the limit in *Settings → Commits* (default 5 MB). Consider Git LFS. |
| *file may contain a secret (kind)* | Added lines that look like a private key (`-----BEGIN … PRIVATE KEY-----`), an AWS access key id (`AKIA…`), a GitHub token (`ghp_…`, `github_pat_…`), a GitLab token (`glpat-…`), a Slack token (`xoxb-…`), a Stripe live key (`sk_live_…`) or a Google API key (`AIza…`). |
| *file contains conflict markers* | `<<<<<<<`, `=======`, `>>>>>>>` left in the file. |
| *file mixes CRLF and LF line endings* | Inconsistent line endings. |

### Conventional Commits

Turn on **Settings → Commits → Lint Conventional Commits** to check the subject against
`type(scope): description`, with the types `feat`, `fix`, `docs`, `style`, `refactor`,
`perf`, `test`, `build`, `ci`, `chore`, `revert` (a `!` marks a breaking change):

| Subject | Result |
|---|---|
| `feat(graph): wrap ref badges` | ✓ |
| `fix!: drop the old config format` | ✓ |
| `update stuff` | expected `type(scope): description` |
| `feature: add login` | unknown type `feature` |
| `fix(ui: crash` | unclosed scope parenthesis |

## Signing

The status bar shows whether new commits will be signed: **Signing: gpg** / **ssh**, or
**Commits unsigned**. Git Herder signs exactly as your Git configuration says; to sign,
configure:

```sh
git config --global commit.gpgsign true
git config --global gpg.format ssh            # or openpgp (default)
git config --global user.signingkey ~/.ssh/id_ed25519.pub
```

Signature status of existing commits appears in [Commit details](commit-details.md).

## Undo a commit

Committed too early? **Operations / Undo → Undo** on the commit moves the branch back to
the previous commit with the changes staged, ready to fix and commit again. See [Undo and recovery](../safety/undo.md).
