#!/usr/bin/env bash
# Check that a built web site, or a built app, is fit for the public: it carries none of a school's
# private material. The Y11 revision hub's questions are the school's and an exam board's, so
# they belong only in a private build (deploy-private.sh, install-local.sh). Used by
# packaging/web/package.sh and packaging/macos/package.sh; run by hand as
#
#   packaging/web/check-public.sh dist/web
#   packaging/web/check-public.sh target/macos-package/DeckCraft.app
#
# Fails (exit 1) when the site has the exam pictures beside it (exam/), or when any file in it
# (the app's binary included) holds the hub importer's format mark (tools/hub-import/hub_import.py),
# which every baked bank carries. Prints file names only, never their contents.
set -euo pipefail
site=${1:?usage: check-public.sh SITE_FOLDER}
[ -e "$site" ] || { echo "error: no site folder or app $site" >&2; exit 1; }
bad=0
if [ -e "$site/exam" ]; then
    echo "error: $site/exam holds the revision hub's exam pictures; the public site must not have them" >&2
    bad=1
fi
found=$(grep -rlaF "deckcraft-hub-bank/1" "$site" 2>/dev/null || true)
if [ -n "$found" ]; then
    echo "error: these files carry the revision hub's questions (private builds only):" >&2
    while IFS= read -r f; do echo "  $f" >&2; done <<<"$found"
    bad=1
fi
[ "$bad" = 0 ] && echo "public site check: no private question banks in $site"
exit "$bad"
