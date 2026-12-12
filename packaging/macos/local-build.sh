# shellcheck shell=bash
# Sourced by install-local.sh and update-local.sh.
#
# craft_fonts_setup CHECKOUT: export CRAFT_FONTS_DIR as an absolute path, so that the build and
# package.sh (which copies the font licences into the app) both see it. An existing CRAFT_FONTS_DIR
# wins; otherwise it is the craft-fonts checkout next to the main checkout of CHECKOUT's repository.
# .cargo/config.toml's relative ../craft-fonts is not enough: it misses from a worktree (such as
# update-local.sh's temporary one), and only cargo sees it. Fails when there are no fonts there.
craft_fonts_setup() {
  local dir="${CRAFT_FONTS_DIR:-}" main
  if [ -z "$dir" ]; then
    # The first worktree listed is the main checkout, wherever CHECKOUT is.
    main="$(git -C "$1" worktree list --porcelain | sed -n '1s/^worktree //p')"
    dir="${main:-$1}/../craft-fonts"
  fi
  if [ ! -f "$dir/fonts/manifest.txt" ]; then
    echo "error: craft-fonts not found at $dir (no fonts/manifest.txt); the app would be built without its fonts." >&2
    echo "Clone https://github.com/storytold/craft-fonts next to the main DeckCraft checkout, or set CRAFT_FONTS_DIR." >&2
    return 1
  fi
  CRAFT_FONTS_DIR="$(cd "$dir" && pwd)"
  export CRAFT_FONTS_DIR
  echo "fonts: $CRAFT_FONTS_DIR"
}
