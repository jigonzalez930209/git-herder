# Command line

```text
git-herder [PATH]
git-herder --version
git-herder --smoke-test [PATH]
```

| Usage | What it does |
|---|---|
| `git-herder` | Opens the app with your workspace. |
| `git-herder PATH` | Adds the repository containing `PATH` to the workspace (if needed) and opens it. |
| `git-herder --version`, `-V` | Prints the version. |
| `git-herder --smoke-test [PATH]` | Opens a real window, renders a few frames with a throw-away configuration and exits. Used to check that an installation works (for example on a server with no display, under Xvfb). |

## Single instance

Only one Git Herder runs at a time. Running `git-herder PATH` while the app is open sends
`PATH` to the running window (which comes to the front) and exits.

**Example:** open the repository of the current folder from a terminal:

```sh
cd ~/code/api/src
git-herder .
```

## Environment variables

| Variable | Effect |
|---|---|
| `GIT_HERDER_CONFIG_DIR` | Use another configuration folder (separate workspaces, portable setups). |
| `GIT_HERDER_SMOKE_SHOT` | With `--smoke-test`: save a screenshot of the window to this file. |
| `GIT_HERDER_LOG` | Log level, e.g. `GIT_HERDER_LOG=debug` (default `info`). Logs go to the `logs/` folder (daily files, the last 7 kept). |

```sh
# A separate workspace for client work
GIT_HERDER_CONFIG_DIR=~/.config/git-herder-clients git-herder
```
