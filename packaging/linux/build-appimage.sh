#!/usr/bin/env bash
# Construit RythmoCreate-x86_64.AppImage : application + CLI + ffmpeg/ffprobe + yt-dlp embarqués.
#
# Télécharge (une fois, dans target/packaging-cache), avec vérification des empreintes publiées :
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

# Préfère la chaîne Rust de rustup si elle existe (le cargo système peut être trop ancien).
[[ -d "$HOME/.cargo/bin" ]] && export PATH="$HOME/.cargo/bin:$PATH"

mkdir -p "$CACHE"
# Télécharge puis vérifie l'empreinte publiée par l'éditeur ; supprime le fichier si elle diffère.
fetch() { # url fichier algo(md5|sha256) empreinte_attendue
  local url="$1" file="$2" algo="$3" expected="$4"
  if [[ ! -s "$CACHE/$file" ]]; then
    echo "Téléchargement de $file…"
    curl -fsSL -o "$CACHE/$file.part" "$url"
    mv "$CACHE/$file.part" "$CACHE/$file"
  fi
  local actual
  actual="$("${algo}sum" "$CACHE/$file" | cut -d' ' -f1)"
  if [[ -z "$expected" || "$actual" != "$expected" ]]; then
    echo "ERREUR : empreinte $algo de $file invalide (attendue « $expected », obtenue « $actual »)" >&2
    rm -f "$CACHE/$file"
    exit 1
  fi
  echo "  $file : empreinte $algo vérifiée"
}

echo "== Compilation"
(cd "$ROOT" && cargo build --release -p rythmo-app -p rythmo-cli $FEATURES)

echo "== Outils embarqués"
FFMPEG_URL=https://johnvansickle.com/ffmpeg/releases/ffmpeg-release-amd64-static.tar.xz
FFMPEG_MD5="$(curl -fsSL "$FFMPEG_URL.md5" | cut -d' ' -f1)"
fetch "$FFMPEG_URL" ffmpeg-static.tar.xz md5 "$FFMPEG_MD5"

YTDLP_SHA="$(curl -fsSL https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS | awk '$2 == "yt-dlp_linux" {print $1}')"
fetch https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux yt-dlp sha256 "$YTDLP_SHA"

# Empreinte fournie par l'API GitHub pour l'artefact de la version « continuous ».
APPIMAGETOOL_SHA="$(curl -fsSL https://api.github.com/repos/AppImage/appimagetool/releases/tags/continuous \
  | python3 -I -c 'import json,sys; print(next(a["digest"].split(":")[1] for a in json.load(sys.stdin)["assets"] if a["name"]=="appimagetool-x86_64.AppImage"))')"
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage appimagetool sha256 "$APPIMAGETOOL_SHA"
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
# $APPDIR est fourni par le runtime AppImage ; sinon (AppDir lancé directement) on le déduit.
HERE="${APPDIR:-$(dirname "$(readlink -f "$0")")}"
export PATH="$HERE/usr/bin:$PATH"
# « cli » en premier argument : ligne de commande ; sinon l'application.
if [ "$1" = "cli" ]; then shift; exec "$HERE/usr/bin/rythmo" "$@"; fi
exec "$HERE/usr/bin/rythmo-app" "$@"
RUN
chmod +x "$APPDIR/AppRun"

echo "== AppImage"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$CACHE/appimagetool" --no-appstream "$APPDIR" "$OUT"
echo "Créé : $OUT ($(du -h "$OUT" | cut -f1))"
