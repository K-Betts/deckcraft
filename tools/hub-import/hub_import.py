#!/usr/bin/env python3
"""Import the Y11 revision hub's question banks into DeckCraft's formats, on this computer only.

The hub's practice questions are revision-site's recipes that passed its maths check
(`check_status` pass or warn, the gate the hub's own quiz export uses); its exam questions are
revision-site's exam bank (`content/bank/exam.json` and its pictures, made by
`tools/build_bank.py`). This tool reads them from their local folders and writes:

    OUT/questions.json             the practice questions as DeckCraft question templates
    OUT/manifest.json              where they came from, when, and the counts
    OUT/exam/items/exam/hub.json   the exam questions, in the Question Library's format
    OUT/exam/derived/exam_crops/   one picture per exam question (linked, or copied)

OUT defaults to DeckCraft's settings folder (`~/Library/Application Support/DeckCraft/hub`), which
is not in any git repository. Nothing here uses the network, and nothing is printed but counts:
the questions are the school's and the exam board's, never DeckCraft's, so they must never be
committed to DeckCraft or put in its public web build.

Recipes in the hub's `exam-bank-incoming/*.zip` are read in memory and only counted against the
checked bank: one not yet checked by revision-site is left out (maths must be right).

    python3 tools/hub-import/hub_import.py --dry-run     # counts only, writes nothing
    python3 tools/hub-import/hub_import.py              # write OUT

A private build bakes OUT into the app (DECKCRAFT_HUB_BANK; packaging/macos/install-local.sh and
packaging/web/deploy-private.sh run this first when OUT is empty). Standard library only.
"""
from __future__ import annotations

import argparse
import collections
import datetime
import json
import os
import re
import shutil
import sqlite3
import sys
import zipfile
from pathlib import Path

FORMAT = "deckcraft-hub-bank/1"
LABEL = "Y11 revision hub"
# The gate the hub's quiz export (y11-revision-hub/scripts/quizexp.py) uses: checked recipes for
# GCSE only. Key stage 3 is left to DeckCraft's own bank.
GATE_SQL = (
    "SELECT id, check_status, data FROM questions WHERE dynamic = 1 AND active = 1 AND deleted = 0 "
    "AND check_status IN ('pass', 'warn') AND COALESCE(tier, '') != 'KS3'"
)
# The department's strands, by the first letter of a skill code (N05, A12, ...).
STRANDS = {"N": "Number", "A": "Algebra", "R": "Ratio", "G": "Geometry", "P": "Probability", "S": "Statistics"}
STRAND_SLUGS = {"number": "Number", "algebra": "Algebra", "ratio": "Ratio", "geometry": "Geometry",
                "probability": "Probability", "statistics": "Statistics"}
# revision-site's difficulty is Sparx's 1-5; DeckCraft's is 1 support .. 4 exam style.
LEVEL = {1: 1, 2: 1, 3: 2, 4: 3, 5: 4}
TEMPLATE_KEYS = ("vars", "calc", "where", "check")
MAX_ZIP_MEMBER = 20 << 20
LETTERS = "abcdefghijklmnopqrstuvwxyz"


def home() -> Path:
    return Path.home()


def default_out() -> Path:
    return home() / "Library" / "Application Support" / "DeckCraft" / "hub"


# --------------------------------------------------------------------------- #
# Practice questions: revision-site recipes -> DeckCraft templates
# --------------------------------------------------------------------------- #
def skill_names(revision_site: Path) -> dict[str, str]:
    """Department skill code (N05) -> its name, from revision-site's skills taxonomy."""
    path = revision_site / "content" / "skills" / "taxonomy.json"
    try:
        strands = json.loads(path.read_text(encoding="utf-8"))
        return {s["id"]: s["name"] for strand in strands for s in strand.get("skills", [])}
    except (OSError, ValueError, KeyError, TypeError):
        return {}


def text_of(v) -> str:
    return v.strip() if isinstance(v, str) else ""


def part_label(p: dict, i: int, n: int) -> str:
    label = text_of(p.get("label")).strip("()")
    if label:
        return label
    return LETTERS[i] if n > 1 and i < len(LETTERS) else ""


def convert_recipe(q: dict, skills: dict[str, str]) -> tuple[dict | None, str, bool]:
    """(DeckCraft template or None, reason it was left out, whether it maps to a department skill)."""
    if not isinstance(q, dict):
        return None, "not a recipe", False
    rid, stem, tpl = text_of(q.get("id")), text_of(q.get("stem")), q.get("template")
    parts = [p for p in q.get("parts") or [] if isinstance(p, dict)]
    if not rid or not isinstance(tpl, dict) or not isinstance(tpl.get("vars"), list):
        return None, "no recipe (fixed question)", False
    if not parts:
        return None, "no answer", False
    code = text_of(q.get("skill_code"))
    topic = STRANDS.get(code[:1]) if code in skills else None
    mapped = topic is not None
    topic = topic or STRAND_SLUGS.get(text_of(q.get("strand")).lower())
    if not topic:
        return None, "no strand", False
    lines, answers = [stem] if stem else [], []
    for i, p in enumerate(parts):
        label = part_label(p, i, len(parts))
        prompt = text_of(p.get("prompt"))
        choices = [text_of(c) if isinstance(c, str) else str(c) for c in p.get("choices") or []]
        if choices:
            prompt = (prompt + " " if prompt else "") + "  ".join(f"({LETTERS[j].upper()}) {c}" for j, c in enumerate(choices[:26]))
        if prompt:
            lines.append(f"({label}) {prompt}" if label else prompt)
        ans = p.get("answer")
        ans = text_of(ans) if isinstance(ans, str) else ("" if ans is None else str(ans))
        if not ans:
            return None, "no answer", mapped
        answers.append(f"({label}) {ans}" if label else ans)
    text = "\n".join(lines).strip()
    if not text:
        return None, "no question text", mapped
    year = q.get("year")
    level = LEVEL.get(q.get("difficulty") if isinstance(q.get("difficulty"), int) else 0, 2)
    keywords = [k for k in q.get("keywords") or [] if isinstance(k, str)]
    if code in skills:
        keywords += [skills[code], code]
    tier = text_of(q.get("tier"))
    if tier in ("Foundation", "Higher"):
        keywords.append(tier.lower())
    out = {
        "id": rid,
        "topic": topic,
        "subtopic": text_of(q.get("skill")) or skills.get(code, ""),
        "difficulty": level,
        "keywords": list(dict.fromkeys(keywords)),
        "source": text_of(q.get("unit")),
        "year": f"Y{year}" if isinstance(year, int) and 7 <= year <= 13 else "",
        "text": text,
        "answer": "; ".join(answers),
    }
    for k in TEMPLATE_KEYS:
        if isinstance(tpl.get(k), list) and tpl[k]:
            out[k] = tpl[k]
    if isinstance(q.get("diagram"), dict):
        out["diagram"] = q["diagram"]
    return out, "", mapped


def checked_recipes(db: Path) -> list[dict]:
    """The recipes that passed revision-site's check, read from a read-only connection."""
    conn = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
    try:
        rows = conn.execute(GATE_SQL).fetchall()
    finally:
        conn.close()
    out = []
    for rid, _status, data in rows:
        try:
            q = json.loads(data)
        except (TypeError, ValueError):
            q = None
        if isinstance(q, dict):
            q["id"] = rid
            out.append(q)
        else:
            out.append({"id": rid})
    return out


def incoming_recipes(folder: Path) -> tuple[list[dict], int]:
    """Every recipe in the zips in `folder` (read in memory, never unpacked), and how many members
    could not be read as recipes."""
    found, bad = [], 0
    for z in sorted(folder.glob("*.zip")) if folder.is_dir() else []:
        try:
            with zipfile.ZipFile(z) as zf:
                for info in zf.infolist():
                    if info.is_dir() or not info.filename.lower().endswith((".json", ".jsonl")):
                        continue
                    if info.file_size > MAX_ZIP_MEMBER:
                        bad += 1
                        continue
                    try:
                        raw = zf.read(info).decode("utf-8")
                        if info.filename.lower().endswith(".jsonl"):
                            items = [json.loads(line) for line in raw.splitlines() if line.strip()]
                        else:
                            v = json.loads(raw)
                            items = v.get("questions", [v]) if isinstance(v, dict) else v if isinstance(v, list) else []
                    except (ValueError, UnicodeDecodeError, zipfile.BadZipFile, OSError):
                        bad += 1
                        continue
                    for it in items:
                        if isinstance(it, dict) and it.get("id") and it.get("template"):
                            found.append(it)
                        else:
                            bad += 1
        except (zipfile.BadZipFile, OSError):
            bad += 1
    return found, bad


# --------------------------------------------------------------------------- #
# Exam questions: revision-site's exam bank -> the Question Library's format
# --------------------------------------------------------------------------- #
def topic_labels(revision_site: Path) -> tuple[dict[str, str], dict[str, str]]:
    """(strand slug -> label, topic slug -> label) from revision-site's student taxonomy."""
    try:
        tax = json.loads((revision_site / "content" / "taxonomy.json").read_text(encoding="utf-8"))
        strands = {s["slug"]: s["label"] for s in tax["strands"]}
        topics = {t["slug"]: t["label"] for s in tax["strands"] for t in s["topics"]}
        return strands, topics
    except (OSError, ValueError, KeyError, TypeError):
        return {}, {}


def convert_exam(q: dict, strands: dict, topics: dict) -> tuple[dict | None, str]:
    """(Question Library item or None, reason it was left out). The picture is the item's `image`."""
    if not isinstance(q, dict):
        return None, "not a question"
    paper = q.get("paper") if isinstance(q.get("paper"), dict) else {}
    ref, num = text_of(paper.get("ref")), paper.get("question")
    if isinstance(num, str) and num.strip().isdigit():
        num = int(num.strip())
    if not ref or not isinstance(num, int) or num <= 0 or re.search(r"[/\\]|\.\.", ref):
        return None, "no paper or question number"
    if not text_of(q.get("image")):
        return None, "no picture"
    parts, answers = [], []
    for p in q.get("parts") or []:
        if not isinstance(p, dict):
            continue
        ms = p.get("mark_scheme") if isinstance(p.get("mark_scheme"), dict) else {}
        shown = [text_of(a) for a in ms.get("answers") or [] if text_of(a)] or [text_of(p.get("answer"))]
        ans = " or ".join(a for a in shown if a)
        parts.append({"label": text_of(p.get("label")), "text": "", "answer": ans,
                      "marks": p.get("marks") if isinstance(p.get("marks"), int) else None})
        answers.append(ans)
    pieces = ref.split("-")
    calc = text_of(paper.get("calculator"))
    item = {
        "kind": "question",
        "id": f"exam-{ref}-Q{num}",
        "tier": text_of(q.get("tier")),
        "text": "",
        "answer": answers[0] if len(parts) == 1 else "",
        "parts": parts if len(parts) > 1 else [],
        "status": "checked",
        "source": {"record": ref, "question": num},
        "exam": {
            "exam_board": text_of(q.get("provider")),
            "qual_code": pieces[2] if len(pieces) > 3 else "",
            "calculator": calc if calc in ("calculator", "non-calculator") else "",
            "total_marks": q.get("marks") if isinstance(q.get("marks"), int) else 0,
            "series": text_of(paper.get("series")),
            "year_sat": paper.get("year") if isinstance(paper.get("year"), int) else None,
            "paper": pieces[-1] if len(pieces) > 1 else "",
            "strand": strands.get(text_of(q.get("strand")), text_of(q.get("strand")).title()),
            "topic": topics.get(text_of(q.get("topic")), text_of(q.get("topic"))),
            "source_type": text_of(paper.get("type")),
        },
    }
    return item, ""


def place_picture(src: Path, dest: Path) -> None:
    """A hard link when the folders share a disk (no second copy), else a copy."""
    if dest.exists():
        if dest.stat().st_size == src.stat().st_size:
            return
        dest.unlink()
    try:
        os.link(src, dest)
    except OSError:
        shutil.copy2(src, dest)


# --------------------------------------------------------------------------- #
def in_git_repo(path: Path) -> bool:
    p = path.resolve()
    return any((d / ".git").exists() for d in [p, *p.parents])


def write_json(path: Path, value) -> None:
    tmp = path.with_suffix(path.suffix + ".part")
    tmp.write_text(json.dumps(value, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    tmp.replace(path)


def run(revision_site: Path, hub: Path, out: Path | None, db: Path | None = None) -> dict:
    """Import (or, with `out` None, only count). Returns the counts; never question text."""
    counts: dict = {"recipesChecked": 0, "templates": 0, "skipped": collections.Counter(), "unmapped": 0,
                    "byStrand": collections.Counter(), "incoming": {}, "exam": 0, "examSkipped": collections.Counter(),
                    "examByStrand": collections.Counter()}
    db = db or revision_site / "data" / "app.db"
    if not db.is_file():
        raise SystemExit(f"no recipe database in {revision_site} (expected data/app.db)")
    skills = skill_names(revision_site)
    recipes = checked_recipes(db)
    counts["recipesChecked"] = len(recipes)
    templates, seen = [], set()
    for q in recipes:
        t, why, mapped = convert_recipe(q, skills)
        if t is None:
            counts["skipped"][why] += 1
            continue
        if t["id"] in seen:
            counts["skipped"]["repeated id"] += 1
            continue
        seen.add(t["id"])
        counts["unmapped"] += 0 if mapped else 1
        counts["byStrand"][t["topic"]] += 1
        templates.append(t)
    counts["templates"] = len(templates)

    zips, bad = incoming_recipes(hub / "exam-bank-incoming")
    ids = {text_of(z.get("id")) for z in zips}
    counts["incoming"] = {"recipes": len(ids), "unreadable": bad, "alreadyChecked": len(ids & seen),
                          "notCheckedYet": len(ids - seen)}

    exam_items, pictures = [], []
    strands, topics = topic_labels(revision_site)
    bank_file = revision_site / "content" / "bank" / "exam.json"
    exam_seen = set()
    if bank_file.is_file():
        try:
            bundle = json.loads(bank_file.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            bundle = {}
        for q in bundle.get("questions", []) if isinstance(bundle, dict) else []:
            item, why = convert_exam(q, strands, topics)
            if item is None:
                counts["examSkipped"][why] += 1
                continue
            src = revision_site / "content" / text_of(q.get("image"))
            if not src.is_file() or src.suffix.lower() != ".png":
                counts["examSkipped"]["picture missing"] += 1
                continue
            if item["id"] in exam_seen:
                counts["examSkipped"]["repeated id"] += 1
                continue
            exam_seen.add(item["id"])
            exam_items.append(item)
            pictures.append((src, f"{item['source']['record']}-Q{item['source']['question']}.png"))
            counts["examByStrand"][item["exam"]["strand"] or "(none)"] += 1
    counts["exam"] = len(exam_items)

    if out is not None:
        if in_git_repo(out):
            raise SystemExit("refusing to write the imported questions inside a git repository: they must never be committed")
        crops = out / "exam" / "derived" / "exam_crops"
        items_dir = out / "exam" / "items" / "exam"
        crops.mkdir(parents=True, exist_ok=True)
        items_dir.mkdir(parents=True, exist_ok=True)
        wanted = set()
        for src, name in pictures:
            place_picture(src, crops / name)
            wanted.add(name)
        for old in crops.glob("*.png"):
            if old.name not in wanted:
                old.unlink()
        write_json(items_dir / "hub.json", {"schema": "maths-workspace.items/2", "items": exam_items})
        write_json(out / "questions.json", {"version": 1, "format": FORMAT,
                                            "note": f"Imported from the {LABEL}: checked recipes only.",
                                            "questions": [], "templates": templates})
        write_json(out / "manifest.json", {
            "format": FORMAT, "label": LABEL,
            "importedAt": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d %H:%M UTC"),
            "templates": len(templates), "exam": len(exam_items),
        })
    return counts


def report(c: dict) -> str:
    def counter(x):
        return ", ".join(f"{k} {v}" for k, v in sorted(x.items())) or "none"
    return "\n".join([
        f"checked recipes (pass or warn, GCSE): {c['recipesChecked']}",
        f"practice templates written: {c['templates']} (by strand: {counter(c['byStrand'])})",
        f"left out: {counter(c['skipped'])}",
        f"not mapped to a department skill (strand only): {c['unmapped']}",
        "incoming exam recipes: {recipes} (already in the checked bank {alreadyChecked}, not checked yet "
        "and left out {notCheckedYet}, unreadable {unreadable})".format(**c["incoming"]) if c["incoming"] else "",
        f"exam questions: {c['exam']} (by strand: {counter(c['examByStrand'])})",
        f"exam questions left out: {counter(c['examSkipped'])}",
    ])


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--revision-site", type=Path, default=home() / "Projects" / "work" / "revision-site")
    ap.add_argument("--hub", type=Path, default=home() / "Projects" / "work" / "y11-revision-hub")
    ap.add_argument("--out", type=Path, default=default_out())
    ap.add_argument("--db", type=Path, help="the recipe database (default: REVISION_SITE/data/app.db)")
    ap.add_argument("--dry-run", action="store_true", help="count only; write nothing")
    ap.add_argument("--json", action="store_true", help="print the counts as JSON")
    a = ap.parse_args(argv)
    counts = run(a.revision_site, a.hub, None if a.dry_run else a.out, a.db)
    print(json.dumps(counts) if a.json else report(counts))
    return 0


if __name__ == "__main__":
    sys.exit(main())
