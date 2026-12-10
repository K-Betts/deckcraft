#!/usr/bin/env bash
# Sourced by install-local.sh, update-local.sh and packaging/web/deploy-private.sh: sets
# DECKCRAFT_HUB_BANK so the build bakes in the Y11 revision hub's questions (apps/deckcraft/build_hub.rs,
# apps/deckcraft-web/build.rs). Such a build is private to this Mac (or the school's private site):
# never publish it.
#
#   DECKCRAFT_HUB_BANK=/folder   use that importer output
#   DECKCRAFT_HUB_BANK=none      build without the questions
#   unset                        ~/Library/Application Support/DeckCraft/hub, running the importer
#                                (tools/hub-import/hub_import.py) first when it has no output yet
# HUB_IMPORT=1 runs the importer again even when there is output. Only counts are printed.
# Expects HUB_ROOT, the root of the checkout holding tools/hub-import.
hub_bank_setup() {
  local dir="${DECKCRAFT_HUB_BANK:-$HOME/Library/Application Support/DeckCraft/hub}"
  if [ "$dir" = none ]; then
    unset DECKCRAFT_HUB_BANK
    echo "building without the revision hub questions (DECKCRAFT_HUB_BANK=none)"
    return 0
  fi
  if [ ! -f "$dir/manifest.json" ] || [ "${HUB_IMPORT:-0}" = 1 ]; then
    echo "==> importing the Y11 revision hub questions into $dir (counts only)"
    if ! python3 -I "$HUB_ROOT/tools/hub-import/hub_import.py" --out "$dir"; then
      echo "the import failed; building without the revision hub questions" >&2
      unset DECKCRAFT_HUB_BANK
      return 0
    fi
  fi
  export DECKCRAFT_HUB_BANK="$dir"
  echo "baking in the revision hub questions from $dir: this build is for this Mac only"
}
