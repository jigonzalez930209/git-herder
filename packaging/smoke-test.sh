#!/usr/bin/env bash
# Usage: smoke-test.sh BINARY
# Runs `BINARY --smoke-test`: the real window and renderer draw frames, then it exits.
# On Linux without a display it uses a virtual X server (xvfb-run) with Mesa's software
# OpenGL. Builds that predate `--smoke-test` are skipped.
set -euo pipefail
bin=$1
if ! "$bin" --help | grep -q -- --smoke-test; then
  echo "smoke-test: $bin predates --smoke-test; skipped"
  exit 0
fi
run=("$bin" --smoke-test)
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
