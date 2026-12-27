#!/usr/bin/env bash
# Builds dist/Companion-Linux.zip: the programs side by side, with a script that installs them for one user.
set -euo pipefail
cd "$(dirname "$0")/.."
# Without it the free forecast is switched off. MET Norway wants to know who to write to.
: "${COMPANION_CONTACT:?Set COMPANION_CONTACT to an email address or website for the makers of Companion}"
cargo build --release --locked -p companion_shell -p companion_browser -p companion_office -p companion_player
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
folder="$work/Companion-Linux"
mkdir -p "$folder"
install -m 755 target/release/CompanionDesktop "$folder/companion-desktop"
for program in companion-safeserf companion-office companion-player; do
  install -m 755 "target/release/$program" "$folder/"
done
install -m 644 packaging/companion-desktop.desktop assets/icon.png "$folder/"
mkdir "$folder/licences"
install -m 644 assets/*-LICENSE.txt assets/*-OFL.txt "$folder/licences/"
install -m 755 packaging/install-linux.sh "$folder/install.sh"
mkdir -p dist
rm -f dist/Companion-Linux.zip
(cd "$work" && zip -qr - Companion-Linux) > dist/Companion-Linux.zip
ls -l dist/Companion-Linux.zip
