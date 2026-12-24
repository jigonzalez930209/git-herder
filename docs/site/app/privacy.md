# Privacy, files and diagnostics

## Privacy

- **No telemetry.** Nothing about you or your repositories is sent anywhere.
- **Network traffic** happens only for Git commands you trigger, the automatic fetch
  (fetch on start-up is on by default; periodic fetch is opt-in), and
  [updates](updates.md): at the start, Git Herder asks GitHub for the newest version and
  downloads it. GitHub sees your IP address and the installed version, nothing else.
  Turn it off in *Settings → Privacy*.
- **No credentials stored.** Authentication is handled by your Git setup.

## Where data lives

| OS | Folder |
|---|---|
| Linux | `~/.config/git-herder` |
| macOS | `~/Library/Application Support/git-herder` |
| Windows | `%APPDATA%\git-herder` |

`GIT_HERDER_CONFIG_DIR` overrides it.

| File | Purpose |
|---|---|
| `workspace.json` | Repositories, groups, colors, settings and session. Versioned and migrated automatically; backups are kept, and a corrupted file is set aside and restored from the last backup. |
| `journal.json` | The undo journal. |
| `analytics.sqlite` | Metrics cache. Safe to delete: it is rebuilt. |
| `update-pending` | Only right after an update, until the new version has started well. |
| `logs/` | Rotating log files. |
| `crashes/` | Crash reports. After a crash, the next start restores your session. |

**About** (*Help → About*) shows the version and the configuration folder.

Inside repositories, Git Herder only writes Git's own data, plus backup refs under
`refs/git-herder/backup/` used by [undo](../safety/undo.md).

## Export diagnostics

*File → Export diagnostics…* (or *Settings → Privacy*) writes a report for bug
reports: version, OS, Git and workspace details, the tail of the recent logs and the last
crash report. Paths, user names, e-mail addresses and credentials in URLs are **removed**
before it is written; review it before sharing.

## Moving to another machine

1. *Settings → Privacy → Export settings…* on the old machine.
2. *Import settings…* on the new one.
3. Add your repositories (*Scan folder for repositories…* is the quickest).
