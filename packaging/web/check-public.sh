#!/usr/bin/env bash
# Check that a built web site is fit for the public: it carries none of a school's private
# material. The questions imported from the Y11 revision hub are the school's and an exam board's,
# so they belong only in a private build (deploy-private.sh). Used by package.sh; run by hand as
#
#   packaging/web/check-public.sh dist/web
#
# Fails (exit 1) when the site has the exam question library beside it (exam/), or when any file
# in it holds the hub importer's format mark (tools/hub-import/hub_import.py), which only an
# imported bank carries. Prints file names only, never their contents.
set -euo pipefail
site=${1:?usage: check-public.sh SITE_FOLDER}
[ -d "$site" ] || { echo "error: no site folder $site" >&2; exit 1; }
bad=0
if [ -e "$site/exam" ]; then
    echo "error: $site/exam is the private exam question library; the public site must not have it" >&2
    bad=1
fi
found=$(grep -rlF "deckcraft-hub-bank/1" "$site" 2>/dev/null || true)
if [ -n "$found" ]; then
    echo "error: these files carry imported revision hub questions (private builds only):" >&2
    while IFS= read -r f; do echo "  $f" >&2; done <<<"$found"
    bad=1
fi
[ "$bad" = 0 ] && echo "public site check: no private question banks in $site"
exit "$bad"
