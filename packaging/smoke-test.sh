#!/usr/bin/env bash
# Usage: smoke-test.sh BINARY [LABEL]
# Runs `BINARY --smoke-test` on a small demo repository: the real window and renderer
# draw frames and Git loads the repository's history and status, then it exits. With SMOKE_SHOT_DIR set, the native window is also saved
# to $SMOKE_SHOT_DIR/LABEL.png (visual review of each package on each OS).
# On Linux without a display it uses a virtual X server (xvfb-run) with Mesa's software
# OpenGL. A build without `--smoke-test` fails, unless SMOKE_ALLOW_SKIP is set (old tags).
set -euo pipefail
bin=$1
label=${2:-$(basename "$bin")}
# Read the whole help first: `bin --help | grep -q` under pipefail fails at random
# (grep exits early, the writer gets SIGPIPE) and silently skipped the test on macOS.
help=$("$bin" --help)
if [[ "$help" != *--smoke-test* ]]; then
  # Only builds older than the flag may skip; anything else is a failure.
  if [[ -n "${SMOKE_ALLOW_SKIP:-}" ]]; then
    echo "smoke-test: $bin predates --smoke-test; skipped"
    exit 0
  fi
  echo "smoke-test: FAILED ($bin has no --smoke-test; set SMOKE_ALLOW_SKIP=1 for old tags)"
  exit 1
fi

# Demo repository with a little history and a pending change.
repo=$(mktemp -d)/demo-app
mkdir -p "$repo"
(
  cd "$repo"
  export GIT_AUTHOR_NAME=Smoke GIT_AUTHOR_EMAIL=smoke@example.com
  export GIT_COMMITTER_NAME=Smoke GIT_COMMITTER_EMAIL=smoke@example.com
  git init -q -b main
  for i in 1 2 3; do echo "$i" >"f$i.txt"; git add -A; git commit -q -m "feat: change $i"; done
  git checkout -q -b feature/ui && echo ui >ui.txt && git add -A && git commit -q -m "feat(ui): panel"
  git checkout -q main && git merge -q --no-ff -m "merge feature/ui" feature/ui
  echo changed >f1.txt
)

if [[ -n "${SMOKE_SHOT_DIR:-}" ]]; then
  mkdir -p "$SMOKE_SHOT_DIR"
  export GIT_HERDER_SMOKE_SHOT="$SMOKE_SHOT_DIR/$label.png"
fi
run=("$bin" --smoke-test "$repo")
if [[ "$(uname)" == Linux && -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" ]]; then
  export LIBGL_ALWAYS_SOFTWARE=1
  run=(xvfb-run -a -s "-screen 0 1600x1000x24" "${run[@]}")
fi
out=$(mktemp)
"${run[@]}" >"$out" 2>&1 &
pid=$!
# 120 s watchdog (macOS has no `timeout`).
( sleep 120 && kill -9 "$pid" 2>/dev/null && echo "smoke-test: timed out" >>"$out" ) &
dog=$!
status=0
wait "$pid" || status=$?
kill "$dog" 2>/dev/null || true
cat "$out"
# The window rendered and Git loaded the demo repository (history and status).
if [[ $status -ne 0 ]] || ! grep -q "smoke-test: rendered" "$out" \
  || ! grep -q "smoke-test: repository loaded" "$out"; then
  echo "smoke-test: FAILED (exit $status)"
  exit 1
fi
