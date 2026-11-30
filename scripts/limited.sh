#!/usr/bin/env sh
# Run a command with hard resource limits so the desktop (browser, calls) stays responsive:
#   - memory: 3 GiB hard cap, no swap (the process is OOM-killed inside its own cgroup,
#     never the rest of the session)
#   - CPU: 6 cores of time (CPUQuota=600%) and pinned to cores 0-5
#   - disk I/O: idle class, only uses the disk when nothing else wants it
# Usage: scripts/limited.sh cargo test --workspace
set -eu
exec systemd-run --user --scope --quiet \
    -p MemoryMax=3G -p MemorySwapMax=0 -p CPUQuota=600% \
    -- taskset -c 0-5 ionice -c3 nice -n 10 "$@"
