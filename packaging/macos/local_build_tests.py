"""Tests for update-local.sh and local-build.sh: python3 packaging/macos/local_build_tests.py

Runs the real scripts in throwaway git repositories, with a stand-in package.sh that makes and
signs a tiny app instead of building DeckCraft. Needs macOS (codesign, ditto).
"""

import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent

# Signs as package.sh does, and records what the build would have seen.
PACKAGE_STUB = """#!/usr/bin/env bash
set -euo pipefail
printf '%s' "${CRAFT_FONTS_DIR:-unset}" >"$SEEN"
HERE="$(cd "$(dirname "$0")" && pwd)"
APP="$CARGO_TARGET_DIR/macos-package/DeckCraft.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp /usr/bin/true "$APP/Contents/MacOS/DeckCraft"
printf '%s' '<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>DeckCraft</string>
<key>CFBundleIdentifier</key><string>test.deckcraft</string></dict></plist>' >"$APP/Contents/Info.plist"
codesign --force --sign - --options runtime --entitlements "$HERE/entitlements.plist" "$APP"
"""


@unittest.skipUnless(sys.platform == "darwin", "needs codesign")
class LocalBuildTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.main = self.root / "projects" / "deckcraft"
        self.fonts = self.root / "projects" / "craft-fonts"
        self.installed = self.root / "installed"
        self.seen = self.root / "seen"
        stubs = self.root / "bin"
        for folder in (self.main / "packaging/macos", self.installed, stubs):
            folder.mkdir(parents=True)
        # The real script quits a running DeckCraft; the test must not.
        (stubs / "osascript").write_text("#!/bin/sh\nexit 0\n")
        (stubs / "osascript").chmod(0o755)
        self.env = {key: value for key, value in os.environ.items()
                    if key not in ("CRAFT_FONTS_DIR", "CARGO_TARGET_DIR", "MACOS_SIGN_IDENTITY")}
        self.env.update(PATH=f"{stubs}:{os.environ['PATH']}", INSTALL_DIR=str(self.installed),
                        DECKCRAFT_HUB_BANK="none", SEEN=str(self.seen))
        for name in ("update-local.sh", "local-build.sh", "hub-bank.sh", "entitlements.plist"):
            if (HERE / name).exists():
                shutil.copy(HERE / name, self.main / "packaging/macos" / name)
        package = self.main / "packaging/macos/package.sh"
        package.write_text(PACKAGE_STUB)
        package.chmod(0o755)
        self.git("init", "-q", "-b", "main")
        self.git("add", ".")
        self.git("commit", "-qm", "fixture")
        self.git("clone", "-q", "--bare", ".", str(self.root / "origin.git"))
        self.git("remote", "add", "origin", str(self.root / "origin.git"))

    def git(self, *args):
        subprocess.run(["git", "-c", "core.hooksPath=/dev/null", "-c", "commit.gpgsign=false",
                        "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", *args],
                       cwd=self.main, env=self.env, check=True, capture_output=True, timeout=30)

    def add_fonts(self, folder):
        (folder / "fonts").mkdir(parents=True)
        (folder / "fonts/manifest.txt").write_text("")

    def update(self, *args, checkout=None, **env):
        script = (checkout or self.main) / "packaging/macos/update-local.sh"
        return subprocess.run(["bash", str(script), *args], env={**self.env, **env}, cwd=self.root,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)

    def assert_updated_with(self, result, fonts):
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertEqual(self.seen.read_text(), str(fonts), result.stdout)

    def test_fonts_beside_the_main_checkout_reach_the_build(self):
        self.add_fonts(self.fonts)
        self.assert_updated_with(self.update(), self.fonts)

    def test_fonts_are_found_from_a_linked_worktree_elsewhere(self):
        self.add_fonts(self.fonts)
        worktree = self.root / "elsewhere" / "deep" / "wt"
        self.git("worktree", "add", "-q", "--detach", str(worktree))
        self.assert_updated_with(self.update(checkout=worktree), self.fonts)

    def test_an_existing_variable_wins(self):
        self.add_fonts(self.fonts)
        other = self.root / "other-fonts"
        self.add_fonts(other)
        self.assert_updated_with(self.update(CRAFT_FONTS_DIR=str(other)), other)

    def test_missing_fonts_stop_the_update_and_say_where(self):
        nowhere = self.root / "nowhere"
        for env, expected in (({}, self.main / "../craft-fonts"),
                              ({"CRAFT_FONTS_DIR": str(nowhere)}, nowhere)):
            result = self.update(**env)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn(f"craft-fonts not found at {expected}", result.stdout)
            self.assertFalse((self.installed / "DeckCraft.app").exists())

    def test_check_does_not_need_fonts(self):
        result = self.update("--check")
        self.assertEqual(result.returncode, 0, result.stdout)
        self.assertIn("update is available", result.stdout)

    def test_the_installed_app_verifies_and_is_up_to_date(self):
        self.add_fonts(self.fonts)
        result = self.update()
        self.assertEqual(result.returncode, 0, result.stdout)
        app = self.installed / "DeckCraft.app"
        verify = subprocess.run(["codesign", "--verify", "--deep", "--strict", str(app)],
                                capture_output=True, text=True)
        self.assertEqual(verify.returncode, 0, verify.stderr)
        self.assertIn("up to date", self.update("--check").stdout)
        details = subprocess.run(["codesign", "-dv", str(app)], capture_output=True, text=True)
        self.assertIn("runtime", details.stderr)


if __name__ == "__main__":
    unittest.main()
