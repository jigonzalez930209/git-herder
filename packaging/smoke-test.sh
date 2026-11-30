#!/usr/bin/env bash
# Usage: smoke-test.sh BINARY [LABEL]
# Runs `BINARY --smoke-test` on a small demo repository: the real window and renderer
# draw frames, then it exits. With SMOKE_SHOT_DIR set, the native window is also saved
# to $SMOKE_SHOT_DIR/LABEL.png (visual review of each package on each OS).
# On Linux without a display it uses a virtual X server (xvfb-run) with Mesa's software
# OpenGL. Builds that predate `--smoke-test` are skipped.
set -euo pipefail
bin=$1
label=${2:-$(basename "$bin")}
if ! "$bin" --help | grep -q -- --smoke-test; then
  echo "smoke-test: $bin predates --smoke-test; skipped"
  exit 0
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
if [[ $status -ne 0 ]] || ! grep -q "smoke-test: rendered" "$out"; then
  echo "smoke-test: FAILED (exit $status)"
  exit 1
fi
