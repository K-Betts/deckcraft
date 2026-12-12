#!/usr/bin/env bash
# Build the app for this Mac and install it to /Applications (or $INSTALL_DIR).
# Ad-hoc signed, so it runs on the Mac that built it; use package.sh with a real identity to share it.
#
# The Y11 revision hub's questions are baked in (packaging/macos/hub-bank.sh: from
# ~/Library/Application Support/DeckCraft/hub, importing them first if needed; DECKCRAFT_HUB_BANK=none
# leaves them out). Such a copy is for this Mac only, and does not update itself from GitHub:
# run this script (or update-local.sh) again to update it.
# A build needs craft-fonts beside the main checkout, or CRAFT_FONTS_DIR (local-build.sh).
#
# Usage: packaging/macos/install-local.sh [--skip-build]
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEST="${INSTALL_DIR:-/Applications}"

case "$(uname -m)" in
  arm64) ARCH=aarch64 ;;
  x86_64) ARCH=x86_64 ;;
  *) echo "unsupported architecture $(uname -m)" >&2; exit 2 ;;
esac

if [ "${1:-}" != "--skip-build" ]; then
  # shellcheck source=hub-bank.sh
  . "$ROOT/packaging/macos/hub-bank.sh"
  HUB_ROOT="$ROOT" hub_bank_setup
  # shellcheck source=local-build.sh
  . "$ROOT/packaging/macos/local-build.sh"
  craft_fonts_setup "$ROOT"
  "$ROOT/packaging/macos/package.sh" --arch "$ARCH"
fi

APP="$ROOT/target/macos-package/DeckCraft.app"
[ -d "$APP" ] || { echo "no app at $APP; run without --skip-build" >&2; exit 1; }

osascript -e 'tell application "DeckCraft" to quit' >/dev/null 2>&1 || true
rm -rf "$DEST/DeckCraft.app"
ditto "$APP" "$DEST/DeckCraft.app"
echo "installed $DEST/DeckCraft.app"
