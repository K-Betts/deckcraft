#!/usr/bin/env bash
# Publish the private web app as a copy of what the Mac app has now, to a server running
# serve-private.py (see docs/web-hosting.md). Run from anywhere in the repository:
#
#   packaging/web/deploy-private.sh user@pi-address
#   packaging/web/deploy-private.sh --local                # build only, into dist/web-private
#
# From the Mac app's settings folder (~/Library/Application Support/DeckCraft, or the folder
# given as a second argument) it builds in the curriculum, own questions, subject packs, Teacher
# Mode tools and lesson templates (apps/deckcraft-web/build.rs reads only those).
#
# The Y11 revision hub's practice and exam questions are baked in as in the Mac app
# (packaging/macos/hub-bank.sh: DECKCRAFT_HUB_BANK, by default the settings folder's hub/,
# importing them first if needed; DECKCRAFT_HUB_BANK=none leaves them out). The exam questions'
# pictures go beside the site in exam/derived/exam_crops/, behind the same password, fetched one
# at a time as they are shown. They are the only exam questions. Only counts are printed.
#
# The site lands in ~/deckcraft-web/site on the server; the server picks it up at once.
set -euo pipefail

usage="usage: deploy-private.sh user@host|--local [SETTINGS_FOLDER]"
host=${1:?$usage}
settings=${2:-"$HOME/Library/Application Support/DeckCraft"}
[ -f "$settings/ui.json" ] || { echo "no DeckCraft settings in $settings (expected ui.json there)" >&2; exit 1; }

root=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
out="$root/dist/web-private"

# shellcheck source=../macos/hub-bank.sh
. "$root/packaging/macos/hub-bank.sh"
if [ -z "${DECKCRAFT_HUB_BANK:-}" ] && [ "$settings" != "$HOME/Library/Application Support/DeckCraft" ]; then
    export DECKCRAFT_HUB_BANK="$settings/hub"
fi
HUB_ROOT="$root" hub_bank_setup

(cd "$root/apps/deckcraft-web" && DECKCRAFT_WEB_SCHOOL="$settings" trunk build --release --dist "$out")

crops="${DECKCRAFT_HUB_BANK:-}/exam/derived/exam_crops"
if [ -n "${DECKCRAFT_HUB_BANK:-}" ] && [ -d "$crops" ]; then
    mkdir -p "$out/exam/derived/exam_crops"
    rsync -a --delete --include='*.png' --include='*.PNG' --exclude='*' "$crops/" "$out/exam/derived/exam_crops/"
    echo "revision hub exam pictures: $(find "$out/exam/derived/exam_crops" -name '*.png' | wc -l | tr -d ' ')"
fi

# The staff question-bank page (/bank/): the built-in bank with one worked example each.
(cd "$root" && cargo build -q -p deckcraft-cli)
python3 "$root/packaging/web/make_catalog.py" "$root/target/debug/deckcraft-cli" "$root/assets/questions" "$out/bank-catalog.json"

# The department's curriculum, for the curriculum tagging tab on the question bank page. It is the
# school's own material, so it sits behind the same staff password as everything else here.
python3 - "$settings/ui.json" "$out/curriculum.json" <<'PY'
import json, sys
text = json.load(open(sys.argv[1])).get("curriculum", "")
if text.strip():
    open(sys.argv[2], "w", encoding="utf-8").write(text)
    print("curriculum for the tagging tab: published")
else:
    print("no curriculum in the Mac app's settings: the tagging tab will be empty")
PY

# Compressed copies for the server to send to browsers that accept gzip (most of the download).
(cd "$out" && for f in *.wasm *.js index.html; do if [ -f "$f" ]; then gzip -kf9 "$f"; fi; done)

if [ "$host" = --local ]; then
    echo "Built in $out (not published). Try it: python3 -m http.server 8765 --directory $out (then http://localhost:8765/)"
    exit 0
fi
ssh "$host" 'mkdir -p ~/deckcraft-web/site'
rsync -a --delete "$out/" "$host:deckcraft-web/site/"
rsync -a "$root/packaging/web/serve-private.py" "$root/packaging/web/bank_portal.py" "$root/packaging/web/bank_page.html" "$root/packaging/web/bank_taxonomy.json" "$host:deckcraft-web/"
echo "Published to $host:~/deckcraft-web/site"
