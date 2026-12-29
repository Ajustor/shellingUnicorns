#!/bin/sh
# Install shellingUnicorns on Linux (x86_64) or macOS (Apple Silicon):
#
#   curl -fsSL https://ajustor.github.io/shellingUnicorns/install.sh | sh
#
# Installs into ~/.local/bin (override with SHELLINGUNICORNS_INSTALL_DIR) and,
# on Linux, adds shellingUnicorns to the applications menu. The download is
# checked against the SHA-256 published with the release. Run it again to
# update.
set -eu

BASE="https://ajustor.github.io/shellingUnicorns"
DIR="${SHELLINGUNICORNS_INSTALL_DIR:-$HOME/.local/bin}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ASSET="shellingUnicorns-linux-x64" ;;
  Darwin-arm64) ASSET="shellingUnicorns-macos-arm64" ;;
  *) echo "Plateforme non prise en charge : $(uname -s) $(uname -m)" >&2; exit 1 ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp" "$DIR/.shelling-unicorns.new"' EXIT

curl -fsSL "$BASE/SHA256SUMS" -o "$tmp/SHA256SUMS"
line=$(grep "/$ASSET\$" "$tmp/SHA256SUMS" || true)
if [ -z "$line" ]; then
  echo "Aucun binaire $ASSET dans la dernière version." >&2
  exit 1
fi
expected=${line%% *}
path=${line##* }

echo "Téléchargement de $path…"
curl -fL --progress-bar "$BASE/$path" -o "$tmp/$ASSET"

if command -v sha256sum >/dev/null 2>&1; then
  actual=$(sha256sum "$tmp/$ASSET" | cut -d' ' -f1)
else
  actual=$(shasum -a 256 "$tmp/$ASSET" | cut -d' ' -f1)
fi
if [ "$actual" != "$expected" ]; then
  echo "Empreinte SHA-256 incorrecte (attendu $expected, obtenu $actual)." >&2
  exit 1
fi

mkdir -p "$DIR"
# Copied beside it, then renamed over it: a running shelling-unicorns keeps
# its (now unlinked) file and goes on; the next launch is the new one.
install -m 755 "$tmp/$ASSET" "$DIR/.shelling-unicorns.new"
mv -f "$DIR/.shelling-unicorns.new" "$DIR/shelling-unicorns"
echo "shellingUnicorns installé dans $DIR/shelling-unicorns"

# Linux: an entry in the applications menu, with the icon.
if [ "$(uname -s)" = Linux ]; then
  share="${XDG_DATA_HOME:-$HOME/.local/share}"
  mkdir -p "$share/applications" "$share/icons/hicolor/256x256/apps"
  curl -fsSL "$BASE/icon.png" -o "$share/icons/hicolor/256x256/apps/shellingUnicorns.png" || true
  cat > "$share/applications/shellingUnicorns.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=shellingUnicorns
Comment=Terminal rapide et léger
Exec=$DIR/shelling-unicorns
Icon=shellingUnicorns
Categories=System;TerminalEmulator;
StartupWMClass=shellingUnicorns
EOF
  echo "Ajouté au menu des applications."
fi

if [ "$(uname -s)" = Darwin ]; then
  echo "Si macOS refuse de l'ouvrir (Gatekeeper) : xattr -d com.apple.quarantine \"$DIR/shelling-unicorns\""
fi
case ":$PATH:" in
  *":$DIR:"*) echo "Lancez : shelling-unicorns" ;;
  *) echo "Lancez : $DIR/shelling-unicorns" ;;
esac
