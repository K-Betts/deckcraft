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
    for want in ["Set question a)", "Set question h)"] {
        assert!(slide.shapes.iter().any(|sh| sh.name == want), "{want}");
    }
    let n = notes(&s, i);
    assert!(n.starts_with("Answers:") && n.contains("h) ") && n.contains("Subtracting with negatives (Core)"), "{n}");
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

/// Reads `\frac{n}{d}`, `w\frac{n}{d}` or a whole number (an answer) as numerator and denominator.
fn rational(t: &str) -> (i64, i64) {
    let t = t.trim().trim_matches('$').trim();
    let num = |s: &str| s.trim().parse::<i64>().unwrap_or_else(|_| panic!("not a number: {s:?} in {t:?}"));
    match t.find("\\frac{") {
        None => (num(t), 1),
        Some(at) => {
            let whole = if at == 0 { 0 } else { num(&t[..at]) };
            let rest = &t[at + 6..];
            let (n, rest) = rest.split_once("}{").unwrap();
            let d = rest.trim_end_matches('}');
            let (n, d) = (num(n), num(d));
            (whole * d + n, d)
        }
    }
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

/// The finer adding-fractions skills: every question made over many seeds has the right answer,
/// in its simplest form, and keeps its skill's rule about the denominators.
#[test]
fn the_adding_fractions_steps_give_right_simplified_answers_and_keep_their_denominator_rule() {
    let bank = Session::with_new().question_bank().unwrap();
    let ids: Vec<&crate::template::Template> = bank.templates.iter().filter(|t| t.id.starts_with("y7s3-add-")).collect();
    assert_eq!(ids.len(), 12, "three skills at support, core, stretch and exam style");
    for t in ids {
        for seed in 0..400u64 {
            let q = t.instantiate(seed.wrapping_mul(2_654_435_761)).unwrap();
            let parts: Vec<&str> = q.text.split('$').collect();
            let ((a, p), (b, qd)) = (rational(parts[1]), rational(parts[3]));
            let minus = parts[2].contains('−') || parts[2].contains('-');
            let (n, d) = if minus { (a * qd - b * p, p * qd) } else { (a * qd + b * p, p * qd) };
            let g = gcd(n, d);
            let want = (n / g, d / g);
            let (an, ad) = rational(&q.answer);
            assert_eq!((an, ad), want, "{}: {} = {}", t.id, q.text, q.answer);
            assert_eq!(gcd(an, ad), 1, "{} simplest form: {}", t.id, q.answer);
            assert!(an > 0, "{}: a positive answer: {}", t.id, q.answer);
            if q.answer.contains("\\frac") && !q.answer.trim_start_matches('$').starts_with("\\frac") {
                let frac_part = q.answer.split("\\frac{").nth(1).unwrap();
                let (fn_, fd) = frac_part.trim_end_matches(['}', '$']).split_once("}{").unwrap();
                assert!(fn_.parse::<i64>().unwrap() < fd.parse::<i64>().unwrap(), "a proper mixed number: {}", q.answer);
            }
            assert!(gcd(a, p) == 1 && gcd(b, qd) == 1, "{}: fractions in lowest terms: {}", t.id, q.text);
            let (lo, hi) = (p.min(qd), p.max(qd));
            if t.id.contains("same") {
                assert_eq!(p, qd, "{}", q.text);
            } else if t.id.contains("multiple") {
                assert!(lo != hi && hi % lo == 0, "one denominator a multiple of the other: {}", q.text);
            } else {
                assert!(hi % lo != 0, "neither denominator a multiple of the other: {}", q.text);
            }
        }
    }
}

#[test]
fn typing_a_skill_finds_it_and_a_fraction_example_finds_the_related_denominators() {
    let s = Session::with_new();
    let bank = s.question_bank().unwrap();
    let top = |q: &str| search_skills(&bank, q, 5).into_iter().map(|h| h.skill.name).collect::<Vec<_>>();
    assert_eq!(top("add fractions same denominator").first().map(String::as_str), Some("Add fractions with the same denominator"));
    assert_eq!(top("adding fractions with the same denom").first().map(String::as_str), Some("Add fractions with the same denominator"));
    assert_eq!(top("1/3 and 1/6").first().map(String::as_str), Some("Add fractions where one denominator is a multiple of the other"));
    assert_eq!(
        top("add fractions like 1/3 and 1/6").first().map(String::as_str),
        Some("Add fractions where one denominator is a multiple of the other")
    );
    assert_eq!(top("2/7 + 3/7").first().map(String::as_str), Some("Add fractions with the same denominator"));
    assert_eq!(
        top("add fractions denominators with a multiple of each other").first().map(String::as_str),
        Some("Add fractions where one denominator is a multiple of the other")
    );
    assert_eq!(top("sum of 2/5 and 1/3").first().map(String::as_str), Some("Add fractions with different denominators"));
    assert!(top("zzqx").is_empty());
}

#[test]
fn insert_set_can_take_the_words_a_teacher_types() {
    let mut s = session();
    let r = s.execute("questions.insertSet", &json!({"search": "add fractions 1/3 and 1/6", "count": 4, "seed": 2})).unwrap();
    let i = r["index"].as_u64().unwrap() as usize;
    let st = state(&s, i);
    assert!(st.items.iter().all(|it| it.template.starts_with("y7s3-add-multiple")), "{:?}", st.items);
    assert!(s.execute("questions.insertSet", &json!({"search": "zzqx"})).is_err());
}

/// The ids of the answer boxes on a set's slide, a) first, and the shapes its click animations
/// show, in order.
fn answers_and_clicks(s: &Session, i: usize) -> (Vec<u32>, Vec<u32>) {
    let sl = &s.doc().unwrap().doc.slides[i];
    let mut answers: Vec<(&str, u32)> =
        sl.shapes.iter().filter(|sh| sh.name.starts_with(ANSWER_ON_SLIDE)).map(|sh| (sh.name.as_str(), sh.id.0)).collect();
    answers.sort();
    let clicks = sl.animations.iter().filter(|a| a.start == deckcraft_model::AnimStart::OnClick).map(|a| a.shape.0).collect();
    (answers.into_iter().map(|(_, id)| id).collect(), clicks)
}

#[test]
fn each_answer_sits_below_its_question_and_appears_on_a_click_in_order() {
    let mut s = session();
    let i = insert(&mut s, json!({"skill": FRAC, "count": 6}));
    let (answers, clicks) = answers_and_clicks(&s, i);
    assert_eq!(answers.len(), 6);
    assert_eq!(clicks, answers, "one click per answer, a) first");
    let sl = s.doc().unwrap().doc.slides[i].clone();
    let bank = questions::parse(BANK).unwrap();
    let made = set_questions("t", &bank, &state(&s, i)).unwrap();
    for (k, q) in made.iter().enumerate() {
        let qb = sl.shapes.iter().find(|sh| sh.name == format!("{QUESTION_SHAPE}{}", letter(k))).unwrap();
        let ab = sl.shapes.iter().find(|sh| sh.name == format!("{ANSWER_ON_SLIDE}{}", letter(k))).unwrap();
        let (qx, ax) = (qb.xfrm.unwrap(), ab.xfrm.unwrap());
        // The answer sits on the line below its question, lined up with the question's text
        // (not its letter), and the question keeps to one line when it fits the cell.
        assert!(ax.y >= qx.y + qx.h - 0.5, "{k}: the answer is below the question");
        assert!(ax.x > qx.x && ax.x < qx.x + qx.w * 0.5, "{k}: the answer lines up under the question's text");
        assert_ne!(qb.text.as_ref().unwrap().body.wrap, Some(true), "{k}: a short question is not squeezed onto two lines");
        let text = ab.text.as_ref().unwrap().paragraphs[0].text();
        assert!(text.starts_with("= "), "{k}: {text}");
        assert_eq!(answer_after(&q.text, &q.answer), format!("= {}", q.answer));
    }
    // A reroll keeps the same boxes, so the animations stay; one Undo brings all back.
    let before = shown(&s, i);
    s.execute("questions.rerollAll", &p(json!({"index": i, "seed": 41}))).unwrap();
    assert_ne!(shown(&s, i), before);
    assert_eq!(answers_and_clicks(&s, i), (answers.clone(), answers.clone()));
    s.execute("questions.rerollOne", &p(json!({"index": i, "item": 3, "seed": 5}))).unwrap();
    assert_eq!(answers_and_clicks(&s, i).1, answers);
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(shown(&s, i), before);

    // The click animations are kept in the .pptx.
    let bytes = crate::cmd::file::save_bytes(&s.doc().unwrap().doc, "pptx").unwrap();
    let back = deckcraft_pptx::import(&bytes).unwrap();
    let sl = back.slides.iter().find(|sl| SetState::of(sl).is_some()).unwrap();
    assert_eq!(sl.animations.iter().filter(|a| a.start == deckcraft_model::AnimStart::OnClick).count(), 6);
}

#[test]
fn the_answer_follows_the_question_as_a_sum_or_a_statement() {
    assert_eq!(answer_after("$3 - 5$", "$-2$"), "= $-2$");
    assert_eq!(answer_after("Work out $1 + 2$", "$3$"), "= $3$");
    assert_eq!(answer_after("Solve $2x = 6$", "$x = 3$"), "$x = 3$");
    assert_eq!(answer_after("Simplify $2x + 3x$", "$5x$"), "= $5x$");
    assert_eq!(answer_after("Write 0.5 as a fraction", "$\\frac{1}{2}$"), "$\\frac{1}{2}$");
}

#[test]
fn a_mixed_number_in_the_notes_keeps_its_whole_part_apart() {
    assert_eq!(notes_text("$1\\frac{1}{4}$"), "1 1/4");
    assert_eq!(notes_text("$\\frac{9}{16}$"), "9/16");
    assert_eq!(notes_text("$12\\frac{3}{5}$"), "12 3/5");
}
