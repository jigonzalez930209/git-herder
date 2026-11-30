#!/usr/bin/env sh
# Reclaim disk used by Rust build artifacts without a full rebuild of dependencies:
# drops incremental caches, stale test/bench binaries and release/bench outputs.
set -eu
cd "$(dirname "$0")/.."
before=$(du -sh target 2>/dev/null | cut -f1 || echo 0)
rm -rf target/debug/incremental target/release target/criterion target/tmp
# Old copies of test binaries (cargo keeps one per hash): keep only the newest of each.
if [ -d target/debug/deps ]; then
    ls -t target/debug/deps | grep -E '^[a-z_]+-[0-9a-f]{16}$' | awk -F- '{ name=$1; if (seen[name]++) print $0 }' |
        while read -r f; do rm -f "target/debug/deps/$f" "target/debug/deps/$f.d"; done
fi
echo "target: $before -> $(du -sh target 2>/dev/null | cut -f1)"
