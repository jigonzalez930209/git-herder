#!/usr/bin/env bash
# Fresh fixtures + fresh app in Xvfb :99, window maximised and zoomed once. Usage: reset.sh <workdir> [theme]
set -euo pipefail
W=$1; T=$(dirname "$0")
[[ -f $W/app.pid ]] && kill "$(cat $W/app.pid)" 2>/dev/null || true; sleep 0.5
rm -rf "$W/cfg"; "$T/fixtures.sh" /tmp/code >/dev/null
"$T/launch.sh" 99 "$W" "${2:-github-light}" en /tmp/code/repos/api-gateway; sleep 3
export DISPLAY=:99; WIN=$(xdotool search --name "Git Herder" | head -1)
xdotool windowmove $WIN 0 0 windowsize $WIN 1800 1125; sleep 1
xdotool mousemove 192 17 click 1; sleep 0.6; xdotool mousemove 215 419 click 1; sleep 1
xdotool mousemove 211 19 click 1; sleep 0.6; xdotool mousemove 230 171 click 1; sleep 6
xdotool mousemove 900 600
