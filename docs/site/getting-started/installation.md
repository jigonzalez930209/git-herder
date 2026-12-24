# Installation

## Requirements

- **Git 2.36 or newer** available on your `PATH`. Git Herder runs your own `git`; it does
  not bundle one. If Git is missing or too old, the app opens in
  [read-only mode](../app/read-only.md): you can browse history and changes, but not
  change anything.
- A 64-bit desktop: Linux (x86_64), Windows 10/11 (x86_64) or macOS (Apple Silicon or Intel).

Check your Git version:

```sh
git --version
# git version 2.43.0
```

## Download

Every release is published on the
[releases page](https://github.com/jigonzalez930209/git-herder/releases). Each package is
installed, launched and tested in CI before it is published, and every platform has a
`SHA256SUMS-*.txt` file to verify the download.

| Platform | Package | Use it when |
|---|---|---|
| Linux | `.deb` | Debian, Ubuntu, Mint, Pop!_OS… |
| Linux | `.rpm` | Fedora, openSUSE, RHEL… |
| Linux | `.AppImage` | Any distribution, no installation. |
| Linux | `.tar.gz` | Portable binary plus icons and desktop entry. |
| Windows | `.msi` | Standard installer (Start menu entry, uninstall from Settings). |
| Windows | `.exe` | Standalone executable, no installation. |
| macOS | `.dmg` | Drag *Git Herder.app* to *Applications*. Universal (Apple Silicon + Intel). |
| macOS | `.tar.gz` | Portable `.app`. |

### Verify a download

```sh
sha256sum -c SHA256SUMS-linux-x86_64.txt --ignore-missing
# git-herder_1.0.0.rc.5-1_amd64.deb: OK
```

On macOS use `shasum -a 256 -c SHA256SUMS-macos-universal.txt --ignore-missing`; on Windows,
`Get-FileHash .\git-herder-*.msi` in PowerShell and compare with the file.

## Install

### Linux

```sh
# Debian / Ubuntu
sudo apt install ./git-herder_*_amd64.deb

# Fedora / openSUSE
sudo dnf install ./git-herder-*.x86_64.rpm

# AppImage (no installation)
chmod +x git-herder-*-linux-x86_64.AppImage
./git-herder-*-linux-x86_64.AppImage
```

The `.deb` and `.rpm` packages install the `git-herder` command, a desktop entry and
icons, so the app appears in your application launcher.

### Windows

Run the `.msi` and follow the installer, or run the standalone `.exe` directly. If the
build is not code-signed, SmartScreen may ask for confirmation (*More info → Run anyway*).

### macOS

Open the `.dmg` and drag **Git Herder** to **Applications**. Signed and notarized builds
open normally; for unsigned builds, right-click the app and choose **Open** the first time.

## Build from source

```sh
git clone https://github.com/jigonzalez930209/git-herder
cd git-herder
cargo run --release -p git-herder
```

The Rust version is pinned in `rust-toolchain.toml` (minimum supported: 1.95). On Linux
you need the GTK and xkbcommon development packages
(`libgtk-3-dev libxkbcommon-dev` on Debian/Ubuntu).

## Updating

Git Herder [updates itself](../app/updates.md): it downloads the new version in the
background and asks before installing it. Your workspace, settings and undo journal are
kept (see [Privacy, files and diagnostics](../app/privacy.md)).

Versions up to 0.2.0 do not have this yet: install the new package over them once.
