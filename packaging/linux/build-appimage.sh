#!/usr/bin/env bash
# Usage: build-appimage.sh BINARY OUTPUT.AppImage
# Builds an x86_64 AppImage: the binary, desktop entry and icons in an AppDir, packed by
# appimagetool. Graphics and windowing libraries are the host's, as for the .deb.
set -euo pipefail
bin=$1 out=$2
here=$(cd "$(dirname "$0")" && pwd)
icons=$here/../icons
work=$(mktemp -d)
app=$work/GitHerder.AppDir
mkdir -p "$app/usr/bin" "$app/usr/share/applications"
install -m755 "$bin" "$app/usr/bin/git-herder"
install -m644 "$here/git-herder.desktop" "$app/usr/share/applications/"
for s in 16 32 48 64 128 256 512; do
  install -Dm644 "$icons/png/git-herder-$s.png" "$app/usr/share/icons/hicolor/${s}x${s}/apps/git-herder.png"
done
install -Dm644 "$icons/git-herder.svg" "$app/usr/share/icons/hicolor/scalable/apps/git-herder.svg"
cp "$here/git-herder.desktop" "$app/"
cp "$icons/png/git-herder-256.png" "$app/git-herder.png"
ln -s git-herder.png "$app/.DirIcon"
cat >"$app/AppRun" <<'RUN'
#!/bin/sh
here=$(dirname "$(readlink -f "$0")")
exec "$here/usr/bin/git-herder" "$@"
RUN
chmod +x "$app/AppRun"
# Both downloads retry on any error (GitHub's download servers fail transiently, e.g.
# status 618); appimagetool would fetch the runtime itself, once, without retrying.
fetch() {
  curl -fsSL --retry 8 --retry-all-errors --retry-delay 5 --connect-timeout 20 -o "$2" "$1"
}
tool=$work/appimagetool
runtime=$work/runtime-x86_64
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage "$tool"
fetch https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64 "$runtime"
chmod +x "$tool"
ARCH=x86_64 APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$app" "$out"
