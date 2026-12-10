//! Insert one of the Y11 revision hub's exam questions (see `crate::exam_library`), the only exam
//! questions DeckCraft has: they are baked into a school's private build (`crate::hub_bank`).
//!
//! `slide.hubExamQuestion` puts the question's picture on a new slide, with its answers in a box
//! that appears on a click in Slide Show, the answers in the speaker notes, and where the question
//! came from in small print at the bottom. It takes a question by id (the Question Library), or
//! picks one for a strand and skill (Insert › Exam Question), and can replace the slide it made
//! with another for the same skill.

use serde_json::{Value, json};

use super::exam::exam_layout;
use super::get_ready::{draw_shape, plain_answer, plain_layout_name, rich_text_box, set_rich_shape_text};
use super::{CommandSpec, bad, base64_encode, bool_param, cmd, has_doc, str_param, usize_param};
use crate::exam_library::{Item, Query, search};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "slide.hubExamQuestion",
        "Exam Question from the Revision Hub",
        ["Insert", "Slides From"],
        None,
        "{id?: a question id (exam-<paper>-Q<n>), strand?, skill?, tier?: Foundation|Higher, seed?: number (which of the matching questions), reroll?: bool (replace the current revision hub exam question slide), at?: slide index} → {index, question, marks, skill, strand}",
        has_doc,
        hub_question
    )]
}

/// The name of a slide made by `slide.hubExamQuestion`, so a reroll can find it again.
pub const HUB_EXAM_NAME: &str = "Exam Question (revision hub)";
/// What a teacher is told when this build has no exam questions.
pub const NO_EXAM: &str = "this copy of DeckCraft has no exam questions: they come from the Y11 revision hub and are built into a school's own copy";
const DIM: &str = "#6B7280";

/// Width and height in pixels of a PNG, from its header.
fn png_size(bytes: &[u8]) -> Option<(f64, f64)> {
    if bytes.len() < 24 || !bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return None;
    }
    let be = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((f64::from(be(16)), f64::from(be(20))))
}

/// The answers as lines: one per part that has one, or the question's own answer.
fn answer_lines(item: &Item) -> Vec<String> {
    let parts: Vec<String> = item
        .parts
        .iter()
        .filter(|p| !p.answer.trim().is_empty())
        .map(|p| format!("({}) {}", p.label.trim_matches(['(', ')']), p.answer.trim()))
        .collect();
    if !parts.is_empty() {
        parts
    } else if !item.answer.trim().is_empty() {
        vec![item.answer.trim().to_string()]
    } else {
        vec![]
    }
}

fn hub_question(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "slide.hubExamQuestion";
    let hub = s.hub_bank.clone().filter(|h| !h.exam.is_empty()).ok_or_else(|| bad(cmd, NO_EXAM))?;
    let text = |k: &str| str_param(p, k).map(str::trim).filter(|t| !t.is_empty()).map(String::from);
    let item: Item = match text("id") {
        Some(id) => hub.exam_item(&id).cloned().ok_or_else(|| bad(cmd, format!("no exam question {id}")))?,
        None => {
            let q = Query { strand: text("strand"), skill: text("skill"), tier: text("tier"), ..Query::default() };
            let hits = search(&hub.exam, &q, usize::MAX);
            if hits.is_empty() {
                return Err(bad(cmd, "no exam question for that strand and skill"));
            }
            let seed = p.get("seed").and_then(Value::as_u64).unwrap_or(0);
            let at = usize::try_from(seed % hits.len() as u64).unwrap_or(0);
            hub.exam[hits[at]].clone()
        }
    };
    let bytes = hub.pictures.get(&item.crop_name()).map_err(|e| {
        if e == crate::web_files::LOADING {
            bad(cmd, "the question's picture is still on its way; try again in a moment")
        } else {
            bad(cmd, format!("the question's picture cannot be read ({e})"))
        }
    })?;
    let (px, py) = png_size(&bytes).ok_or_else(|| bad(cmd, "the question's picture is not a PNG"))?;
    let answers = answer_lines(&item);

    // Where it goes: after the current slide, or in place of it on a reroll.
    let (cur, replace, layout_name) = {
        let st = s.doc()?;
        let cur = st.selection.slide;
        let slide = st.doc.slides.get(cur);
        let master = slide.and_then(|sl| st.doc.masters.iter().position(|m| m.layout(sl.layout).is_some())).unwrap_or(0);
        let replace = bool_param(p, "reroll").unwrap_or(false) && slide.is_some_and(|sl| sl.name == HUB_EXAM_NAME);
        (cur, replace, exam_layout(&st.doc, master).map(|l| l.name.clone()).unwrap_or_else(|| plain_layout_name(&st.doc, master)))
    };
    let at = if replace { cur } else { usize_param(p, "at").unwrap_or(cur + 1) };
    s.execute("slide.new", &json!({"layout": layout_name, "at": at}))?;
    let index = s.doc()?.selection.slide;
    s.execute("slide.rename", &json!({"name": HUB_EXAM_NAME, "index": index}))?;
    let (w, h) = {
        let d = &s.doc()?.doc;
        (d.slide_size.width.max(320.0), d.slide_size.height.max(240.0))
    };

    let margin = 32.0;
    let footer = 22.0;
    let gap = 12.0;
    let answers_h = if answers.is_empty() { 0.0 } else { (answers.len() as f64 * 30.0 + 16.0).min(h * 0.3) };
    let box_w = w - margin * 2.0;
    let box_h = h - margin * 2.0 - footer - if answers.is_empty() { 0.0 } else { answers_h + gap };
    // The picture fills the space, never wider than the slide and never stretched out of shape.
    let k = (box_w / px).min(box_h / py);
    let (pw, ph) = (px * k, py * k);
    let pic = s.execute(
        "insert.picture",
        &json!({"data": base64_encode(&bytes), "name": item.crop_name(), "rect": [margin + (box_w - pw) / 2.0, margin, pw, ph]}),
    )?;
    if let Some(pid) = pic.get("id").and_then(Value::as_u64) {
        s.execute("shape.rename", &json!({"id": pid, "name": "Question"}))?;
    }

    let mut hidden = None;
    if !answers.is_empty() {
        let y = margin + ph + gap;
        let b = draw_shape(s, "roundRect", [margin, y, box_w, answers_h], Some("#E3F4E8"), Some(("#2E7D4F", 1.5)))?;
        s.execute("shape.rename", &json!({"id": b, "name": "Answers"}))?;
        set_rich_shape_text(s, b, &answers.join("\n"), 16.0, "#14532D")?;
        hidden = Some(b);
    }
    let src =
        rich_text_box(s, &format!("{}. For school use only.", item.source_line()), [margin, h - margin - footer + 4.0, box_w, footer], 10.0, DIM)?;
    s.execute("shape.rename", &json!({"id": src, "name": "Source"}))?;
    if let Some(b) = hidden {
        s.execute("animation.add", &json!({"ids": [b], "effect": "appear", "start": "onClick"}))?;
    }

    let mut notes = String::from("Answers:\n");
    if answers.is_empty() {
        notes.push_str("(the revision hub has no mark-scheme answer for this question)\n");
    }
    for a in &answers {
        notes.push_str(&plain_answer(a));
        notes.push('\n');
    }
    if item.marks > 0 {
        notes.push_str(&format!("Total: {} mark{}\n", item.marks, if item.marks == 1 { "" } else { "s" }));
    }
    if !item.topic.is_empty() {
        notes.push_str(&format!("Skill: {}\n", item.topic));
    }
    notes.push_str(&item.source_line());
    s.execute("slide.notes", &json!({"text": notes}))?;
    if replace {
        s.execute("slide.delete", &json!({"index": index + 1}))?;
        s.execute("slide.go", &json!({"index": index}))?;
    }
    Ok(json!({"index": index, "question": item.id, "marks": item.marks, "skill": item.topic, "strand": item.strand}))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 40x20 pixel PNG, built by hand: header, a one-pixel-row image is not needed for sizing.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 2, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    #[test]
    fn sizes_are_read_safely() {
        assert_eq!(png_size(&png(40, 20)), Some((40.0, 20.0)));
        assert_eq!(png_size(b"nope"), None);
    }

    #[test]
    fn answers_come_by_part_or_as_one() {
        let mut it = Item::default();
        assert!(answer_lines(&it).is_empty());
        it.answer = "12".into();
        assert_eq!(answer_lines(&it), vec!["12"]);
        it.parts = vec![
            crate::exam_library::Part { label: "a".into(), answer: "x = 1".into(), ..Default::default() },
            crate::exam_library::Part { label: "(b)".into(), answer: " ".into(), ..Default::default() },
            crate::exam_library::Part { label: "c".into(), answer: "7".into(), ..Default::default() },
        ];
        assert_eq!(answer_lines(&it), vec!["(a) x = 1", "(c) 7"]);
    }

    /// The hub's exam questions built in code: two made-up questions (one skill each) with pictures
    /// of plain rectangles, the second one's picture missing unless `all_pictures`.
    fn hub(all_pictures: bool) -> (std::path::PathBuf, String) {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("deckcraft-hub-exam-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let q = |n: u32, parts: Value, topic: &str| {
            json!({"id": format!("exam-TEST-1H-Q{n}"), "kind": "question", "tier": "Higher", "status": "checked", "text": "",
                   "parts": parts, "answer": "", "source": {"record": "TEST-1H", "question": n},
                   "exam": {"exam_board": "Test board", "qual_code": "T1", "calculator": "calculator", "total_marks": 4, "series": "Summer",
                            "year_sat": 2020, "paper": "1H", "strand": "Algebra", "topic": topic, "source_type": "past_paper"}})
        };
        let file = json!({"schema": "maths-workspace.items/2", "items": [
            q(1, json!([{"label": "a", "text": "", "answer": "x = 2", "marks": 2}, {"label": "b", "text": "", "answer": "y = 3", "marks": 2}]), "Made-up skill"),
            q(2, json!([]), "Other skill"),
        ]});
        let img = image::RgbImage::from_pixel(300, 120, image::Rgb([240, 240, 240]));
        img.save(dir.join("TEST-1H-Q1.png")).unwrap();
        if all_pictures {
            img.save(dir.join("TEST-1H-Q2.png")).unwrap();
        }
        (dir, file.to_string())
    }

    fn session_with(all_pictures: bool) -> (Session, std::path::PathBuf) {
        let (dir, exam) = hub(all_pictures);
        let mut s = Session::with_new();
        s.execute("bank.hubLoad", &json!({"examJson": exam, "pictures": dir.to_string_lossy()})).unwrap();
        (s, dir)
    }

    fn notes_of(s: &Session, index: usize) -> String {
        let st = s.doc().unwrap();
        st.doc.slides[index].notes.paragraphs.iter().flat_map(|p| p.runs.iter().map(|r| r.text.clone())).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn a_hub_question_becomes_a_picture_slide_with_hidden_answers_and_notes() {
        let (mut s, dir) = session_with(true);
        let before = s.doc().unwrap().doc.slides.len();
        let r = s.execute("slide.hubExamQuestion", &json!({"id": "exam-TEST-1H-Q1"})).unwrap();
        assert_eq!((r["marks"].as_u64(), r["skill"].as_str()), (Some(4), Some("Made-up skill")));
        let st = s.doc().unwrap();
        assert_eq!(st.doc.slides.len(), before + 1);
        let index = r["index"].as_u64().unwrap() as usize;
        let slide = &st.doc.slides[index];
        assert_eq!(slide.name, HUB_EXAM_NAME);
        let names: Vec<&str> = slide.shapes.iter().map(|x| x.name.as_str()).collect();
        for want in ["Question", "Answers", "Source"] {
            assert!(names.contains(&want), "{want} in {names:?}");
        }
        let notes = notes_of(&s, index);
        assert!(
            notes.contains("(a) x = 2") && notes.contains("(b) y = 3") && notes.contains("Total: 4 marks") && notes.contains("Skill: Made-up skill"),
            "{notes}"
        );
        // One undo takes the whole slide away.
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc().unwrap().doc.slides.len(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_skill_picks_its_question_and_a_reroll_replaces_the_slide() {
        let (mut s, dir) = session_with(true);
        let r = s.execute("slide.hubExamQuestion", &json!({"skill": "other SKILL", "seed": 7})).unwrap();
        assert_eq!(r["question"], "exam-TEST-1H-Q2");
        let index = r["index"].as_u64().unwrap() as usize;
        assert!(notes_of(&s, index).contains("no mark-scheme answer"), "a question with no answers says so");
        assert!(s.doc().unwrap().doc.slides[index].shapes.iter().all(|x| x.name != "Answers"));
        let count = s.doc().unwrap().doc.slides.len();
        let again = s.execute("slide.hubExamQuestion", &json!({"strand": "Algebra", "skill": "Made-up skill", "reroll": true})).unwrap();
        assert_eq!(again["index"].as_u64(), Some(index as u64), "in place of the old slide");
        assert_eq!(s.doc().unwrap().doc.slides.len(), count);
        assert_eq!(again["question"], "exam-TEST-1H-Q1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_things_are_explained_and_nothing_is_added() {
        let mut bare = Session::with_new();
        let e = bare.execute("slide.hubExamQuestion", &json!({"id": "exam-TEST-1H-Q1"})).unwrap_err().to_string();
        assert!(e.contains("no exam questions"), "{e}");
        let (mut s, dir) = session_with(false);
        let before = s.doc().unwrap().doc.slides.len();
        let e = s.execute("slide.hubExamQuestion", &json!({"id": "exam-TEST-1H-Q2"})).unwrap_err().to_string();
        assert!(e.contains("picture"), "{e}");
        let e = s.execute("slide.hubExamQuestion", &json!({"id": "exam-TEST-1H-Q9"})).unwrap_err().to_string();
        assert!(e.contains("no exam question"), "{e}");
        assert!(s.execute("slide.hubExamQuestion", &json!({"skill": "No such skill"})).is_err());
        assert_eq!(s.doc().unwrap().doc.slides.len(), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
