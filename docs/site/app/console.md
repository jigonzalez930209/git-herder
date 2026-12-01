# Integrated console

The console at the bottom of the window (`Ctrl+J`, *View → Console*) has three tabs.

## Terminal

A real terminal (PTY) running your shell **in the active repository's folder**. Each
repository has its own terminals.

![Console](/images/screen-console-output.png)

| Action | How |
|---|---|
| New terminal | **New terminal** / *Terminal → New terminal* |
| Split | **Split** shows two terminals side by side. |
| Find | **Find…** searches the scrollback. |
| Restart | **Restart** after the shell exited (*process exited (0)*). |
| Hide | **×** hides the panel; processes keep running. |

The shell is your login shell unless you set one in *Settings → Terminal*. Colors,
cursor movement and full-screen programs (`vim`, `htop`, `less`) work.

Some actions send their command here so you can interact with it: **Run in terminal**
from an authentication banner, **Export patch**, **Clean interactively in terminal**.
Values coming from the repository (branch, remote and file names) are shell-quoted, so a
strange branch name cannot inject commands.

## Git Output

A log of **every Git command the app ran**, with its priority, repository, duration and
exit code — so nothing happens behind your back.

| Control | What it does |
|---|---|
| **Filter commands…** | Shows only commands containing the text. |
| **Active repository only** | Hides other repositories' commands. |
| **Failures only** | Shows only failed commands (non-zero exit). |
| **Copy command** | Copies a command line to run it yourself. |
| **Clear** | Empties the log. |

The footer shows totals (`152 commands · 1 failed`).

**Example:** a push failed with an unclear message → **Git Output** → **Failures only**
→ read the full stderr of `git push`.

## Operations / Undo

The journal of operations on the active repository, with **Undo**. See
[Undo and recovery](../safety/undo.md).

## Quitting with work running

If Git commands or terminal processes are still running when you quit, Git Herder asks
before closing (*Work in progress* — **Quit anyway**).
