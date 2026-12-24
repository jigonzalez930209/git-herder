#!/usr/bin/env python3
"""Writes latest.json, what installed copies read to update themselves.

    scripts/update-manifest.py <version> <tag> <folder with the packages> <output>

It fails when a package that installed copies look for is missing: a release without it
would leave them with nothing to download.
"""
import hashlib
import json
import sys
from pathlib import Path

# The same endings as `Kind::asset_suffix` in crates/app-desktop/src/update/target.rs.
NEEDED = [
    "linux-x86_64.tar.gz",
    "linux-x86_64.AppImage",
    "macos-universal.tar.gz",
    "windows-x86_64.exe",
    "windows-x86_64.msi",
]
REPOSITORY = "https://github.com/jigonzalez930209/git-herder"


def main() -> None:
    version, tag, folder, output = sys.argv[1:]
    packages = sorted(p for p in Path(folder).iterdir() if not p.name.startswith("SHA256SUMS"))
    for suffix in NEEDED:
        found = [p.name for p in packages if p.name.endswith(suffix)]
        if len(found) != 1:
            sys.exit(f"expected one package ending in {suffix}, found {found}")
    assets = []
    for path in packages:
        data = path.read_bytes()
        assets.append(
            {
                "name": path.name,
                "url": f"{REPOSITORY}/releases/download/{tag}/{path.name}",
                "sha256": hashlib.sha256(data).hexdigest(),
                "size": len(data),
            }
        )
    manifest = {"version": version, "assets": assets}
    Path(output).write_text(json.dumps(manifest, indent=2) + "\n")


main()
