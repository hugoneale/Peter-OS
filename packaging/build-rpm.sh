#!/usr/bin/env bash
# Builds an installable Fedora package into dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
# Without it the free forecast is switched off. MET Norway wants to know who to write to.
: "${COMPANION_CONTACT:?Set COMPANION_CONTACT to an email address or website for the makers of Companion}"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
cargo build --release --locked -p companion_shell -p companion_browser -p companion_office -p companion_player
mkdir -p dist
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
rpmbuild -bb packaging/companion-desktop.spec \
  --define "_topdir $work" \
  --define "companion_version $version" \
  --define "companion_source $PWD"
cp "$work"/RPMS/*/*.rpm dist/
ls -l dist/*.rpm
