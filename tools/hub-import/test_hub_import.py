"""Tests for hub_import.py on made-up folders (no real questions).

    python3 -m unittest tools/hub-import/test_hub_import.py
"""
import json
import sqlite3
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import hub_import  # noqa: E402

PNG = b"\x89PNG\r\n\x1a\n" + b"\0" * 32


def recipe(rid, code="A08", strand="algebra", **extra):
    q = {"id": rid, "skill": "Made-up skill", "skill_code": code, "strand": strand, "tier": "Higher",
         "difficulty": 3, "year": 11, "unit": "Made-up unit", "stem": "Work out $[[a]] + [[b]]$",
         "template": {"vars": [["a", {"int": [1, 9]}], ["b", {"int": [1, 9]}]], "calc": [["c", "a + b"]], "check": ["c == a + b"]},
         "parts": [{"label": "", "prompt": "", "answer": "[[c]]", "type": "numeric"}]}
    q.update(extra)
    return q


class Fixture:
    def __init__(self, root: Path):
        self.site, self.hub, self.out = root / "site", root / "hub", root / "out"
        (self.site / "data").mkdir(parents=True)
        (self.site / "content" / "skills").mkdir(parents=True)
        (self.site / "content" / "bank" / "images" / "exam").mkdir(parents=True)
        (self.hub / "exam-bank-incoming").mkdir(parents=True)
        (self.site / "content" / "skills" / "taxonomy.json").write_text(json.dumps(
            [{"id": "02_Algebra", "name": "Algebra", "skills": [{"id": "A08", "name": "Linear equations"}]}]))
        (self.site / "content" / "taxonomy.json").write_text(json.dumps(
            {"strands": [{"slug": "algebra", "label": "Algebra", "topics": [{"slug": "equations", "label": "Equations", "aliases": []}]}]}))
        self.db = sqlite3.connect(self.site / "data" / "app.db")
        self.db.execute("CREATE TABLE questions (id TEXT, skill_code TEXT, tier TEXT, dynamic INT, active INT, deleted INT, check_status TEXT, data TEXT)")

    def add(self, q, status="pass", tier="Higher", dynamic=1, active=1, deleted=0):
        self.db.execute("INSERT INTO questions VALUES (?,?,?,?,?,?,?,?)",
                        (q["id"], q.get("skill_code"), tier, dynamic, active, deleted, status, json.dumps(q)))
        self.db.commit()

    def exam(self, questions):
        (self.site / "content" / "bank" / "exam.json").write_text(json.dumps({"schema": "x", "questions": questions}))

    def picture(self, name):
        (self.site / "content" / "bank" / "images" / "exam" / name).write_bytes(PNG)


def exam_q(ref="EDEX-GCSE-1MA1-2019-JUN-1H", n=3, image=True, parts=None):
    return {"id": "x", "provider": "Board", "strand": "algebra", "topic": "equations", "tier": "Higher", "marks": 3,
            "image": f"bank/images/exam/{ref}-Q{n}.png" if image else "",
            "parts": parts or [{"label": "", "marks": 3, "answer": "7", "mark_scheme": {"answers": ["7"]}}],
            "paper": {"ref": ref, "question": n, "calculator": "non-calculator", "series": "Summer", "year": 2019, "type": "past_paper"}}


class ImportTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.f = Fixture(Path(self.tmp.name))

    def tearDown(self):
        self.f.db.close()
        self.tmp.cleanup()

    def run_import(self, out=True):
        return hub_import.run(self.f.site, self.f.hub, self.f.out if out else None)

    def test_only_checked_gcse_recipes_are_taken(self):
        self.f.add(recipe("r-pass"), "pass")
        self.f.add(recipe("r-warn"), "warn")
        self.f.add(recipe("r-fail"), "fail")
        self.f.add(recipe("r-unchecked"), None)
        self.f.add(recipe("r-ks3"), "pass", tier="KS3")
        self.f.add(recipe("r-hidden"), "pass", active=0)
        c = self.run_import()
        bank = json.loads((self.f.out / "questions.json").read_text())
        self.assertEqual({t["id"] for t in bank["templates"]}, {"r-pass", "r-warn"})
        self.assertEqual(c["templates"], 2)
        self.assertEqual(bank["format"], hub_import.FORMAT)

    def test_a_recipe_becomes_a_template_in_its_strand(self):
        self.f.add(recipe("r1", difficulty=5))
        self.run_import()
        t = json.loads((self.f.out / "questions.json").read_text())["templates"][0]
        self.assertEqual(t["topic"], "Algebra")
        self.assertEqual(t["difficulty"], 4)
        self.assertEqual(t["year"], "Y11")
        self.assertIn("Linear equations", t["keywords"])
        self.assertEqual(t["vars"][0][0], "a")
        self.assertIn("[[c]]", t["answer"])

    def test_parts_are_lettered_in_text_and_answer(self):
        parts = [{"label": "", "prompt": "Find $a$", "answer": "[[a]]"}, {"label": "", "prompt": "Find $b$", "answer": "[[b]]"}]
        self.f.add(recipe("r2", parts=parts))
        self.run_import()
        t = json.loads((self.f.out / "questions.json").read_text())["templates"][0]
        self.assertIn("(a) Find $a$", t["text"])
        self.assertIn("(b) [[b]]", t["answer"])

    def test_broken_recipes_are_counted_not_fatal(self):
        self.f.add({"id": "no-template", "stem": "x", "parts": [{"answer": "1"}]})
        self.f.add(recipe("no-answer", parts=[{"label": "", "prompt": ""}]))
        self.f.add(recipe("no-strand", code="", strand=""))
        self.f.add(recipe("unknown-skill", code="Z99", strand="number"))
        self.f.db.execute("INSERT INTO questions VALUES ('not-json','A08','Higher',1,1,0,'pass','{oops')")
        self.f.db.commit()
        c = self.run_import()
        self.assertEqual(c["templates"], 1)
        self.assertEqual(c["unmapped"], 1)
        self.assertEqual(sum(c["skipped"].values()), 4)

    def test_exam_questions_keep_their_picture_and_answers(self):
        self.f.exam([exam_q(), exam_q(n=4, image=False), exam_q(n=5)])
        self.f.picture("EDEX-GCSE-1MA1-2019-JUN-1H-Q3.png")
        c = self.run_import()
        self.assertEqual(c["exam"], 1)
        self.assertEqual(sum(c["examSkipped"].values()), 2)
        items = json.loads((self.f.out / "exam" / "items" / "exam" / "hub.json").read_text())["items"]
        it = items[0]
        self.assertEqual(it["id"], "exam-EDEX-GCSE-1MA1-2019-JUN-1H-Q3")
        self.assertEqual(it["exam"]["paper"], "1H")
        self.assertEqual(it["exam"]["strand"], "Algebra")
        self.assertEqual(it["answer"], "7")
        self.assertTrue((self.f.out / "exam" / "derived" / "exam_crops" / "EDEX-GCSE-1MA1-2019-JUN-1H-Q3.png").is_file())

    def test_a_paper_reference_cannot_leave_the_folder(self):
        item, why = hub_import.convert_exam(exam_q(ref="../../etc"), {}, {})
        self.assertIsNone(item)
        self.assertTrue(why)

    def test_reimport_removes_pictures_no_longer_in_the_bank(self):
        self.f.exam([exam_q()])
        self.f.picture("EDEX-GCSE-1MA1-2019-JUN-1H-Q3.png")
        self.run_import()
        self.f.exam([])
        self.run_import()
        self.assertEqual(list((self.f.out / "exam" / "derived" / "exam_crops").glob("*.png")), [])

    def test_incoming_recipes_are_counted_against_the_checked_bank(self):
        self.f.add(recipe("checked"))
        with zipfile.ZipFile(self.f.hub / "exam-bank-incoming" / "a.zip", "w") as z:
            z.writestr("one.json", json.dumps(recipe("checked")))
            z.writestr("two.jsonl", json.dumps(recipe("new-1")) + "\n" + json.dumps(recipe("new-2")))
            z.writestr("bad.json", "{nope")
        (self.f.hub / "exam-bank-incoming" / "broken.zip").write_bytes(b"not a zip")
        c = self.run_import()
        self.assertEqual(c["incoming"], {"recipes": 3, "unreadable": 2, "alreadyChecked": 1, "notCheckedYet": 2})
        ids = {t["id"] for t in json.loads((self.f.out / "questions.json").read_text())["templates"]}
        self.assertNotIn("new-1", ids)

    def test_dry_run_writes_nothing(self):
        self.f.add(recipe("r1"))
        c = self.run_import(out=False)
        self.assertEqual(c["templates"], 1)
        self.assertFalse(self.f.out.exists())

    def test_refuses_to_write_inside_a_git_repository(self):
        (Path(self.tmp.name) / ".git").mkdir()
        self.f.add(recipe("r1"))
        with self.assertRaises(SystemExit):
            self.run_import()

    def test_report_has_counts_only(self):
        self.f.add(recipe("r1", stem="SECRET STEM"))
        text = hub_import.report(self.run_import(out=False))
        self.assertNotIn("SECRET", text)
        self.assertIn("practice templates written: 1", text)


if __name__ == "__main__":
    unittest.main()
