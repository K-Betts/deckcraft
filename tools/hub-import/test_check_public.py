"""The public web site check refuses imported revision hub questions (made-up site folders).

    python3 -m unittest tools/hub-import/test_check_public.py
"""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHECK = ROOT / "packaging" / "web" / "check-public.sh"
sys.path.insert(0, str(Path(__file__).parent))
import hub_import  # noqa: E402


def check(site: Path) -> int:
    return subprocess.run(["bash", str(CHECK), str(site)], capture_output=True).returncode


class CheckPublicTests(unittest.TestCase):
    def test_a_clean_site_passes(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "index.html").write_text("<html></html>")
            self.assertEqual(check(Path(d)), 0)

    def test_a_site_with_an_imported_bank_built_in_fails(self):
        with tempfile.TemporaryDirectory() as d:
            # As build.rs bakes it: the bank's JSON as a string inside the school JSON, in the wasm.
            bank = json.dumps({"version": 1, "format": hub_import.FORMAT, "templates": []})
            (Path(d) / "app_bg.wasm").write_bytes(b"\0asm" + json.dumps({"hubBank": bank}).encode())
            self.assertEqual(check(Path(d)), 1)

    def test_an_app_with_a_bank_baked_into_its_binary_fails(self):
        with tempfile.TemporaryDirectory() as d:
            # As apps/deckcraft/build_hub.rs bakes it: the manifest's text inside the binary.
            macos = Path(d) / "DeckCraft.app" / "Contents" / "MacOS"
            macos.mkdir(parents=True)
            manifest = json.dumps({"format": hub_import.FORMAT, "label": "made up"}).encode()
            (macos / "DeckCraft").write_bytes(b"\xcf\xfa\xed\xfe\0\0" + manifest + b"\0\x89PNG")
            self.assertEqual(check(Path(d) / "DeckCraft.app"), 1)
            (macos / "DeckCraft").write_bytes(b"\xcf\xfa\xed\xfe\0\0 no questions here")
            self.assertEqual(check(Path(d) / "DeckCraft.app"), 0)

    def test_a_site_with_the_exam_library_beside_it_fails(self):
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "exam").mkdir()
            self.assertEqual(check(Path(d)), 1)


if __name__ == "__main__":
    unittest.main()
