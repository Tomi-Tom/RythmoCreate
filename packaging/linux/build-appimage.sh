#!/usr/bin/env bash
# Construit RythmoCreate-x86_64.AppImage : application + CLI + ffmpeg/ffprobe + yt-dlp embarqués.
#
# Télécharge dans target/packaging-cache, avec vérifications (voir docs/SECURITY_AUDIT.md) :
#   - ffmpeg/ffprobe 9.1 (BtbN, GPL)         : empreinte publiée = empreinte GitHub
#   - yt-dlp (Unlicense)                      : fichier d'empreintes signé GPG (clé figée ici)
#   - runtime AppImage type2                  : signature GPG (clé figée ici)
#   - appimagetool                            : empreinte GitHub
# Requiert : cargo (rustup), curl, gpg, python3, sha256sum.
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
# Empreinte SHA-256 qu'affiche GitHub pour un fichier d'une version (seconde source indépendante
# du fichier d'empreintes publié par le projet).
github_digest() { # dépôt tag nom_du_fichier
  curl -fsSL "https://api.github.com/repos/$1/releases/tags/$2" \
    | python3 -I -c "import json,sys; print(next(a['digest'].split(':')[1] for a in json.load(sys.stdin)['assets'] if a['name']=='$3'))"
}
# Vérifie une signature GPG avec une clé dont l'empreinte est inscrite ici (trousseau isolé).
gpg_verify() { # fichier signature url_clé empreinte_attendue
  local home="$CACHE/gnupg"; mkdir -p -m 700 "$home"
  curl -fsSL "$3" | GNUPGHOME="$home" gpg --quiet --import 2>/dev/null
  local status
  status="$(GNUPGHOME="$home" gpg --status-fd 1 --verify "$2" "$1" 2>/dev/null || true)"
  if ! grep -q "VALIDSIG $4" <<<"$status"; then
    echo "ERREUR : signature GPG invalide pour $(basename "$1") (clé attendue $4)" >&2
    exit 1
  fi
  echo "  $(basename "$1") : signature GPG vérifiée"
}

# ffmpeg / ffprobe 9.1 : builds BtbN (GitHub Actions, à jour, PIE + RELRO complet, glibc ≥ 2.28).
FFMPEG_NAME=ffmpeg-n9.1-latest-linux64-gpl-9.1
FFMPEG_SHA="$(curl -fsSL https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256 | awk -v f="$FFMPEG_NAME.tar.xz" '$2 == f {print $1}')"
if [[ "$FFMPEG_SHA" != "$(github_digest BtbN/FFmpeg-Builds latest "$FFMPEG_NAME.tar.xz")" ]]; then
  echo "ERREUR : les deux sources d'empreinte de ffmpeg ne concordent pas" >&2; exit 1
fi
fetch "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/$FFMPEG_NAME.tar.xz" "$FFMPEG_NAME.tar.xz" sha256 "$FFMPEG_SHA"
rm -rf "$CACHE/$FFMPEG_NAME" && tar -xJf "$CACHE/$FFMPEG_NAME.tar.xz" -C "$CACHE"
cp "$CACHE/$FFMPEG_NAME/bin/ffmpeg" "$CACHE/$FFMPEG_NAME/bin/ffprobe" "$CACHE/"
cp "$CACHE/$FFMPEG_NAME/LICENSE.txt" "$CACHE/ffmpeg-LICENSE.txt"

# yt-dlp : fichier d'empreintes signé par la clé du projet (AC0C BBE6 … 3B5A 7581).
YTDLP_BASE=https://github.com/yt-dlp/yt-dlp/releases/latest/download
curl -fsSL -o "$CACHE/yt-dlp-SHA2-256SUMS" "$YTDLP_BASE/SHA2-256SUMS"
curl -fsSL -o "$CACHE/yt-dlp-SHA2-256SUMS.sig" "$YTDLP_BASE/SHA2-256SUMS.sig"
gpg_verify "$CACHE/yt-dlp-SHA2-256SUMS" "$CACHE/yt-dlp-SHA2-256SUMS.sig" \
  https://raw.githubusercontent.com/yt-dlp/yt-dlp/master/public.key AC0CBBE6848D6A873464AF4E57CF65933B5A7581
rm -f "$CACHE/yt-dlp"  # toujours revérifié contre le fichier signé du jour
fetch "$YTDLP_BASE/yt-dlp_linux" yt-dlp sha256 "$(awk '$2 == "yt-dlp_linux" {print $1}' "$CACHE/yt-dlp-SHA2-256SUMS")"

# Runtime AppImage (intégré au paquet, exécuté par chaque utilisateur) : signé par le projet
# AppImage (570C 77AC … 6490 F695). Fourni à appimagetool, qui n'a ainsi plus accès au réseau.
RT_BASE=https://github.com/AppImage/type2-runtime/releases/download/continuous
curl -fsSL -o "$CACHE/runtime-x86_64" "$RT_BASE/runtime-x86_64"
curl -fsSL -o "$CACHE/runtime-x86_64.sig" "$RT_BASE/runtime-x86_64.sig"
gpg_verify "$CACHE/runtime-x86_64" "$CACHE/runtime-x86_64.sig" \
  https://raw.githubusercontent.com/AppImage/type2-runtime/main/signing-pubkey.asc 570C77ACEA40C0F1B758902CBF96CCA56490F695

# appimagetool : pas de signature publiée ; empreinte GitHub. Il ne sert qu'à assembler le paquet
# (son contenu est ensuite vérifiable : voir docs/SECURITY_AUDIT.md).
fetch https://github.com/AppImage/appimagetool/releases/download/continuous/appimagetool-x86_64.AppImage appimagetool sha256 \
  "$(github_digest AppImage/appimagetool continuous appimagetool-x86_64.AppImage)"
chmod +x "$CACHE/yt-dlp" "$CACHE/appimagetool"

echo "== AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/doc/rythmocreate"
install -m755 "$ROOT/target/release/rythmo-app" "$ROOT/target/release/rythmo" "$CACHE/ffmpeg" "$CACHE/ffprobe" "$CACHE/yt-dlp" "$APPDIR/usr/bin/"
cp "$ROOT/LICENSE" "$ROOT/packaging/THIRD_PARTY.md" "$APPDIR/usr/share/doc/rythmocreate/"
cp "$CACHE/ffmpeg-LICENSE.txt" "$APPDIR/usr/share/doc/rythmocreate/"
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
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 "$CACHE/appimagetool" --no-appstream --runtime-file "$CACHE/runtime-x86_64" "$APPDIR" "$OUT"
echo "Créé : $OUT ($(du -h "$OUT" | cut -f1))"
