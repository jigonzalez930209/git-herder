# Updates

At the start, Git Herder looks for a newer version. If there is one, it downloads it in
the background and opens a window to install it. **Nothing is installed without asking.**

You can also look for it with *Help → Check for updates*, or click `Update … available` in
the status bar.

## Installing

1. **Install** tries the new version first. If it does not run on your computer, nothing
   changes.
2. **Restart now** closes Git Herder and opens the new version. If Git or a terminal is
   still working, it asks before closing.

| Installed from | What happens |
|---|---|
| `.deb`, `.rpm` | The program in `/usr/bin` is replaced; the system asks for the administrator's password. The package manager keeps showing the version it installed. |
| `.AppImage` | The file is replaced where it is, with the same name. |
| `.tar.gz` (Linux) | The program is replaced where it is. |
| `.msi` | The new installer opens when Git Herder closes. Open Git Herder again when it finishes. |
| `.exe` | The file is replaced where it is. |
| macOS | The app is replaced where it is. It must be in *Applications*, not in the disk image. |

## Going back

The previous version stays next to the new one, with the ending `.old`. If the new version
fails to start twice, the previous one comes back by itself. To do it by hand, use
**Settings → Privacy → Go back to the previous version**.

This does not apply to `.deb`, `.rpm` and `.msi`: install the older package instead.

## What is checked

- Everything is downloaded over HTTPS from the project's GitHub releases.
- The SHA-256 of the package must match the published one, when it is downloaded and again
  before it is installed.

## Turning it off

In **Settings → Privacy**, turn off **Download updates automatically** to only be told
about new versions, or **Check for updates** to not look for them at all.
