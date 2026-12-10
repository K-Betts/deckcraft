//! What the maths commands can draw on, for an AI app (or a future Ask AI panel) choosing what to
//! make, and an answers slide for a practice slide.
//!
//! - `maths.skills` lists the skills (small steps of the scheme of work) of the questions in use,
//!   with how many questions each level has and how many question types Practice Questions can
//!   make from it, so an agent can pass a skill key to `slide.practice` or `slide.getReady`.
//! - `maths.examSkills` lists the strands and skills of the revision hub's exam questions, for
//!   `slide.hubExamQuestion`.
//! - `slide.practiceAnswers` adds (or brings up to date) an answers slide after a practice slide:
//!   the same cards with every answer showing.

use serde_json::{Value, json};

use super::practice::{PRACTICE_TAG, State};
use super::{CommandSpec, always, bad, cmd, has_doc, opt_usize_param, str_param, usize_param};
use crate::{Result, Session};

/// The slide tag of an answers slide: the id of the practice slide it answers.
pub const ANSWERS_TAG: &str = "deckcraft.practiceAnswers";
/// The most skills one `maths.skills` answer lists.
const MAX_LIMIT: usize = 200;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "maths.skills",
            "Maths Skills",
            [],
            None,
            "{search?: words that must all appear in the skill name or block or topic or keywords (e.g. negative numbers), year?: Y7..Y11, topic?: exact topic, limit?: 1-200 (default 30)} → {source, total, skills: [{key (pass as `skill`), name, topic, year, term, block, questions: [support, core, stretch, exam style], practiceTypes}]}",
            always,
            skills
        ),
        cmd!(
            query "maths.examSkills",
            "Exam Question Skills",
            [],
            None,
            "{strand?: one strand (its skills only)} → {questions, strands: [name], skills: [name]} (empty without the revision hub's exam questions)",
            always,
            exam_skills
        ),
        cmd!(
            "slide.practiceAnswers",
            "Practice Answers Slide",
            [],
            None,
            "{index?: the practice slide (default: the current slide), title?: text (default: its title and “answers”)} → {index, count, replaced}; puts the slide right after the practice slide, or brings its earlier answers slide up to date (after a reroll)",
            has_doc,
            practice_answers
        ),
    ]
}

/// The skill key a template's questions get (as `Question::skill_key`).
fn template_key(t: &crate::template::Template) -> String {
    if t.source.is_empty() { format!("{} · {}", t.topic, t.subtopic) } else { t.source.clone() }
}

fn skills(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "maths.skills";
    let limit = match p.get("limit") {
        None | Some(Value::Null) => 30,
        Some(_) => usize_param(p, "limit").filter(|n| (1..=MAX_LIMIT).contains(n)).ok_or_else(|| bad(CMD, "`limit` must be 1 to 200"))?,
    };
    let bank = s.question_bank().map_err(|e| bad(CMD, e))?;
    let search = str_param(p, "search").map(str::trim).filter(|w| !w.is_empty());
    let year = str_param(p, "year").map(str::trim).filter(|y| !y.is_empty());
    let topic = str_param(p, "topic").map(str::trim).filter(|t| !t.is_empty());
    let mut found: Vec<_> = bank
        .instantiate(0)
        .skills()
        .into_iter()
        .filter(|k| year.is_none_or(|y| k.year.eq_ignore_ascii_case(y)))
        .filter(|k| topic.is_none_or(|t| k.topic.eq_ignore_ascii_case(t)))
        .filter(|k| search.is_none_or(|w| k.matches(w) || k.matches(&scheme_words(w))))
        .collect();
    if let Some(words) = search {
        // The likeliest first; the scheme-of-work order otherwise.
        let scheme = scheme_words(words);
        found.sort_by_key(|k| std::cmp::Reverse(k.relevance(words).max(k.relevance(&scheme))));
    }
    let total = found.len();
    let listed: Vec<Value> = found
        .into_iter()
        .take(limit)
        .map(|k| {
            let types = bank.templates.iter().filter(|t| template_key(t) == k.key).count();
            json!({
                "key": k.key,
                "name": k.name,
                "topic": k.topic,
                "year": k.year,
                "term": k.term,
                "block": k.block,
                "questions": k.counts,
                "practiceTypes": types,
            })
        })
        .collect();
    let source = s.hub_bank.as_ref().map_or_else(|| "built-in".to_string(), |h| h.label.clone());
    Ok(json!({"source": source, "total": total, "skills": listed}))
}

/// A teacher's words in the scheme of work's: "subtracting negatives" is "subtract directed".
fn scheme_words(words: &str) -> String {
    words
        .split_whitespace()
        .map(|w| match w.to_lowercase().as_str() {
            "negative" | "negatives" | "minus" => "directed",
            "subtracting" | "subtraction" => "subtract",
            "adding" | "addition" => "add",
            "multiplying" | "multiplication" | "times" => "multiply",
            "dividing" | "division" => "divide",
            _ => w,
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn exam_skills(s: &mut Session, p: &Value) -> Result<Value> {
    let items = s.hub_bank.as_ref().map(|h| h.exam.as_slice()).unwrap_or_default();
    let strand = str_param(p, "strand").map(str::trim).filter(|t| !t.is_empty());
    Ok(json!({
        "questions": items.len(),
        "strands": crate::exam_library::strands(items),
        "skills": crate::exam_library::skills(items, strand),
    }))
}

fn practice_answers(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "slide.practiceAnswers";
    let (index, slide_id, state) = {
        let st = s.doc()?;
        let i = opt_usize_param(p, "index", CMD)?.unwrap_or(st.selection.slide);
        let slide = st.doc.slides.get(i).ok_or_else(|| bad(CMD, "no such slide"))?;
        let state = State::of(slide).ok_or_else(|| bad(CMD, "that slide is not a practice slide (make one with slide.practice)"))?;
        (i, slide.id.0.to_string(), state)
    };
    let title = str_param(p, "title")
        .map(|t| t.chars().take(80).collect())
        .unwrap_or_else(|| format!("{}: answers", state.title).chars().take(80).collect::<String>());
    // An answers slide made earlier for this practice slide is replaced where it is: the one that
    // names it, or (a reroll makes the practice slide anew, with a new id) the one right after it.
    let earlier = {
        let slides = &s.doc()?.doc.slides;
        let answers = |sl: &deckcraft_model::Slide, id: Option<&str>| sl.tags.iter().any(|(k, v)| k == ANSWERS_TAG && id.is_none_or(|id| v == id));
        slides.iter().position(|sl| answers(sl, Some(&slide_id))).or_else(|| slides.get(index + 1).filter(|sl| answers(sl, None)).map(|_| index + 1))
    };
    let at = earlier.unwrap_or(index + 1);
    let answers = State { title, ..state };
    let new = super::practice::draw_slide(s, &answers, at)?;
    if earlier.is_some() {
        s.execute("slide.delete", &json!({"index": new + 1}))?;
    }
    // Every answer shows at once, and the slide is not a practice slide to reroll.
    s.edit(|doc, _| {
        if let Some(sl) = doc.slides.get_mut(new) {
            let sl = std::sync::Arc::make_mut(sl);
            sl.animations.clear();
            sl.tags.retain(|(k, _)| k != PRACTICE_TAG && k != ANSWERS_TAG);
            sl.tags.push((ANSWERS_TAG.to_string(), slide_id.clone()));
        }
        Ok(())
    })?;
    s.execute("slide.go", &json!({"index": new}))?;
    Ok(json!({"index": new, "count": answers.questions.len(), "replaced": earlier.is_some()}))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    // Skills come with their keys and counts, and a search finds the likeliest first.
    #[test]
    fn skills_list_keys_counts_and_practice_types() {
        let mut s = Session::with_new();
        let all = s.execute("maths.skills", &json!({"limit": 200})).unwrap();
        assert!(all["total"].as_u64().unwrap() > 10, "{all}");
        let first = &all["skills"][0];
        assert!(first["key"].as_str().is_some_and(|k| !k.is_empty()));
        assert_eq!(first["questions"].as_array().unwrap().len(), 4);
        assert!(all["skills"].as_array().unwrap().iter().any(|k| k["practiceTypes"].as_u64().unwrap() > 0), "some skills have question types");

        let negatives = s.execute("maths.skills", &json!({"search": "negative"})).unwrap();
        let names: Vec<&str> = negatives["skills"].as_array().unwrap().iter().filter_map(|k| k["name"].as_str()).collect();
        assert!(!names.is_empty(), "the built-in bank has negative-number skills");
        // A teacher's words find the scheme of work's: subtracting negatives is "Subtract directed numbers".
        let r = s.execute("maths.skills", &json!({"search": "subtracting negatives", "year": "Y7"})).unwrap();
        assert_eq!(r["skills"][0]["name"], "Subtract directed numbers", "{r}");
        assert!(s.execute("maths.skills", &json!({"limit": 0})).is_err());
        assert!(s.execute("maths.skills", &json!({"limit": 201})).is_err());
        let none = s.execute("maths.skills", &json!({"search": "zzqx no such skill"})).unwrap();
        assert_eq!(none["total"], 0);
    }

    // A listed skill with question types makes a practice slide straight away.
    #[test]
    fn a_listed_skill_makes_a_practice_slide() {
        let mut s = Session::with_new();
        let all = s.execute("maths.skills", &json!({"limit": 200})).unwrap();
        let key = all["skills"].as_array().unwrap().iter().find(|k| k["practiceTypes"].as_u64().unwrap() > 0).unwrap()["key"].clone();
        let made = s.execute("slide.practice", &json!({"skill": key, "count": 12, "seed": 4})).unwrap();
        assert_eq!(made["count"], 12);
    }

    // Without the hub's exam questions the exam lists are empty rather than an error.
    #[test]
    fn exam_skills_are_empty_without_the_hub() {
        let mut s = Session::with_new();
        let r = s.execute("maths.examSkills", &json!({})).unwrap();
        assert_eq!(r, json!({"questions": 0, "strands": [], "skills": []}));
    }

    // The answers slide follows its practice slide, shows every answer without a click, isn't a
    // practice slide itself, and is brought up to date (not added again) after a reroll.
    #[test]
    fn answers_slide_follows_and_updates_after_a_reroll() {
        let mut s = Session::with_new();
        let all = s.execute("maths.skills", &json!({"limit": 200})).unwrap();
        let key = all["skills"].as_array().unwrap().iter().find(|k| k["practiceTypes"].as_u64().unwrap() > 0).unwrap()["key"].clone();
        let made = s.execute("slide.practice", &json!({"skill": key, "count": 6, "seed": 1})).unwrap();
        let practice = usize::try_from(made["index"].as_u64().unwrap()).unwrap();
        let slides = |s: &Session| s.doc().unwrap().doc.slides.len();

        let r = s.execute("slide.practiceAnswers", &json!({"index": practice})).unwrap();
        assert_eq!(r["index"].as_u64().unwrap() as usize, practice + 1);
        assert_eq!((r["count"].as_u64(), r["replaced"].as_bool()), (Some(6), Some(false)));
        let count = slides(&s);
        let answers = &s.doc().unwrap().doc.slides[practice + 1];
        assert!(answers.animations.is_empty(), "every answer shows");
        assert!(State::of(answers).is_none(), "not a practice slide");
        let p = &s.doc().unwrap().doc.slides[practice];
        let answer_of = |st: &State| st.questions.iter().map(|q| q.answer.clone()).collect::<Vec<_>>();
        let before = answer_of(&State::of(p).unwrap());

        s.execute("slide.practice", &json!({"reroll": true, "index": practice, "seed": 99})).unwrap();
        let after = answer_of(&State::of(&s.doc().unwrap().doc.slides[practice]).unwrap());
        let r = s.execute("slide.practiceAnswers", &json!({"index": practice})).unwrap();
        assert_eq!(r["replaced"], true);
        assert_eq!(slides(&s), count, "updated, not added again");
        assert_eq!(r["index"].as_u64().unwrap() as usize, practice + 1);
        if before != after {
            let notes = s.doc().unwrap().doc.slides[practice + 1].notes.text();
            assert!(after.iter().all(|a| notes.contains(&crate::cmd::get_ready::plain_answer(a))), "the answers follow the reroll");
        }

        assert!(s.execute("slide.practiceAnswers", &json!({"index": 0})).is_err(), "the title slide is not a practice slide");
        assert!(s.execute("slide.practiceAnswers", &json!({"index": 99})).is_err());
    }
}
