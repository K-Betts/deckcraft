//! Practice and example slides whose questions can be made again while presenting.
//!
//! `slide.practice` puts questions made from question templates (`crate::template`) on a slide:
//! one large question (`mode: "example"`, a worked example with its answer on click) or a grid of
//! up to [`MAX_QUESTIONS`] (`mode: "practice"`). The slide remembers which question types it was
//! made from in a slide tag ([`PRACTICE_TAG`], kept when saved as .pptx), so a teacher can ask for
//! new numbers (`reroll`) or more questions of the same types (`more`) in the editor or while
//! presenting. Only questions and answers go on the slide; the answers also go in the notes.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::get_ready::{bank_from, draw_card, edit_runs, plain_answer};
use super::{CommandSpec, bad, bool_param, cmd, has_doc, opt_usize_param, str_param, usize_param};
use crate::questions::{self, Filter, Question};
use crate::{Result, Session};

const CMD: &str = "slide.practice";
/// The slide tag holding what the slide was made from (JSON, see [`State`]).
pub const PRACTICE_TAG: &str = "deckcraft.practice";
/// The most questions one practice slide holds (a 4 × 4 grid).
pub const MAX_QUESTIONS: usize = 16;
/// How many question types one slide may draw from.
const MAX_TYPES: usize = 12;
/// Tries to find numbers that give a question not already on the slide.
const FRESH_TRIES: u64 = 25;

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "slide.practice",
        "Practice Questions",
        ["Insert", "Slides From"],
        None,
        "{mode?: practice|example (default practice: a grid of questions; example: one large question), types?: [template id] (the question types, used in turn), skill?: a skill key (see the skill picker), topic?, search?: words to find, year?: Y7.., difficulty?: 1-4 (the types are every template that matches, when `types` is absent), count?: 1-16 (default 6; example: 1), title?: text, seed?: number, reroll?: bool (new numbers for the practice slide at `index`), more?: 1-16 (add this many questions of the same types to the practice slide at `index`), index?: the practice slide to reroll or add to (default: the current slide), bank?: path to a question bank, bankJson?: a question bank as JSON text (default: the built-in one), at?: index for a new slide} → {index, questions: [ids], count, full}",
        has_doc,
        practice
    )]
}

/// What a practice slide was made from, kept in its [`PRACTICE_TAG`].
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct State {
    pub mode: String,
    /// The template ids the questions are made from, in turn.
    pub types: Vec<String>,
    pub title: String,
    pub questions: Vec<Question>,
}

impl State {
    /// The practice state of a slide, when it is a practice slide.
    pub fn of(slide: &deckcraft_model::Slide) -> Option<State> {
        let (_, v) = slide.tags.iter().find(|(k, _)| k == PRACTICE_TAG)?;
        serde_json::from_str(v).ok()
    }

    /// True for a one-question example slide.
    pub fn is_example(&self) -> bool {
        self.mode == "example"
    }

    /// True when no more questions fit.
    pub fn is_full(&self) -> bool {
        self.is_example() || self.questions.len() >= MAX_QUESTIONS
    }
}

fn practice(s: &mut Session, p: &Value) -> Result<Value> {
    let bank = bank_from(s, p, CMD)?;
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or(0);
    let reroll = bool_param(p, "reroll").unwrap_or(false);
    let more = match p.get("more") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .filter(|n| (1..=MAX_QUESTIONS).contains(n))
                .ok_or_else(|| bad(CMD, "`more` must be 1 to 16"))?,
        ),
    };

    // Rerolling or adding to a slide starts from what that slide was made from.
    let target = opt_usize_param(p, "index", CMD)?;
    let existing = if reroll || more.is_some() {
        let st = s.doc()?;
        let i = target.unwrap_or(st.selection.slide);
        let slide = st.doc.slides.get(i).ok_or_else(|| bad(CMD, "no such slide"))?;
        Some((i, State::of(slide).ok_or_else(|| bad(CMD, "that slide is not a practice slide"))?))
    } else {
        None
    };

    let (state, replace) = match existing {
        Some((i, old)) => {
            let types = old.types.clone();
            let templates = templates_named(&bank, &types)?;
            let questions = match more {
                Some(n) => {
                    if old.is_example() {
                        return Err(bad(CMD, "an example slide holds one question; ask for new numbers instead"));
                    }
                    let room = MAX_QUESTIONS.saturating_sub(old.questions.len());
                    if room == 0 {
                        return Err(bad(CMD, format!("this slide is full: {MAX_QUESTIONS} questions is the most that fit")));
                    }
                    let mut qs = old.questions.clone();
                    let start = qs.len();
                    let made = make_questions(&templates, start, n.min(room), seed, &qs)?;
                    qs.extend(made);
                    qs
                }
                None => make_questions(&templates, 0, old.questions.len().max(1), seed, &[])?,
            };
            (State { questions, ..old }, Some(i))
        }
        None => {
            let mode = match str_param(p, "mode").unwrap_or("practice") {
                "practice" => "practice",
                "example" => "example",
                other => return Err(bad(CMD, format!("`mode` must be practice or example, not {other}"))),
            };
            let count = match (mode, usize_param(p, "count")) {
                ("example", _) => 1,
                (_, Some(n)) if (1..=MAX_QUESTIONS).contains(&n) => n,
                (_, Some(_)) => return Err(bad(CMD, "`count` must be 1 to 16")),
                (_, None) => 6,
            };
            let templates = match p.get("types") {
                Some(list) => {
                    let ids: Vec<String> = list
                        .as_array()
                        .ok_or_else(|| bad(CMD, "`types` must be a list of template ids"))?
                        .iter()
                        .map(|v| v.as_str().map(str::to_string).ok_or_else(|| bad(CMD, "`types` must be a list of template ids")))
                        .collect::<Result<_>>()?;
                    templates_named(&bank, &ids)?
                }
                None => templates_matching(&bank, &filter_from(p)?, seed)?,
            };
            let questions = make_questions(&templates, 0, count, seed, &[])?;
            let default_title = if mode == "example" { "Example" } else { "Practice" };
            let title = str_param(p, "title").map(|t| t.chars().take(80).collect()).unwrap_or_else(|| default_title.to_string());
            let types = templates.iter().map(|t| t.id.clone()).collect();
            (State { mode: mode.to_string(), types, title, questions }, None)
        }
    };

    let at = match replace {
        Some(i) => i,
        None => usize_param(p, "at").unwrap_or(s.doc()?.selection.slide + 1),
    };
    let index = draw_slide(s, &state, at)?;
    if let Some(i) = replace {
        // The new slide went in before the old one, which is now just after it.
        s.execute("slide.delete", &json!({"index": i + 1}))?;
        s.execute("slide.go", &json!({"index": index}))?;
    }
    let ids: Vec<&str> = state.questions.iter().map(|q| q.id.as_str()).collect();
    Ok(json!({"index": index, "questions": ids, "count": state.questions.len(), "full": state.is_full()}))
}

/// The filter a new slide's types are chosen by.
fn filter_from(p: &Value) -> Result<Filter> {
    let difficulty = match p.get("difficulty") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_u64()
                .and_then(|d| u8::try_from(d).ok())
                .filter(|d| questions::DIFFICULTIES.contains(d))
                .ok_or_else(|| bad(CMD, "`difficulty` must be 1 to 4"))?,
        ),
    };
    let f = Filter {
        topic: str_param(p, "topic").map(str::to_string),
        difficulty,
        skill: str_param(p, "skill").map(str::to_string),
        year: str_param(p, "year").map(str::to_string),
        query: str_param(p, "search").map(str::to_string),
    };
    if f.topic.is_none() && f.skill.is_none() && f.query.is_none() {
        return Err(bad(CMD, "say which questions: `types`, or a `skill`, `topic` or `search`"));
    }
    Ok(f)
}

/// The bank's templates with these ids, in this order.
fn templates_named<'a>(bank: &'a questions::Bank, ids: &[String]) -> Result<Vec<&'a crate::template::Template>> {
    if ids.is_empty() {
        return Err(bad(CMD, "`types` is empty"));
    }
    if ids.len() > MAX_TYPES {
        return Err(bad(CMD, format!("at most {MAX_TYPES} question types on one slide")));
    }
    ids.iter()
        .map(|id| bank.templates.iter().find(|t| &t.id == id).ok_or_else(|| bad(CMD, format!("the question bank has no question type “{id}”"))))
        .collect()
}

/// The templates whose questions `filter` allows, easiest first, at most [`MAX_TYPES`].
fn templates_matching<'a>(bank: &'a questions::Bank, filter: &Filter, seed: u64) -> Result<Vec<&'a crate::template::Template>> {
    let mut out: Vec<&crate::template::Template> =
        bank.templates.iter().filter(|t| t.instantiate(seed).ok().is_some_and(|q| q.usable() && filter.allows(&q))).collect();
    if out.is_empty() {
        return Err(bad(CMD, "no question types match; only questions written as templates can be made again"));
    }
    out.sort_by_key(|t| t.difficulty);
    out.truncate(MAX_TYPES);
    Ok(out)
}

/// `n` questions, numbered from `start`: question k is made from type k (mod the number of
/// types), with numbers that give a question not already in `have` where possible.
fn make_questions(types: &[&crate::template::Template], start: usize, n: usize, seed: u64, have: &[Question]) -> Result<Vec<Question>> {
    if types.is_empty() {
        return Err(bad(CMD, "no question types"));
    }
    let mut seen: Vec<String> = have.iter().map(|q| q.text.clone()).collect();
    let mut out = vec![];
    for k in start..start + n {
        let t = types[k % types.len()];
        let mut chosen = None;
        for attempt in 0..FRESH_TRIES {
            let mut state = seed ^ (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ attempt.wrapping_mul(0xD1B5_4A32_D192_ED03);
            let q = t.instantiate(mix(&mut state)).map_err(|e| bad(CMD, e))?;
            let fresh = !seen.contains(&q.text);
            if fresh || attempt + 1 == FRESH_TRIES {
                chosen = Some(q);
                if fresh {
                    break;
                }
            }
        }
        let q = chosen.ok_or_else(|| bad(CMD, "no question could be made"))?;
        seen.push(q.text.clone());
        out.push(q);
    }
    Ok(out)
}

fn mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// How many columns a grid of `n` questions uses, and how large its text is drawn.
fn grid(n: usize) -> (usize, f64) {
    match n {
        0 | 1 => (1, 2.0),
        2 => (2, 1.2),
        3 | 4 => (2, 1.0),
        5 | 6 => (3, 0.9),
        7..=9 => (3, 0.8),
        10..=12 => (4, 0.7),
        _ => (4, 0.62),
    }
}

/// Draws the slide for `state` at index `at` and returns its index (also the answers slide,
/// `maths_catalog`).
pub(super) fn draw_slide(s: &mut Session, state: &State, at: usize) -> Result<usize> {
    s.execute("slide.new", &json!({"layout": "titleOnly", "title": &state.title, "at": at}))?;
    let index = s.doc()?.selection.slide;
    s.execute("slide.rename", &json!({"name": &state.title, "index": index}))?;
    let title = {
        let st = s.doc()?;
        st.doc.slides.get(index).and_then(|sl| sl.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).map(|x| x.id.0))
    };
    if let Some(id) = title {
        s.execute("shape.setBounds", &json!({"ids": [id], "x": 24.0, "y": 10.0, "w": 700.0, "h": 46.0}))?;
        edit_runs(s, u64::from(id), |r| r.size = Some(30.0))?;
    }

    let n = state.questions.len();
    let (cols, k) = grid(n);
    let rows = n.div_ceil(cols).max(1);
    let (top, margin, bottom, gap) = (64.0_f64, 20.0_f64, 16.0_f64, 12.0_f64);
    let cell_w = (960.0 - 2.0 * margin - gap * (cols as f64 - 1.0)) / cols as f64;
    let cell_h = (540.0 - top - bottom - gap * (rows as f64 - 1.0)) / rows as f64;
    let mut answers = String::new();
    for (i, q) in state.questions.iter().enumerate() {
        let (col, row) = ((i % cols) as f64, (i / cols) as f64);
        let rect = [margin + col * (cell_w + gap), top + row * (cell_h + gap), cell_w, cell_h];
        draw_card(s, q, i, rect, k, None, false)?;
        answers.push_str(&format!("{}. {}\n", i + 1, plain_answer(&q.answer)));
    }
    s.execute("slide.notes", &json!({"text": format!("Answers:\n{answers}")}))?;
    let tag = serde_json::to_string(state).map_err(|e| bad(CMD, e.to_string()))?;
    s.edit(|doc, _| {
        if let Some(sl) = doc.slides.get_mut(index) {
            let sl = std::sync::Arc::make_mut(sl);
            sl.tags.retain(|(k, _)| k != PRACTICE_TAG);
            sl.tags.push((PRACTICE_TAG.to_string(), tag));
        }
        Ok(())
    })?;
    Ok(index)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn session() -> Session {
        Session::with_new()
    }

    fn state(s: &Session, i: usize) -> State {
        State::of(&s.doc().unwrap().doc.slides[i]).expect("a practice slide")
    }

    const RATIO: [&str; 2] = ["y8au1-s01-l1", "y8au1-s01-l2"];

    #[test]
    fn a_practice_slide_uses_its_types_in_turn_and_keeps_them_in_a_tag() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"types": RATIO, "count": 5, "seed": 3})).unwrap();
        let i = r["index"].as_u64().unwrap() as usize;
        let st = state(&s, i);
        assert_eq!(st.types, RATIO);
        assert_eq!(st.questions.len(), 5);
        let ids: Vec<&str> = st.questions.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, [RATIO[0], RATIO[1], RATIO[0], RATIO[1], RATIO[0]]);
        let texts: std::collections::HashSet<&str> = st.questions.iter().map(|q| q.text.as_str()).collect();
        assert_eq!(texts.len(), 5, "no question is repeated: {texts:?}");
        let notes: String = s.doc().unwrap().doc.slides[i].notes.paragraphs.iter().map(|p| p.text()).collect();
        assert!(notes.starts_with("Answers:"), "{notes}");
    }

    #[test]
    fn reroll_gives_new_numbers_in_place_and_more_adds_to_the_same_slide() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"types": RATIO, "count": 4, "seed": 1})).unwrap();
        let i = r["index"].as_u64().unwrap() as usize;
        let slides = s.doc().unwrap().doc.slides.len();
        let before = state(&s, i);

        s.execute(CMD, &json!({"index": i, "reroll": true, "seed": 99})).unwrap();
        assert_eq!(s.doc().unwrap().doc.slides.len(), slides, "reroll replaces, it does not add");
        let after = state(&s, i);
        assert_eq!(after.types, before.types);
        assert_eq!(after.questions.len(), 4);
        assert_ne!(after.questions, before.questions, "new numbers");

        let r = s.execute(CMD, &json!({"index": i, "more": 5, "seed": 7})).unwrap();
        assert_eq!(r["count"], 9);
        assert_eq!(s.doc().unwrap().doc.slides.len(), slides);
        let grown = state(&s, i);
        assert_eq!(&grown.questions[..4], &after.questions[..], "the questions already there stay");
    }

    #[test]
    fn more_stops_at_a_full_slide_and_an_example_holds_one_question() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"types": RATIO, "count": 14, "seed": 2})).unwrap();
        let i = r["index"].as_u64().unwrap() as usize;
        let r = s.execute(CMD, &json!({"index": i, "more": 5, "seed": 3})).unwrap();
        assert_eq!(r["count"], MAX_QUESTIONS as u64, "only what fits is added");
        assert_eq!(r["full"], true);
        assert!(s.execute(CMD, &json!({"index": i, "more": 5})).is_err());

        let r = s.execute(CMD, &json!({"mode": "example", "types": [RATIO[0]], "seed": 4})).unwrap();
        let e = r["index"].as_u64().unwrap() as usize;
        assert_eq!(state(&s, e).questions.len(), 1);
        assert!(s.execute(CMD, &json!({"index": e, "more": 1})).is_err());
        s.execute(CMD, &json!({"index": e, "reroll": true, "seed": 5})).unwrap();
        assert_eq!(state(&s, e).questions.len(), 1);
    }

    #[test]
    fn types_can_come_from_a_skill_and_bad_requests_are_refused() {
        let mut s = session();
        let r = s.execute(CMD, &json!({"search": "ratio", "year": "Y8", "count": 3, "seed": 1})).unwrap();
        assert_eq!(r["count"], 3);
        assert!(s.execute(CMD, &json!({"count": 3})).is_err(), "no types, skill, topic or search");
        assert!(s.execute(CMD, &json!({"types": ["no-such-type"]})).is_err());
        assert!(s.execute(CMD, &json!({"types": RATIO, "count": 40})).is_err());
        assert!(s.execute(CMD, &json!({"types": RATIO, "mode": "quiz"})).is_err());
        s.execute("slide.new", &json!({})).unwrap();
        assert!(s.execute(CMD, &json!({"reroll": true})).is_err(), "not a practice slide");
    }

    #[test]
    fn the_tag_survives_saving_as_pptx() {
        let mut s = session();
        s.execute(CMD, &json!({"types": RATIO, "count": 3, "seed": 8})).unwrap();
        let bytes = crate::cmd::file::save_bytes(&s.doc().unwrap().doc, "pptx").unwrap();
        let back = deckcraft_pptx::import(&bytes).expect("reads back");
        let found = back.slides.iter().filter_map(|sl| State::of(sl)).next().expect("the practice tag is kept");
        assert_eq!(found.questions.len(), 3);
    }
}
