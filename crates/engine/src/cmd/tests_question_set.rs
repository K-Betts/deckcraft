#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;

/// A made-up bank: two skills of number questions (support and core), one of fractions written
/// with `\frac`, and one whose questions need a figure (never offered for a set).
const BANK: &str = r#"{"version": 1, "templates": [
  {"id": "neg-s1", "topic": "Number", "subtopic": "Subtracting with negatives", "difficulty": 1,
   "vars": [["a", {"int": [-9, 9]}], ["b", {"int": [1, 9]}]], "calc": [["d", "a - b"]], "check": ["d + b == a"],
   "text": "$[[a]] - [[b]]$", "answer": "$[[d]]$"},
  {"id": "neg-c1", "topic": "Number", "subtopic": "Subtracting with negatives", "difficulty": 2,
   "vars": [["a", {"int": [-20, 20]}], ["b", {"int": [-12, -1]}]], "calc": [["d", "a - b"]], "check": ["d + b == a"],
   "text": "$[[a]] - ([[b]])$", "answer": "$[[d]]$"},
  {"id": "neg-c2", "topic": "Number", "subtopic": "Subtracting with negatives", "difficulty": 2,
   "vars": [["a", {"int": [-20, -1]}], ["b", {"int": [1, 15]}]], "calc": [["d", "a - b"]], "check": ["d + b == a"],
   "text": "$[[a]] - [[b]]$", "answer": "$[[d]]$"},
  {"id": "frac-c1", "topic": "Number", "subtopic": "Adding fractions", "difficulty": 2,
   "vars": [["b", {"int": [5, 12]}], ["a", {"int": [1, 4]}], ["c", {"int": [1, 4]}]], "calc": [["t", "a + c"]], "check": ["t - c == a"],
   "text": "Work out $\\frac{[[a]]}{[[b]]} + \\frac{[[c]]}{[[b]]}$", "answer": "$\\frac{[[t]]}{[[b]]}$"},
  {"id": "simp-c1", "topic": "Algebra", "subtopic": "Simplifying", "difficulty": 2,
   "vars": [["a", {"int": [2, 9]}], ["b", {"int": [2, 9]}]], "calc": [["c", "a + b"]], "check": ["c - b == a"],
   "text": "Simplify $[[a]]x + [[b]]x$", "answer": "$[[c]]x$"},
  {"id": "simp-c2", "topic": "Algebra", "subtopic": "Simplifying", "difficulty": 2,
   "vars": [["a", {"int": [2, 9]}], ["b", {"int": [2, 9]}]], "calc": [["c", "a * b"]], "check": ["c / b == a"],
   "text": "Simplify fully $[[a]]x \\times [[b]]$", "answer": "$[[c]]x$"},
  {"id": "fig-c1", "topic": "Geometry", "subtopic": "Angles on a line", "difficulty": 2,
   "vars": [["a", {"int": [20, 80]}]], "calc": [["x", "180 - a"]],
   "text": "Find x", "answer": "[[x]]", "diagram": {"kind": "angles-line", "angles": ["[[a]]", "x"]}}
]}"#;

const NEG: &str = "Number · Subtracting with negatives";
const FRAC: &str = "Number · Adding fractions";
const SIMP: &str = "Algebra · Simplifying";

fn session() -> Session {
    Session::with_new()
}

fn p(v: Value) -> Value {
    let mut v = v;
    v["bankJson"] = json!(BANK);
    v
}

fn state(s: &Session, i: usize) -> SetState {
    SetState::of(&s.doc().unwrap().doc.slides[i]).expect("a question set")
}

fn shown(s: &Session, i: usize) -> Vec<String> {
    shown_questions(&s.doc().unwrap().doc.slides[i])
}

fn insert(s: &mut Session, extra: Value) -> usize {
    let mut params = json!({"skill": NEG, "seed": 3});
    if let (Some(o), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    let r = s.execute("questions.insertSet", &p(params)).unwrap();
    r["index"].as_u64().unwrap() as usize
}

fn notes(s: &Session, i: usize) -> String {
    s.doc().unwrap().doc.slides[i].notes.paragraphs.iter().map(|p| p.text()).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_set_is_a_lettered_grid_of_its_skill_with_answers_in_the_notes_and_its_seeds_in_a_tag() {
    let mut s = session();
    let i = insert(&mut s, json!({}));
    let st = state(&s, i);
    assert_eq!(st.items.len(), DEFAULT_COUNT);
    assert_eq!(st.difficulty, 2, "core unless asked");
    assert!(st.items.iter().all(|it| it.template.starts_with("neg-c")), "only the skill's core types: {:?}", st.items);
    let qs = shown(&s, i);
    assert_eq!(qs.len(), DEFAULT_COUNT);
    let distinct: std::collections::HashSet<&String> = qs.iter().collect();
    assert_eq!(distinct.len(), qs.len(), "no question repeats: {qs:?}");
    let slide = &s.doc().unwrap().doc.slides[i];
    for want in ["Set question a)", "Set question l)"] {
        assert!(slide.shapes.iter().any(|sh| sh.name == want), "{want}");
    }
    let n = notes(&s, i);
    assert!(n.starts_with("Answers:") && n.contains("l) ") && n.contains("Subtracting with negatives (Core)"), "{n}");
    // Every answer in the notes is the template's own (checked) answer for the question shown.
    let bank = questions::parse(BANK).unwrap();
    let made = set_questions("t", &bank, &st).unwrap();
    for (k, q) in made.iter().enumerate() {
        assert!(n.contains(&format!("{} {}", letter(k), plain_answer(&q.answer))), "{k}: {n}");
    }
}

#[test]
fn a_fraction_stays_inside_its_line_as_an_inline_equation() {
    let mut s = session();
    let i = insert(&mut s, json!({"skill": FRAC, "count": 4, "title": "Fractions"}));
    let slide = &s.doc().unwrap().doc.slides[i];
    let q = slide.shapes.iter().find(|sh| sh.name == "Set question a)").unwrap();
    let body = q.text.as_ref().unwrap();
    assert_eq!(body.paragraphs.len(), 1, "words and fractions on one line");
    let runs = &body.paragraphs[0].runs;
    assert!(runs.iter().any(|r| matches!(r.kind, RunKind::Text) && r.text.contains("Work out")));
    assert!(
        runs.iter().any(|r| matches!(&r.kind, RunKind::Math { omml } if omml.contains("<m:f>") && !omml.contains("oMathPara"))),
        "a real fraction, inline"
    );
    assert_eq!(runs[0].text, "a)", "the letter leads the line");
}

#[test]
fn reroll_all_gives_new_questions_of_the_same_kinds_in_the_same_boxes_as_one_undo_step() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 6}));
    let before = state(&s, i);
    let before_text = shown(&s, i);
    let slides = s.doc().unwrap().doc.slides.len();
    // The teacher moves question c); a reroll keeps it there.
    let (id, moved) = {
        let sl = &s.doc().unwrap().doc.slides[i];
        let sh = sl.shapes.iter().find(|sh| sh.name == "Set question c)").unwrap();
        (sh.id.0, sh.xfrm.unwrap().y + 7.0)
    };
    s.execute("slide.go", &json!({"index": i})).unwrap();
    s.execute("shape.setBounds", &json!({"ids": [id], "y": moved})).unwrap();

    s.execute("questions.rerollAll", &p(json!({"index": i, "seed": 99}))).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides.len(), slides, "in place");
    let after = state(&s, i);
    let kinds = |st: &SetState| st.items.iter().map(|it| it.template.clone()).collect::<Vec<_>>();
    assert_eq!(kinds(&after), kinds(&before), "the same kinds of question");
    assert_ne!(shown(&s, i), before_text, "new numbers");
    let y = s.doc().unwrap().doc.slides[i].shapes.iter().find(|sh| sh.name == "Set question c)").unwrap().xfrm.unwrap().y;
    assert!((y - moved).abs() < 0.01, "the moved box stays where the teacher put it");

    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(shown(&s, i), before_text, "one undo brings the old questions back");
    assert_eq!(state(&s, i), before);
}

#[test]
fn reroll_one_changes_only_that_question() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 8}));
    let before = shown(&s, i);
    let r = s.execute("questions.rerollOne", &p(json!({"index": i, "item": 2, "seed": 5}))).unwrap();
    let after = shown(&s, i);
    assert_ne!(after[2], before[2]);
    assert_eq!(r["question"].as_str().map(|q| crate::latex::plain(q).replace(' ', "")), Some(after[2].replace(' ', "")));
    for k in (0..8).filter(|k| *k != 2) {
        assert_eq!(after[k], before[k], "question {k} stays");
    }
    assert!(!before.contains(&after[2]), "not a copy of another question on the slide");
    assert!(s.execute("questions.rerollOne", &p(json!({"index": i, "item": 8}))).is_err(), "there is no i)");
}

#[test]
fn options_change_the_count_level_and_skill_keeping_what_they_can() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 12}));
    let first = shown(&s, i);
    s.execute("questions.setOptions", &p(json!({"index": i, "count": 6}))).unwrap();
    assert_eq!(shown(&s, i), first[..6], "fewer keeps the first ones");
    s.execute("questions.setOptions", &p(json!({"index": i, "count": 9}))).unwrap();
    let grown = shown(&s, i);
    assert_eq!(grown.len(), 9);
    assert_eq!(grown[..6], first[..6]);

    s.execute("questions.setOptions", &p(json!({"index": i, "difficulty": 1}))).unwrap();
    assert!(state(&s, i).items.iter().all(|it| it.template == "neg-s1"), "support types");
    assert_eq!(state(&s, i).items.len(), 9);

    s.execute("questions.setOptions", &p(json!({"index": i, "skill": FRAC, "difficulty": 2}))).unwrap();
    let st = state(&s, i);
    assert!(st.items.iter().all(|it| it.template == "frac-c1"));
    assert_eq!(st.title, "Work out:", "a title the set chose follows the skill: here its shared instruction");

    // A level the skill does not have is refused and changes nothing.
    let before = state(&s, i);
    assert!(s.execute("questions.setOptions", &p(json!({"index": i, "difficulty": 3}))).is_err());
    assert_eq!(state(&s, i), before);
}

#[test]
fn an_answers_slide_follows_the_set_and_keeps_up_with_rerolls() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 4, "answers": true}));
    let answers_of = |s: &Session| {
        let sl = &s.doc().unwrap().doc.slides[i + 1];
        assert!(sl.tags.iter().any(|(k, _)| k == ANSWERS_TAG));
        sl.shapes.iter().filter(|sh| sh.name.starts_with(ANSWER_SHAPE)).count()
    };
    assert_eq!(answers_of(&s), 4);
    let slides = s.doc().unwrap().doc.slides.len();
    let bank = questions::parse(BANK).unwrap();
    s.execute("questions.rerollAll", &p(json!({"index": i, "seed": 11}))).unwrap();
    let want: Vec<String> = set_questions("t", &bank, &state(&s, i)).unwrap().iter().map(|q| crate::latex::plain(&q.answer)).collect();
    let got: Vec<String> = {
        let sl = &s.doc().unwrap().doc.slides[i + 1];
        let mut v: Vec<(String, String)> = sl
            .shapes
            .iter()
            .filter(|sh| sh.name.starts_with(ANSWER_SHAPE))
            .map(|sh| (sh.name.clone(), sh.text.as_ref().unwrap().paragraphs[0].text().split_once('\t').unwrap().1.to_string()))
            .collect();
        v.sort();
        v.into_iter().map(|(_, t)| t).collect()
    };
    assert_eq!(got.iter().map(|t| t.replace(' ', "")).collect::<Vec<_>>(), want.iter().map(|t| t.replace(' ', "")).collect::<Vec<_>>());
    assert_eq!(s.doc().unwrap().doc.slides.len(), slides);

    s.execute("questions.setOptions", &p(json!({"index": i, "answers": false}))).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides.len(), slides - 1, "the answers slide goes");
    assert!(notes(&s, i).starts_with("Answers:"), "the notes still have them");
}

#[test]
fn the_settings_survive_saving_as_pptx_and_a_reopened_set_can_be_rerolled() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 5, "columns": 1}));
    let before = state(&s, i);
    let bytes = crate::cmd::file::save_bytes(&s.doc().unwrap().doc, "pptx").unwrap();
    let back = deckcraft_pptx::import(&bytes).expect("reads back");
    let found = back.slides.iter().find_map(|sl| SetState::of(sl)).expect("the tag is kept");
    assert_eq!(found, before);
    let shapes =
        back.slides.iter().find(|sl| SetState::of(sl).is_some()).unwrap().shapes.iter().filter(|sh| sh.name.starts_with(QUESTION_SHAPE)).count();
    assert_eq!(shapes, 5, "the boxes keep their names");

    let mut s2 = session();
    let path = std::env::temp_dir().join(format!("deckcraft-qset-{}.pptx", std::process::id()));
    std::fs::write(&path, &bytes).unwrap();
    s2.execute("file.open", &json!({"path": path.to_string_lossy()})).unwrap();
    let j = s2.doc().unwrap().doc.slides.iter().position(|sl| SetState::of(sl).is_some()).unwrap();
    let old = shown(&s2, j);
    s2.execute("questions.rerollAll", &p(json!({"index": j, "seed": 4}))).unwrap();
    assert_ne!(shown(&s2, j), old);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_set_whose_settings_are_lost_can_be_made_into_a_new_set() {
    let mut s = session();
    let i = insert(&mut s, json!({"count": 4}));
    s.edit(|doc, _| {
        let sl = Arc::make_mut(&mut doc.slides[i]);
        for (k, v) in sl.tags.iter_mut() {
            if k == SET_TAG {
                *v = "{not json".into();
            }
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(kind_of(&s.doc().unwrap().doc.slides[i]), SlideKind::Broken);
    let e = s.execute("questions.rerollAll", &p(json!({"index": i}))).unwrap_err().to_string();
    assert!(e.contains("missing or damaged"), "{e}");
    let slides = s.doc().unwrap().doc.slides.len();
    s.execute("questions.insertSet", &p(json!({"skill": NEG, "replace": i, "count": 6}))).unwrap();
    assert_eq!(s.doc().unwrap().doc.slides.len(), slides, "replaced, not added");
    assert_eq!(state(&s, i).items.len(), 6);
}

#[test]
fn skills_list_only_what_a_set_can_hold_and_bad_requests_are_refused() {
    let mut s = session();
    let r = s.execute("questions.skills", &p(json!({}))).unwrap();
    let keys: Vec<&str> = r["skills"].as_array().unwrap().iter().filter_map(|k| k["key"].as_str()).collect();
    assert_eq!(keys, [NEG, FRAC, SIMP], "the figure question is left out");
    assert_eq!(r["skills"][0]["levels"], json!([1, 2, 0, 0]));
    let r = s.execute("questions.skills", &p(json!({"search": "fraction"}))).unwrap();
    assert_eq!(r["skills"].as_array().unwrap().len(), 1);

    for bad in [
        json!({"skill": NEG, "count": 3}),
        json!({"skill": NEG, "count": 13}),
        json!({"skill": NEG, "columns": 4}),
        json!({"skill": NEG, "difficulty": 9}),
        json!({"skill": "Geometry · Angles on a line"}),
        json!({"skill": "No such skill"}),
        json!({}),
    ] {
        assert!(s.execute("questions.insertSet", &p(bad.clone())).is_err(), "{bad}");
    }
    s.execute("slide.new", &json!({})).unwrap();
    assert!(s.execute("questions.rerollAll", &p(json!({}))).is_err(), "not a question set");
    let info = s.execute("questions.setInfo", &json!({})).unwrap();
    assert_eq!(info["kind"], "none");
}

#[test]
fn the_built_in_bank_makes_sets_too() {
    let mut s = session();
    let bank = s.question_bank().unwrap();
    let skill = set_skills(&bank).into_iter().find(|k| k.levels[1] > 0).expect("a skill with core questions");
    let r = s.execute("questions.insertSet", &json!({"skill": skill.key, "seed": 1})).unwrap();
    assert_eq!(r["count"], DEFAULT_COUNT as u64);
    let i = r["index"].as_u64().unwrap() as usize;
    assert_eq!(s.execute("questions.setInfo", &json!({"index": i})).unwrap()["kind"], "set");
}

#[test]
fn a_shared_instruction_becomes_the_title_and_leaves_the_questions() {
    let mut s = session();
    let i = insert(&mut s, json!({"skill": FRAC, "count": 6}));
    let st = state(&s, i);
    assert_eq!((st.title.as_str(), st.lead.as_deref()), ("Work out:", Some("Work out")));
    let shown = shown(&s, i);
    assert!(shown.iter().all(|q| !q.to_lowercase().contains("work out")), "{shown:?}");
    assert_eq!(st.full_text(&shown[0]), format!("Work out {}", shown[0]), "the pane's tooltip has the whole question");
    let n = notes(&s, i);
    assert!(n.lines().filter(|l| l.contains("(Work out")).count() == 6, "the notes keep the whole question: {n}");

    // A reroll keeps the title and the shorter questions.
    s.execute("questions.rerollAll", &p(json!({"index": i, "seed": 8}))).unwrap();
    assert!(shown_questions(&s.doc().unwrap().doc.slides[i]).iter().all(|q| !q.contains("Work out")));

    // A typed title without the instruction puts it back on every question.
    s.execute("questions.setOptions", &p(json!({"index": i, "title": "Fractions starter"}))).unwrap();
    assert_eq!(state(&s, i).lead, None);
    assert!(shown_questions(&s.doc().unwrap().doc.slides[i]).iter().all(|q| q.starts_with("Work out")));
}

#[test]
fn different_instructions_stay_on_their_questions() {
    let mut s = session();
    let i = insert(&mut s, json!({"skill": SIMP, "count": 4}));
    let st = state(&s, i);
    assert_eq!((st.title.as_str(), st.lead.as_deref()), ("Simplifying", None), "Simplify and Simplify fully differ");
    let shown = shown(&s, i);
    assert!(shown.iter().all(|q| q.starts_with("Simplify")), "{shown:?}");
}

#[test]
fn instructions_are_matched_whatever_their_case_and_punctuation() {
    assert_eq!(common_lead(["Work out: $3 + 4$", "work out $5$", "WORK OUT, $7$"]).as_deref(), Some("Work out"));
    assert_eq!(common_lead(["Work out $3$", "Calculate $4$"]), None, "mixed");
    assert_eq!(common_lead(["Simplify $3x + x$", "Simplify fully $6x/2$"]), None, "the longer phrase is its own");
    assert_eq!(split_lead("Workout $3$"), None, "a whole word only");
    assert_eq!(split_lead("Work out"), None, "nothing left to ask");
    assert_eq!(split_lead("Solve $2x = 6$"), Some(("Solve", "$2x = 6$")));
    // A rerolled question with another instruction keeps it.
    let st = SetState { lead: Some("Work out".into()), ..SetState::default() };
    assert_eq!(st.on_slide("work out: $1 + 2$"), "$1 + 2$");
    assert_eq!(st.on_slide("Calculate $1 + 2$"), "Calculate $1 + 2$");
    assert_eq!(st.full_text("Calculate 1 + 2"), "Calculate 1 + 2");
}
