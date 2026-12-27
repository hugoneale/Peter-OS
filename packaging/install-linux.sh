#!/usr/bin/env bash
# Puts Companion Desktop in your own folders. No administrator password is needed.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
programs="$HOME/.local/lib/companion-desktop"
mkdir -p "$programs" "$HOME/.local/bin" "$HOME/.local/share/applications"
for program in companion-desktop companion-safeserf companion-office companion-player; do
  install -m 755 "$here/$program" "$programs/"
done
ln -sf "$programs/companion-desktop" "$HOME/.local/bin/companion-desktop"
mkdir -p "$HOME/.local/share/icons/hicolor/256x256/apps"
install -m 644 "$here/icon.png" "$HOME/.local/share/icons/hicolor/256x256/apps/companion-desktop.png"
sed "s|^Exec=.*|Exec=$programs/companion-desktop|" "$here/companion-desktop.desktop" > "$HOME/.local/share/applications/companion-desktop.desktop"
echo "Companion Desktop is installed. Open it from the app list, or run: $programs/companion-desktop"
