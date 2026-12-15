#!/usr/bin/env bash
# Construit RythmoCreate-x86_64.AppImage : application + CLI + ffmpeg/ffprobe + yt-dlp embarqués.
#
# Télécharge (une fois, dans target/packaging-cache) :
#   - un ffmpeg statique (johnvansickle.com, GPL v3)
#   - yt-dlp (github.com/yt-dlp, Unlicense)
#   - appimagetool (github.com/AppImage)
#
# Usage : packaging/linux/build-appimage.sh [--cuda]
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
CACHE="$ROOT/target/packaging-cache"
APPDIR="$ROOT/target/AppDir"
OUT="$ROOT/target/RythmoCreate-x86_64.AppImage"
FEATURES=""
[[ "${1:-}" == "--cuda" ]] && FEATURES="--features rythmo-app/cuda,rythmo-cli/cuda"

mkdir -p "$CACHE"
fetch() { # url fichier
  [[ -s "$CACHE/$2" ]] || { echo "Téléchargement de $2…"; curl -fsSL -o "$CACHE/$2.part" "$1" && mv "$CACHE/$2.part" "$CACHE/$2"; }
}

echo "== Compilation"
(cd "$ROOT" && cargo build --release -p rythmo-app -p rythmo-cli $FEATURES)

echo "== Outils embarqués"
fetch https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz ffmpeg-static.tar.xz
fetch https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux yt-dlp
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage appimagetool
chmod +x "$CACHE/yt-dlp" "$CACHE/appimagetool"
if [[ ! -x "$CACHE/ffmpeg" ]]; then
  tar -xJf "$CACHE/ffmpeg-static.tar.xz" -C "$CACHE"
  cp "$CACHE"/ffmpeg-*-static/ffmpeg "$CACHE"/ffmpeg-*-static/ffprobe "$CACHE/"
  cp "$CACHE"/ffmpeg-*-static/GPLv3.txt "$CACHE/ffmpeg-GPLv3.txt" 2>/dev/null || true
fi

echo "== AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/doc/rythmocreate"
install -m755 "$ROOT/target/release/rythmo-app" "$ROOT/target/release/rythmo" "$CACHE/ffmpeg" "$CACHE/ffprobe" "$CACHE/yt-dlp" "$APPDIR/usr/bin/"
cp "$ROOT/LICENSE" "$ROOT/packaging/THIRD_PARTY.md" "$APPDIR/usr/share/doc/rythmocreate/"
[[ -f "$CACHE/ffmpeg-GPLv3.txt" ]] && cp "$CACHE/ffmpeg-GPLv3.txt" "$APPDIR/usr/share/doc/rythmocreate/"
cp "$ROOT/assets/icon-256.png" "$APPDIR/rythmocreate.png"
cp "$ROOT/packaging/linux/rythmocreate.desktop" "$APPDIR/"
cat > "$APPDIR/AppRun" <<'RUN'
#!/bin/sh
HERE="$(dirname "$(readlink -f "$0")")"
export PATH="$HERE/usr/bin:$PATH"
# « cli » en premier argument : ligne de commande ; sinon l'application.
if [ "$1" = "cli" ]; then shift; exec "$HERE/usr/bin/rythmo" "$@"; fi
exec "$HERE/usr/bin/rythmo-app" "$@"
RUN
chmod +x "$APPDIR/AppRun"

echo "== AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$CACHE/appimagetool" --no-appstream "$APPDIR" "$OUT"
echo "Créé : $OUT ($(du -h "$OUT" | cut -f1))"
