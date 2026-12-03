# Tabs

Each repository you open gets a tab. Tabs keep their own state: the selected commit, the
active view, the scroll position, search text and filters.

| Action | How |
|---|---|
| Open a repository | Click it in the sidebar, or `Ctrl+P` (*Go to repository*). |
| Next / previous tab | `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Close tab | `Ctrl+W`, or the **×** on the tab. |
| Workspace dashboard | `Ctrl+Shift+D` opens the special *Workspace* tab. |

A dot before the name (`• demo-app`) means the repository has uncommitted changes. The
tab carries the repository's color.

## Multiple windows

**Open in a new window** (the button on the tab strip, or right-click a repository in
the sidebar) moves the repository into **its own window** with its graph, metrics and
inspector — handy on a second monitor. The main window goes on with the other tabs.

- Opening the same repository again brings its window to the front.
- Closing that window, or **Back to the main window**, puts it back as a tab.
- Dialogs and the integrated console stay in the main window.

## Session

Open tabs, the active tab, the layout (divider positions, sidebar and console visibility)
and per-repository graph preferences are saved and restored the next time you start
Git Herder. If the app did not close cleanly (crash, power loss), the session is restored
and a banner tells you so.

## Memory

Closing a tab releases its heavy data (loaded history pages, diffs). The sidebar keeps
showing the repository's status. Diffs of background tabs are also evicted automatically
when they exceed the diff cache limit, so many open tabs stay light.
