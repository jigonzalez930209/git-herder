#!/usr/bin/env sh
# Fail when any Rust source file has more than 500 lines (hard project limit).
set -eu
max=500
bad=$(git ls-files --cached --others --exclude-standard '*.rs' | while read -r f; do
    [ -f "$f" ] || continue
    n=$(wc -l < "$f")
    [ "$n" -gt "$max" ] && echo "$n $f"
done || true)
if [ -n "$bad" ]; then
    echo "Files over $max lines:"; echo "$bad"; exit 1
fi
echo "All Rust files are within $max lines."
