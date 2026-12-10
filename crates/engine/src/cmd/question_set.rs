//! Question sets: a slide of 4 to 12 short questions on one skill, lettered a), b), c)… in a grid,
//! that a teacher can reroll (new, similar questions) as a whole or one at a time.
//!
//! The questions come from question templates (`crate::template`), so every reroll gives new
//! numbers of the same kind, made and checked by the same engine as Practice Questions and Get
//! Ready. The slide is ordinary text boxes (the maths inside a line is an inline equation), so it
//! saves to .pptx and opens in PowerPoint; what it was made from (each question's template and
//! seed, the skill, level, columns and title) is kept in a slide tag ([`SET_TAG`]) so it can be
//! rerolled after the file is reopened. An optional answers slide follows it ([`ANSWERS_TAG`]);
//! the answers are always in the speaker notes too.
//!
//! Commands: `questions.insertSet`, `questions.rerollAll`, `questions.rerollOne`,
//! `questions.setOptions`, and the queries `questions.skills` and `questions.setInfo`. Each
//! change is one undo step.

use std::sync::Arc;

use deckcraft_model::text::{Align, Anchor, AutoFit, Paragraph, Run, RunKind, RunProps, TextBody};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::get_ready::{bank_from, edit_runs, plain_answer};
use super::{CommandSpec, bad, bool_param, cmd, has_doc, opt_usize_param, str_param, usize_param};
use crate::questions::{self, Bank, Question};
use crate::template::Template;
use crate::{Result, Session};

/// The slide tag holding what a question set was made from (JSON, see [`SetState`]).
pub const SET_TAG: &str = "deckcraft.questionSet";
/// The tag on the answers slide that follows a question set.
pub const ANSWERS_TAG: &str = "deckcraft.questionSetAnswers";
/// The fewest and most questions on one set.
pub const MIN_COUNT: usize = 4;
pub const MAX_COUNT: usize = 12;
pub const DEFAULT_COUNT: usize = 12;
/// The most columns a set is laid out in (0 means "choose for me").
pub const MAX_COLUMNS: u8 = 3;
/// The names of the boxes holding a question (with its letter) and an answer start with these.
pub const QUESTION_SHAPE: &str = "Set question ";
const ANSWER_SHAPE: &str = "Set answer ";
/// Tries to find numbers that give a question not already on the slide.
const FRESH_TRIES: u64 = 40;
const TEXT: &str = "#1F2937";
const ACCENT: &str = "#2F6FB0";
const ANSWER_TEXT: &str = "#14532D";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "questions.insertSet",
            "Question Set",
            ["Insert", "Slides From"],
            None,
            "{skill: a skill key (see questions.skills), difficulty?: 1-4 (support, core, stretch, exam style; default 2), count?: 4-12 (default 12), columns?: 0-3 (0 = choose), title?: text (default the skill's name), answers?: bool (an answers slide after it; the answers are always in the notes), seed?: number, bank?: path, bankJson?: a question bank as JSON text, at?: index for the new slide, replace?: index of a slide to replace (turn it into this set)} → {index, count, questions: [text], answersIndex?}",
            has_doc,
            insert_set
        ),
        cmd!(
            "questions.rerollAll",
            "Reroll All Questions",
            [],
            None,
            "{index?: the set's slide (default the current one), seed?: number, bank?, bankJson?} → {index, count, questions: [text]} (new questions of the same kinds; the layout stays)",
            has_doc,
            reroll_all
        ),
        cmd!(
            "questions.rerollOne",
            "Reroll Question",
            [],
            None,
            "{item: 0-based question number (0 = a), index?: the set's slide, seed?: number, bank?, bankJson?} → {index, item, question: text}",
            has_doc,
            reroll_one
        ),
        cmd!(
            "questions.setOptions",
            "Question Set Options",
            [],
            None,
            "{index?: the set's slide, skill?, difficulty?: 1-4, count?: 4-12, columns?: 0-3, title?, answers?: bool, seed?, bank?, bankJson?} → {index, count, questions: [text], answersIndex?} (a new skill or level makes new questions; a new count keeps the ones already there)",
            has_doc,
            set_options
        ),
        cmd!(
            query "questions.skills",
            "Question Set Skills",
            [],
            None,
            "{search?: words, bank?, bankJson?} → {skills: [{key, name, strand, year, levels: [support, core, stretch, exam style] (question types at each)}]}",
            has_doc,
            list_skills
        ),
        cmd!(
            query "questions.setInfo",
            "Question Set Info",
            [],
            None,
            "{index?} → {kind: set|answers|broken|exam|none, set?: what it was made from, questions?: [text as shown]}",
            has_doc,
            set_info
        ),
    ]
}

/// One question of a set: the template it is made from and the seed that picks its numbers.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct SetItem {
    pub template: String,
    pub seed: u64,
}

/// What a question set was made from, kept in its [`SET_TAG`].
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SetState {
    /// `Question::skill_key` of the skill.
    pub skill: String,
    #[serde(default)]
    pub skill_name: String,
    #[serde(default)]
    pub strand: String,
    /// 1 support, 2 core, 3 stretch, 4 exam style.
    pub difficulty: u8,
    /// 0 = chosen from the number and length of the questions.
    #[serde(default)]
    pub columns: u8,
    /// An answers slide follows the set.
    #[serde(default)]
    pub answers: bool,
    pub title: String,
    pub items: Vec<SetItem>,
    /// The instruction every question started with when the set was made ("Work out"): it is
    /// the title, so it is left off each question that starts with it. `None`: nothing is left off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<String>,
}

/// Instructions a question can start with that read as a heading for a whole set, longest first
/// within each family so "Simplify fully" wins over "Simplify".
const LEADS: [&str; 13] = [
    "work out",
    "calculate",
    "simplify fully",
    "simplify",
    "solve",
    "expand and simplify",
    "expand",
    "factorise fully",
    "factorise",
    "factorize fully",
    "factorize",
    "evaluate",
    "estimate",
];

/// The instruction a question starts with, as written, and the rest of it: "Work out $…$" →
/// ("Work out", "$…$"). `None` when it starts with none of [`LEADS`] or nothing follows.
pub fn split_lead(text: &str) -> Option<(&str, &str)> {
    let t = text.trim_start();
    let lower = t.to_lowercase();
    let lead = LEADS.iter().filter(|l| lower.starts_with(*l)).max_by_key(|l| l.len())?;
    // Every lead is ASCII, so its length in bytes is the same in `t`.
    let (head, rest) = t.split_at(lead.len());
    if !rest.starts_with(|c: char| c.is_whitespace() || c == ':' || c == ',') {
        return None;
    }
    let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ':' || c == ',');
    (!rest.trim().is_empty()).then_some((head, rest))
}

fn same_lead(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches([':', '.', ',']).trim().to_lowercase();
    norm(a) == norm(b)
}

/// The instruction all of `texts` start with (the first one's wording), when they share one.
pub fn common_lead<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<String> {
    let mut it = texts.into_iter();
    let (first, _) = split_lead(it.next()?)?;
    it.all(|t| split_lead(t).is_some_and(|(l, _)| same_lead(l, first))).then(|| first.to_string())
}

impl SetState {
    /// A question as it goes on the slide: without the set's instruction when it starts with it
    /// (a rerolled question with a different instruction keeps its own).
    pub fn on_slide<'a>(&self, text: &'a str) -> &'a str {
        match (&self.lead, split_lead(text)) {
            (Some(lead), Some((l, rest))) if same_lead(l, lead) => rest,
            _ => text,
        }
    }

    /// A question as shown on the slide, with the set's instruction put back (for a tooltip).
    pub fn full_text(&self, shown: &str) -> String {
        match &self.lead {
            Some(lead) if split_lead(shown).is_none() => format!("{lead} {shown}"),
            _ => shown.to_string(),
        }
    }

    /// The title a set gets when the teacher has not typed one, and the instruction it holds.
    fn default_title(&self, questions: &[Question]) -> (String, Option<String>) {
        match common_lead(questions.iter().map(|q| q.text.as_str())) {
            Some(lead) => (format!("{lead}:"), Some(lead)),
            None => (self.skill_name.clone(), None),
        }
    }

    /// Whether the title is the one the set chose itself (so it may follow a new skill).
    fn title_is_default(&self) -> bool {
        self.title == self.skill_name || self.lead.as_ref().is_some_and(|l| self.title == format!("{l}:"))
    }
}

impl SetState {
    /// The set state of a slide, when it is a question set whose tag can be read.
    pub fn of(slide: &deckcraft_model::Slide) -> Option<SetState> {
        let (_, v) = slide.tags.iter().find(|(k, _)| k == SET_TAG)?;
        serde_json::from_str::<SetState>(v).ok().filter(|st| (1..=MAX_COUNT).contains(&st.items.len()))
    }
}

/// What kind of question slide a slide is, for the Questions pane.
#[derive(Clone, Debug, PartialEq)]
pub enum SlideKind {
    /// A question set that can be rerolled.
    Set(SetState),
    /// The answers slide after a set.
    Answers,
    /// A slide that looks like a set (its question boxes are there) but whose settings are lost.
    Broken,
    /// Anything else.
    None,
}

/// Which kind of question slide `slide` is.
pub fn kind_of(slide: &deckcraft_model::Slide) -> SlideKind {
    if let Some(st) = SetState::of(slide) {
        return SlideKind::Set(st);
    }
    if slide.tags.iter().any(|(k, _)| k == ANSWERS_TAG) {
        return SlideKind::Answers;
    }
    let looks_like_set = slide.tags.iter().any(|(k, _)| k == SET_TAG) || slide.shapes.iter().any(|sh| sh.name.starts_with(QUESTION_SHAPE));
    if looks_like_set { SlideKind::Broken } else { SlideKind::None }
}

/// The questions as they read on the slide, a) first (for the pane's list).
pub fn shown_questions(slide: &deckcraft_model::Slide) -> Vec<String> {
    let mut v: Vec<(String, String)> = slide
        .shapes
        .iter()
        .filter_map(|sh| {
            let letter = sh.name.strip_prefix(QUESTION_SHAPE)?;
            let text = sh.text.as_ref().map(|t| t.paragraphs.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
            // The box starts with its letter and a tab: the pane shows the letter itself.
            let text = text.split_once('\t').map(|(_, q)| q.to_string()).unwrap_or(text);
            Some((letter.to_string(), text))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|(_, t)| t).collect()
}

/// A skill a set can be made from: one with at least one template that needs no figure.
#[derive(Clone, Debug, PartialEq)]
pub struct SetSkill {
    pub key: String,
    pub name: String,
    /// The strand (the bank's topic: Number, Algebra…).
    pub strand: String,
    pub year: String,
    /// How many question types there are at support, core, stretch and exam style.
    pub levels: [usize; 4],
    pub keywords: Vec<String>,
}

impl SetSkill {
    /// Every word of `words` is in the skill's name, strand, year or keywords.
    pub fn matches(&self, words: &str) -> bool {
        let hay = format!("{} {} {} {}", self.name, self.strand, self.year, self.keywords.join(" ")).to_lowercase();
        words.to_lowercase().split_whitespace().all(|w| {
            let stem = w.trim_end_matches('s');
            hay.contains(w) || (stem.len() >= 3 && hay.contains(stem))
        })
    }

    /// The level to start at: core when it has questions, else the nearest that has.
    pub fn default_level(&self) -> u8 {
        [2u8, 1, 3, 4].into_iter().find(|d| self.levels.get(usize::from(*d) - 1).is_some_and(|n| *n > 0)).unwrap_or(2)
    }
}

/// The question for a template's first seed, when it can go in a set (no figure).
fn sample(t: &Template) -> Option<Question> {
    t.instantiate(0).ok().filter(|q| q.diagram.is_none() && !q.needs_diagram)
}

/// The skills a set can be made from, in the bank's order.
pub fn set_skills(bank: &Bank) -> Vec<SetSkill> {
    let mut out: Vec<SetSkill> = vec![];
    for q in bank.templates.iter().filter_map(sample) {
        let key = q.skill_key();
        let at = match out.iter().position(|s| s.key == key) {
            Some(i) => i,
            None => {
                let name = if q.subtopic.trim().is_empty() { q.topic.clone() } else { q.subtopic.clone() };
                out.push(SetSkill { key, name, strand: q.topic.clone(), year: q.year_group(), levels: [0; 4], keywords: vec![] });
                out.len() - 1
            }
        };
        let sk = &mut out[at];
        if let Some(n) = sk.levels.get_mut(usize::from(q.difficulty).saturating_sub(1)) {
            *n += 1;
        }
        for k in &q.keywords {
            if sk.keywords.len() < 24 && !sk.keywords.contains(k) {
                sk.keywords.push(k.clone());
            }
        }
    }
    out
}

/// The templates of one skill at one level that pass their own checks, in a fixed order.
fn templates_for<'a>(cmd: &str, bank: &'a Bank, skill: &str, difficulty: u8) -> Result<Vec<&'a Template>> {
    let of_skill: Vec<(&Template, Question)> =
        bank.templates.iter().filter_map(|t| sample(t).map(|q| (t, q))).filter(|(_, q)| q.skill_key() == skill).collect();
    if of_skill.is_empty() {
        return Err(bad(cmd, format!("the question bank has no questions for the skill “{skill}” that can be made again")));
    }
    let mut out: Vec<&Template> =
        of_skill.iter().filter(|(_, q)| q.difficulty == difficulty).map(|(t, _)| *t).filter(|t| t.check().is_ok()).collect();
    if out.is_empty() {
        let level = questions::LEVEL_NAMES.get(usize::from(difficulty).saturating_sub(1)).copied().unwrap_or("that");
        return Err(bad(cmd, format!("this skill has no {level} questions; choose another level")));
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

fn mix(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A seed for question `k` of template `t` whose question is not one of `seen` where possible.
fn pick_seed(cmd: &str, t: &Template, base: u64, k: usize, seen: &[String]) -> Result<(u64, Question)> {
    let mut last = None;
    for attempt in 0..FRESH_TRIES {
        let mut state = base ^ (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ attempt.wrapping_mul(0xD1B5_4A32_D192_ED03);
        let seed = mix(&mut state);
        let q = t.instantiate(seed).map_err(|e| bad(cmd, e))?;
        if !seen.contains(&q.text) {
            return Ok((seed, q));
        }
        last = Some((seed, q));
    }
    last.ok_or_else(|| bad(cmd, "no question could be made"))
}

/// `n` new items for questions `start..start + n`, the types used in turn, none repeating `have`.
fn new_items(cmd: &str, types: &[&Template], start: usize, n: usize, base: u64, have: &[String]) -> Result<Vec<SetItem>> {
    let mut seen = have.to_vec();
    let mut out = vec![];
    for k in start..start + n {
        let t = types[k % types.len()];
        let (seed, q) = pick_seed(cmd, t, base, k, &seen)?;
        seen.push(q.text);
        out.push(SetItem { template: t.id.clone(), seed });
    }
    Ok(out)
}

/// The questions of a set, made again from its templates and seeds.
pub fn set_questions(cmd: &str, bank: &Bank, st: &SetState) -> Result<Vec<Question>> {
    st.items
        .iter()
        .map(|it| {
            let t = bank.templates.iter().find(|t| t.id == it.template).ok_or_else(|| {
                bad(cmd, format!("this copy's question bank does not have the question type “{}”; make a new set instead", it.template))
            })?;
            t.instantiate(it.seed).map_err(|e| bad(cmd, e))
        })
        .collect()
}

fn letter(i: usize) -> String {
    let c = char::from(b'a' + u8::try_from(i % 26).unwrap_or(0));
    format!("{c})")
}

fn level_param(cmd: &str, p: &Value) -> Result<Option<u8>> {
    match p.get("difficulty") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|d| u8::try_from(d).ok())
            .filter(|d| questions::DIFFICULTIES.contains(d))
            .map(Some)
            .ok_or_else(|| bad(cmd, "`difficulty` must be 1 (support) to 4 (exam style)")),
    }
}

fn count_param(cmd: &str, p: &Value) -> Result<Option<usize>> {
    match p.get("count") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (MIN_COUNT..=MAX_COUNT).contains(n))
            .map(Some)
            .ok_or_else(|| bad(cmd, format!("`count` must be {MIN_COUNT} to {MAX_COUNT}"))),
    }
}

fn columns_param(cmd: &str, p: &Value) -> Result<Option<u8>> {
    match p.get("columns") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= MAX_COLUMNS)
            .map(Some)
            .ok_or_else(|| bad(cmd, "`columns` must be 0 (choose for me) to 3")),
    }
}

fn title_param(p: &Value) -> Option<String> {
    str_param(p, "title").map(|t| t.trim().chars().take(80).collect::<String>()).filter(|t| !t.is_empty())
}

/// The set at `index` (or the current slide) and its index.
fn existing(cmd: &str, s: &Session, p: &Value) -> Result<(usize, SetState)> {
    let st = s.doc()?;
    let i = opt_usize_param(p, "index", cmd)?.unwrap_or(st.selection.slide);
    let slide = st.doc.slides.get(i).ok_or_else(|| bad(cmd, "no such slide"))?;
    match kind_of(slide) {
        SlideKind::Set(set) => Ok((i, set)),
        SlideKind::Broken => Err(bad(cmd, "this slide's question settings are missing or damaged; make a new set from it instead")),
        _ => Err(bad(cmd, "that slide is not a question set")),
    }
}

/// A seed for a reroll when none is given: different from, but fixed by, the set's own seeds.
fn next_seed(st: &SetState) -> u64 {
    let mut h = 0x5151_u64;
    for it in &st.items {
        h = h.rotate_left(7) ^ it.seed;
    }
    mix(&mut h)
}

fn insert_set(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "questions.insertSet";
    let bank = bank_from(s, p, cmd)?;
    let skill = str_param(p, "skill").map(str::trim).filter(|k| !k.is_empty()).ok_or_else(|| bad(cmd, "say which `skill` (see questions.skills)"))?;
    let difficulty = level_param(cmd, p)?.unwrap_or(2);
    let count = count_param(cmd, p)?.unwrap_or(DEFAULT_COUNT);
    let columns = columns_param(cmd, p)?.unwrap_or(0);
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or(0);
    let types = templates_for(cmd, &bank, skill, difficulty)?;
    let info = set_skills(&bank).into_iter().find(|k| k.key == skill);
    let items = new_items(cmd, &types, 0, count, seed, &[])?;
    let skill_name = info.as_ref().map(|k| k.name.clone()).unwrap_or_else(|| skill.to_string());
    let mut state = SetState {
        skill: skill.to_string(),
        title: title_param(p).unwrap_or_else(|| skill_name.clone()),
        skill_name,
        strand: info.map(|k| k.strand).unwrap_or_default(),
        difficulty,
        columns,
        answers: bool_param(p, "answers").unwrap_or(false),
        items,
        lead: None,
    };
    if title_param(p).is_none() {
        let questions = set_questions(cmd, &bank, &state)?;
        (state.title, state.lead) = state.default_title(&questions);
    }
    let replace = opt_usize_param(p, "replace", cmd)?;
    if let Some(r) = replace
        && r >= s.doc()?.doc.slides.len()
    {
        return Err(bad(cmd, "no such slide to replace"));
    }
    let at = match replace {
        Some(r) => r,
        None => usize_param(p, "at").unwrap_or(s.doc()?.selection.slide + 1),
    };
    let questions = set_questions(cmd, &bank, &state)?;
    if let Some(r) = replace {
        // A slide being turned into a set takes its answers slide with it.
        let had_answers = s.doc()?.doc.slides.get(r + 1).is_some_and(|sl| sl.tags.iter().any(|(k, _)| k == ANSWERS_TAG));
        if had_answers {
            s.execute("slide.delete", &json!({"index": r + 1}))?;
        }
    }
    let (index, answers) = draw(s, &state, &questions, at, replace.is_some())?;
    Ok(result(index, &questions, answers))
}

fn result(index: usize, questions: &[Question], answers: Option<usize>) -> Value {
    let texts: Vec<&str> = questions.iter().map(|q| q.text.as_str()).collect();
    let mut r = json!({"index": index, "count": questions.len(), "questions": texts});
    if let Some(a) = answers {
        r["answersIndex"] = json!(a);
    }
    r
}

fn reroll_all(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "questions.rerollAll";
    let bank = bank_from(s, p, cmd)?;
    let (index, mut state) = existing(cmd, s, p)?;
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or_else(|| next_seed(&state));
    let old: Vec<String> = set_questions(cmd, &bank, &state).map(|qs| qs.into_iter().map(|q| q.text).collect()).unwrap_or_default();
    let mut seen = old;
    let mut items = vec![];
    for (k, it) in state.items.iter().enumerate() {
        let t = bank.templates.iter().find(|t| t.id == it.template).ok_or_else(|| {
            bad(cmd, format!("this copy's question bank does not have the question type “{}”; make a new set instead", it.template))
        })?;
        let (seed, q) = pick_seed(cmd, t, seed, k, &seen)?;
        seen.push(q.text);
        items.push(SetItem { template: it.template.clone(), seed });
    }
    state.items = items;
    let questions = set_questions(cmd, &bank, &state)?;
    let answers = refresh(s, index, &state, &questions, None)?;
    Ok(result(index, &questions, answers))
}

fn reroll_one(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "questions.rerollOne";
    let bank = bank_from(s, p, cmd)?;
    let (index, mut state) = existing(cmd, s, p)?;
    let item = usize_param(p, "item").ok_or_else(|| bad(cmd, "say which question: `item` (0 = a)"))?;
    if item >= state.items.len() {
        return Err(bad(cmd, format!("this set has {} questions", state.items.len())));
    }
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or_else(|| next_seed(&state) ^ item as u64);
    let seen: Vec<String> = set_questions(cmd, &bank, &state)?.into_iter().map(|q| q.text).collect();
    let t = bank
        .templates
        .iter()
        .find(|t| t.id == state.items[item].template)
        .ok_or_else(|| bad(cmd, "this copy's question bank does not have this question's type; make a new set instead"))?;
    let (new_seed, q) = pick_seed(cmd, t, seed, item, &seen)?;
    state.items[item].seed = new_seed;
    let questions = set_questions(cmd, &bank, &state)?;
    refresh(s, index, &state, &questions, Some(item))?;
    Ok(json!({"index": index, "item": item, "question": q.text}))
}

fn set_options(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "questions.setOptions";
    let bank = bank_from(s, p, cmd)?;
    let (index, old) = existing(cmd, s, p)?;
    let mut state = old.clone();
    let seed = p.get("seed").and_then(Value::as_u64).unwrap_or_else(|| next_seed(&old));
    if let Some(k) = str_param(p, "skill").map(str::trim).filter(|k| !k.is_empty()) {
        state.skill = k.to_string();
    }
    if let Some(d) = level_param(cmd, p)? {
        state.difficulty = d;
    }
    let new_kind = state.skill != old.skill || state.difficulty != old.difficulty;
    if new_kind {
        if state.skill != old.skill
            && let Some(info) = set_skills(&bank).into_iter().find(|k| k.key == state.skill)
        {
            state.skill_name = info.name;
            state.strand = info.strand;
        }
        let types = templates_for(cmd, &bank, &state.skill, state.difficulty)?;
        state.items = new_items(cmd, &types, 0, old.items.len(), seed, &[])?;
        // A title the set chose itself follows the new questions; one the teacher typed stays.
        if old.title_is_default() {
            let questions = set_questions(cmd, &bank, &state)?;
            (state.title, state.lead) = state.default_title(&questions);
        }
    }
    if let Some(n) = count_param(cmd, p)? {
        if n < state.items.len() {
            state.items.truncate(n);
        } else if n > state.items.len() {
            let types = templates_for(cmd, &bank, &state.skill, state.difficulty)?;
            let have: Vec<String> = set_questions(cmd, &bank, &state)?.into_iter().map(|q| q.text).collect();
            let more = new_items(cmd, &types, state.items.len(), n - state.items.len(), seed, &have)?;
            state.items.extend(more);
        }
    }
    if let Some(c) = columns_param(cmd, p)? {
        state.columns = c;
    }
    if let Some(t) = title_param(p) {
        // A typed title that still starts with the instruction keeps it off the questions.
        if state.lead.as_ref().is_some_and(|l| !t.to_lowercase().starts_with(&l.to_lowercase())) {
            state.lead = None;
        }
        state.title = t;
    }
    if let Some(a) = bool_param(p, "answers") {
        state.answers = a;
    }
    let questions = set_questions(cmd, &bank, &state)?;
    let same_layout = state.items.len() == old.items.len() && state.columns == old.columns && state.title == old.title && state.lead == old.lead;
    let answers = if same_layout { refresh(s, index, &state, &questions, None)? } else { redraw(s, index, &state, &questions)? };
    Ok(result(index, &questions, answers))
}

fn list_skills(s: &mut Session, p: &Value) -> Result<Value> {
    let bank = bank_from(s, p, "questions.skills")?;
    let words = str_param(p, "search").unwrap_or("").trim();
    let skills: Vec<Value> = set_skills(&bank)
        .into_iter()
        .filter(|k| words.is_empty() || k.matches(words))
        .map(|k| json!({"key": k.key, "name": k.name, "strand": k.strand, "year": k.year, "levels": k.levels}))
        .collect();
    Ok(json!({"skills": skills}))
}

fn set_info(s: &mut Session, p: &Value) -> Result<Value> {
    let cmd = "questions.setInfo";
    let st = s.doc()?;
    let i = opt_usize_param(p, "index", cmd)?.unwrap_or(st.selection.slide);
    let slide = st.doc.slides.get(i).ok_or_else(|| bad(cmd, "no such slide"))?;
    if let Some(exam) = super::exam_library::ExamTag::of(slide) {
        return Ok(json!({"kind": "exam", "exam": exam}));
    }
    Ok(match kind_of(slide) {
        SlideKind::Set(set) => json!({"kind": "set", "set": set, "questions": shown_questions(slide)}),
        SlideKind::Answers => json!({"kind": "answers"}),
        SlideKind::Broken => json!({"kind": "broken", "questions": shown_questions(slide)}),
        SlideKind::None => json!({"kind": "none"}),
    })
}

// ── drawing ──────────────────────────────────────────────────────────────────────────────────

/// Where the grid of a set goes on a `w` × `h` slide, and how it is divided.
struct Grid {
    rows: usize,
    left: f64,
    top: f64,
    cell_w: f64,
    cell_h: f64,
    col_gap: f64,
    row_gap: f64,
}

impl Grid {
    fn new(n: usize, columns: u8, texts: &[&str], w: f64, h: f64) -> Grid {
        let u = (w / 960.0).min(h / 540.0).max(0.2);
        let longest = texts.iter().map(|t| crate::latex::plain(t).chars().count()).max().unwrap_or(0);
        let cols = if columns > 0 {
            usize::from(columns)
        } else {
            let by_count = n.div_ceil(4).clamp(1, 3);
            if longest > 70 {
                1
            } else if longest > 34 {
                by_count.min(2)
            } else {
                by_count
            }
        };
        let cols = cols.clamp(1, n.max(1));
        let rows = n.div_ceil(cols).max(1);
        let (left, top, bottom, col_gap, row_gap) = (44.0 * u, 92.0 * u, 26.0 * u, 28.0 * u, 6.0 * u);
        let cell_w = (w - 2.0 * left - col_gap * (cols as f64 - 1.0)) / cols as f64;
        let cell_h = (h - top - bottom - row_gap * (rows as f64 - 1.0)) / rows as f64;
        Grid { rows, left, top, cell_w: cell_w.max(20.0), cell_h: cell_h.max(12.0), col_gap, row_gap }
    }

    /// The question's text box (its letter hangs at the left, `label` wide).
    fn cell(&self, i: usize) -> [f64; 4] {
        // Down the first column, then the next, as a printed exercise is read.
        let (col, row) = ((i / self.rows) as f64, (i % self.rows) as f64);
        [self.left + col * (self.cell_w + self.col_gap), self.top + row * (self.cell_h + self.row_gap), self.cell_w, self.cell_h]
    }

    /// The width of the letter column for text of `size`.
    fn label(size: f64) -> f64 {
        size * 1.7
    }

    /// The largest size at which every text fits its cell.
    fn fit(&self, texts: &[&str]) -> f64 {
        const SIZES: [f64; 12] = [32.0, 30.0, 28.0, 26.0, 24.0, 22.0, 20.0, 18.0, 16.0, 15.0, 14.0, 13.0];
        SIZES
            .into_iter()
            .find(|size| {
                let width = self.cell_w - Grid::label(*size) - 14.0;
                texts.iter().all(|t| {
                    let len = crate::latex::plain(t).chars().count().max(1) as f64;
                    let per_line = (width / (size * 0.56)).max(1.0);
                    let lines = (len / per_line).ceil().max(1.0);
                    let stacked = t.contains("\\frac") || t.contains("\\sqrt") || t.contains("\\dfrac");
                    lines * size * 1.25 + if stacked { size * 1.1 } else { 0.0 } + 10.0 <= self.cell_h
                })
            })
            .unwrap_or(12.0)
    }
}

fn fill_of(hex: &str) -> deckcraft_model::style::Fill {
    use deckcraft_model::style::{ColorRef, Fill};
    Fill::solid(ColorRef::rgb(deckcraft_color::Rgba::from_hex(hex).unwrap_or_default()))
}

/// One left-aligned paragraph: the letter (`a)`), a tab, then words and inline equations
/// (`$…$`). The letter hangs: wrapped lines line up with the question, not the letter. A
/// fraction stays in the line as an inline equation (`m:oMath`), as PowerPoint stores maths
/// typed among words, so the letter and the question share a baseline.
fn line_paragraph(label: &str, text: &str, size: f64, color: &str) -> Paragraph {
    use crate::latex::{Segment, segments};
    let fill = fill_of(color);
    let props = RunProps { size: Some(size), fill: Some(fill.clone()), ..Default::default() };
    let label_props = RunProps { bold: Some(true), fill: Some(fill_of(ACCENT)), ..props.clone() };
    let lead = [Run::with(label.to_string(), label_props), Run::with("\t", props.clone())];
    let runs = lead
        .into_iter()
        .chain(segments(text).into_iter().map(|seg| match seg {
            Segment::Text(t) => Run::with(t, props.clone()),
            Segment::Math(m) => {
                let parsed = crate::equation::parse(&m);
                Run {
                    text: crate::equation::to_plain(&parsed),
                    props: RunProps { font: Some("Cambria Math".into()), ..props.clone() },
                    kind: RunKind::Math { omml: crate::equation::to_omml_inline_sized(&parsed, Some(size)) },
                }
            }
        }))
        .collect();
    let mut para = Paragraph { runs, ..Default::default() };
    para.props.align = Some(Align::Left);
    let hang = Grid::label(size);
    para.props.margin_left = Some(hang);
    para.props.indent = Some(-hang);
    para
}

fn body(label: &str, text: &str, size: f64, color: &str) -> TextBody {
    let mut body = TextBody { paragraphs: vec![line_paragraph(label, text, size, color)], ..Default::default() };
    body.body.wrap = Some(true);
    body.body.anchor = Some(Anchor::Top);
    body.body.autofit = Some(AutoFit::None);
    body
}

fn text_box(s: &mut Session, name: String, rect: [f64; 4], text: TextBody) -> Result<u64> {
    use deckcraft_geom::Xfrm;
    let xfrm = Xfrm { x: rect[0], y: rect[1], w: rect[2].max(1.0), h: rect[3].max(1.0), ..Default::default() };
    let mut shape = super::insert::new_text_box(xfrm, "");
    shape.name = name;
    shape.text = Some(text);
    Ok(u64::from(super::insert::add_shape(s, "questions.insertSet", shape, false)?.0))
}

/// The speaker notes: the answers, and what the set practises.
fn notes(state: &SetState, questions: &[Question]) -> String {
    let mut out = String::from("Answers:\n");
    for (i, q) in questions.iter().enumerate() {
        out.push_str(&format!("{} {}    ({})\n", letter(i), plain_answer(&q.answer), plain_answer(&q.text)));
    }
    let level = questions::LEVEL_NAMES.get(usize::from(state.difficulty).saturating_sub(1)).copied().unwrap_or("");
    out.push_str(&format!("\nSkill: {} ({level})", state.skill_name));
    out
}

/// A titled slide of the set's grid at `at`; returns its index.
fn draw_grid(s: &mut Session, title: &str, texts: &[&str], columns: u8, shape: &str, color: &str, at: usize) -> Result<usize> {
    s.execute("slide.new", &json!({"layout": "titleOnly", "title": title, "at": at}))?;
    let index = s.doc()?.selection.slide;
    s.execute("slide.rename", &json!({"name": title, "index": index}))?;
    let (w, h, title_id) = {
        let st = s.doc()?;
        let (w, h) = (st.doc.slide_size.width.max(320.0), st.doc.slide_size.height.max(240.0));
        let id = st.doc.slides.get(index).and_then(|sl| sl.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).map(|x| x.id.0));
        (w, h, id)
    };
    let u = (w / 960.0).min(h / 540.0);
    if let Some(id) = title_id {
        s.execute("shape.setBounds", &json!({"ids": [id], "x": 44.0 * u, "y": 18.0 * u, "w": w - 88.0 * u, "h": 60.0 * u}))?;
        edit_runs(s, u64::from(id), |r| r.size = Some(34.0 * u))?;
    }
    let grid = Grid::new(texts.len(), columns, texts, w, h);
    let size = grid.fit(texts);
    for (i, t) in texts.iter().enumerate() {
        text_box(s, format!("{shape}{}", letter(i)), grid.cell(i), body(&letter(i), t, size, color))?;
    }
    Ok(index)
}

fn set_tag(s: &mut Session, index: usize, key: &str, value: String) -> Result<()> {
    s.edit(|doc, _| {
        if let Some(sl) = doc.slides.get_mut(index) {
            let sl = Arc::make_mut(sl);
            sl.tags.retain(|(k, _)| k != key);
            sl.tags.push((key.to_string(), value));
        }
        Ok(())
    })
}

/// Draws the set (and its answers slide) at `at`. With `replacing`, the slide now just after the
/// new one is the slide it replaces, and is removed. Returns the set's index and the answers'.
fn draw(s: &mut Session, state: &SetState, questions: &[Question], at: usize, replacing: bool) -> Result<(usize, Option<usize>)> {
    let texts: Vec<&str> = questions.iter().map(|q| state.on_slide(&q.text)).collect();
    let index = draw_grid(s, &state.title, &texts, state.columns, QUESTION_SHAPE, TEXT, at)?;
    s.execute("slide.notes", &json!({"text": notes(state, questions), "index": index}))?;
    let tag = serde_json::to_string(state).map_err(|e| bad("questions.insertSet", e.to_string()))?;
    set_tag(s, index, SET_TAG, tag)?;
    if replacing {
        s.execute("slide.delete", &json!({"index": index + 1}))?;
    }
    let answers = if state.answers {
        let answers: Vec<&str> = questions.iter().map(|q| q.answer.as_str()).collect();
        let a =
            draw_grid(s, &format!("Answers: {}", state.title.trim_end_matches(':')), &answers, state.columns, ANSWER_SHAPE, ANSWER_TEXT, index + 1)?;
        s.execute("slide.notes", &json!({"text": format!("Answers to “{}”.", state.title), "index": a}))?;
        set_tag(s, a, ANSWERS_TAG, "1".into())?;
        Some(a)
    } else {
        None
    };
    s.execute("slide.go", &json!({"index": index}))?;
    Ok((index, answers))
}

/// Draws the set at `index` again from scratch (a new count, columns or title), in place.
fn redraw(s: &mut Session, index: usize, state: &SetState, questions: &[Question]) -> Result<Option<usize>> {
    let had_answers = s.doc()?.doc.slides.get(index + 1).is_some_and(|sl| sl.tags.iter().any(|(k, _)| k == ANSWERS_TAG));
    if had_answers {
        s.execute("slide.delete", &json!({"index": index + 1}))?;
    }
    Ok(draw(s, state, questions, index, true)?.1)
}

/// New questions in the boxes already on the slide, so anything the teacher moved stays where it
/// is; the text size is fitted again. `only`: just that question changed. Falls back to drawing
/// the slide again when its boxes are not all there.
fn refresh(s: &mut Session, index: usize, state: &SetState, questions: &[Question], only: Option<usize>) -> Result<Option<usize>> {
    let answers_at = index + 1;
    let has_answers = s.doc()?.doc.slides.get(answers_at).is_some_and(|sl| sl.tags.iter().any(|(k, _)| k == ANSWERS_TAG));
    if has_answers != state.answers {
        return redraw(s, index, state, questions);
    }
    let texts: Vec<&str> = questions.iter().map(|q| state.on_slide(&q.text)).collect();
    let answer_texts: Vec<&str> = questions.iter().map(|q| q.answer.as_str()).collect();
    let mut targets = vec![(index, QUESTION_SHAPE, texts, TEXT)];
    if has_answers {
        targets.push((answers_at, ANSWER_SHAPE, answer_texts, ANSWER_TEXT));
    }
    let tag = serde_json::to_string(state).map_err(|e| bad("questions.rerollAll", e.to_string()))?;
    let complete = s.edit(|doc, _| {
        // Check every box is there before changing any.
        for (at, prefix, texts, _) in &targets {
            let Some(sl) = doc.slides.get(*at) else { return Ok(false) };
            for i in 0..texts.len() {
                let name = format!("{prefix}{}", letter(i));
                if !sl.shapes.iter().any(|sh| sh.name == name && sh.xfrm.is_some()) {
                    return Ok(false);
                }
            }
            let extra = sl.shapes.iter().filter(|sh| sh.name.starts_with(prefix)).count();
            if extra != texts.len() {
                return Ok(false);
            }
        }
        for (at, prefix, texts, color) in &targets {
            let Some(sl) = doc.slides.get_mut(*at) else { return Ok(false) };
            let sl = Arc::make_mut(sl);
            // The size that fits the smallest box, kept the same across the grid.
            let (w, h) = sl
                .shapes
                .iter()
                .filter(|sh| sh.name.starts_with(prefix))
                .filter_map(|sh| sh.xfrm.as_ref())
                .fold((f64::MAX, f64::MAX), |(w, h), x| (w.min(x.w), h.min(x.h)));
            let grid = Grid { rows: 1, left: 0.0, top: 0.0, cell_w: w, cell_h: h, col_gap: 0.0, row_gap: 0.0 };
            let size = grid.fit(texts);
            for (i, t) in texts.iter().enumerate() {
                let name = format!("{prefix}{}", letter(i));
                if let Some(sh) = sl.shapes.iter_mut().find(|sh| sh.name == name) {
                    let old = sh.text.as_ref().and_then(|b| b.paragraphs.first()).and_then(|p| p.runs.first()).and_then(|r| r.props.size);
                    if only.is_none_or(|o| o == i) || old != Some(size) {
                        sh.text = Some(body(&letter(i), t, size, color));
                    }
                }
            }
        }
        if let Some(sl) = doc.slides.get_mut(index) {
            let sl = Arc::make_mut(sl);
            sl.tags.retain(|(k, _)| k != SET_TAG);
            sl.tags.push((SET_TAG.to_string(), tag.clone()));
        }
        Ok(true)
    })?;
    if !complete {
        return redraw(s, index, state, questions);
    }
    s.execute("slide.notes", &json!({"text": notes(state, questions), "index": index}))?;
    Ok(has_answers.then_some(answers_at))
}

#[cfg(test)]
#[path = "tests_question_set.rs"]
mod tests;
