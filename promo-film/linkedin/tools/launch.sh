#!/usr/bin/env bash
# Start Xvfb + Git Herder with an isolated config. Usage: launch.sh <display> <workdir> <theme> <lang>
set -euo pipefail
D=$1; W=$2; THEME=${3:-github-light}; LANG_=${4:-en}
BIN=$(cd "$(dirname "$0")/../../.." && pwd)/target/release/git-herder
mkdir -p "$W/cfg" "$W/rt"; chmod 700 "$W/rt"
cat > "$W/cfg/workspace.json" <<J
{"schema_version":1,"settings":{"theme":"$THEME","follow_system_theme":false,"language":"$LANG_","ui_scale":1.25,"fetch_on_start":false,"auto_fetch":false,"update_check":false,"os_notifications":false,"analytics_enabled":true}}
J
pgrep -f "Xvfb :$D" >/dev/null || { Xvfb :$D -screen 0 1800x1125x24 -nolisten tcp & sleep 1; }
export DISPLAY=:$D XDG_RUNTIME_DIR=$W/rt GIT_HERDER_CONFIG_DIR=$W/cfg GIT_HERDER_INSTANCE=-promo GIT_CONFIG_GLOBAL=/dev/null WINIT_UNIX_BACKEND=x11 WAYLAND_DISPLAY=
"$BIN" "${@:5}" > "$W/app.log" 2>&1 &
echo $! > "$W/app.pid"
