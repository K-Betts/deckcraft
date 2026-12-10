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
pub const DEFAULT_COUNT: usize = 8;
/// The most columns a set is laid out in (0 means "choose for me").
pub const MAX_COLUMNS: u8 = 3;
/// The names of the boxes holding a question (with its letter) and an answer start with these.
pub const QUESTION_SHAPE: &str = "Set question ";
const ANSWER_SHAPE: &str = "Set answer ";
/// Tries to find numbers that give a question not already on the slide.
const FRESH_TRIES: u64 = 40;
const TEXT: &str = "#1F2937";
/// The colour of an answer on the set's own slide.
const ANSWER_ACCENT: &str = "#0E7C66";
/// The names of the answer boxes on the set's slide start with this.
pub const ANSWER_ON_SLIDE: &str = "Set shown answer ";
const ACCENT: &str = "#2F6FB0";
const ANSWER_TEXT: &str = "#14532D";

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "questions.insertSet",
            "Question Set",
            ["Insert", "Slides From"],
            None,
            "{skill?: a skill key (see questions.skills), search?: what a teacher types (the best match is used when there is no skill), difficulty?: 1-4 (support, core, stretch, exam style; default core, or the skill's nearest level), count?: 4-12 (default 8), columns?: 0-3 (0 = choose), title?: text (default the shared instruction, else the skill's name), inline?: bool (default true: each answer right after its question, appearing one per click), answers?: bool (an answers slide after it; the answers are always in the notes), seed?: number, bank?: path, bankJson?: a question bank as JSON text, at?: index for the new slide, replace?: index of a slide to replace (turn it into this set)} → {index, count, questions: [text], answersIndex?}",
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
            "{index?: the set's slide, skill?, difficulty?: 1-4, count?: 4-12, columns?: 0-3, title?, inline?: bool, answers?: bool, seed?, bank?, bankJson?} → {index, count, questions: [text], answersIndex?} (a new skill or level makes new questions; a new count keeps the ones already there)",
            has_doc,
            set_options
        ),
        cmd!(
            query "questions.skills",
            "Question Set Skills",
            [],
            None,
            "{search?: words as a teacher types them (synonyms and fractions like 1/3 and 1/6 count), bank?, bankJson?} → {skills: [{key, name, strand, year, levels: [support, core, stretch, exam style] (question types at each), example}]} (best match first when searching)",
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
    /// Each answer is on the slide right after its question, appearing on a click.
    #[serde(default = "yes")]
    pub inline: bool,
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

fn yes() -> bool {
    true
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
    /// One question of the skill (at its first level), to show what it looks like.
    pub example: String,
    /// The words of its questions, its block and source, for searching.
    pub about: String,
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

// ── finding a skill from what a teacher types ──────────────────────────────────────────────────

/// Words that mean the same thing when looking for a skill.
fn canonical(w: &str) -> Option<&'static str> {
    Some(match w {
        "add" | "adding" | "addition" | "sum" | "sums" | "plus" | "total" | "+" => "add",
        "subtract" | "subtracting" | "subtraction" | "minus" | "take" | "difference" | "−" | "-" => "subtract",
        "multiply" | "multiplying" | "multiplication" | "times" | "product" | "×" => "multiply",
        "divide" | "dividing" | "division" | "÷" => "divide",
        "denominator" | "denominators" | "denom" | "denoms" | "bottom" => "denominator",
        "numerator" | "numerators" | "top" => "numerator",
        "fraction" | "fractions" | "frac" | "fracs" => "fraction",
        "same" | "equal" => "same",
        "multiple" | "multiples" | "related" => "multiple",
        "different" | "unlike" | "any" | "unrelated" => "different",
        "equation" | "equations" => "equation",
        "negative" | "negatives" | "directed" => "negative",
        _ => return None,
    })
}

const STOP: [&str; 32] = [
    "a",
    "an",
    "the",
    "with",
    "of",
    "and",
    "to",
    "in",
    "for",
    "e",
    "g",
    "eg",
    "where",
    "each",
    "other",
    "one",
    "is",
    "are",
    "question",
    "questions",
    "some",
    "on",
    "by",
    "my",
    "me",
    "i",
    "it",
    "its",
    "their",
    "them",
    "that",
    "this",
];

/// The words of `text` as a search sees them: lower case, plurals and synonyms folded.
fn words(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out: Vec<String> = vec![];
    for raw in lower.split(|c: char| !(c.is_alphanumeric() || c == '+' || c == '−' || c == '×' || c == '÷')) {
        if raw.is_empty() || STOP.contains(&raw) || raw.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let w = match canonical(raw) {
            Some(c) => c.to_string(),
            None if raw.len() > 4 && raw.ends_with('s') && !raw.ends_with("ss") => raw.trim_end_matches('s').to_string(),
            None => raw.to_string(),
        };
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// What fractions written in the search ("1/3 and 1/6") say about the denominators.
fn fraction_words(text: &str) -> Vec<&'static str> {
    let mut dens: Vec<u64> = vec![];
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '/' {
            let before = chars[..i].iter().rev().take_while(|c| c.is_ascii_digit()).count();
            let after: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_digit()).collect();
            if before > 0 && !after.is_empty() {
                dens.extend(after.parse::<u64>().ok().filter(|d| *d > 0));
            }
        }
        i += 1;
    }
    if dens.len() < 2 {
        return if dens.is_empty() { vec![] } else { vec!["fraction"] };
    }
    let (lo, hi) = (dens.iter().min().copied().unwrap_or(1), dens.iter().max().copied().unwrap_or(1));
    let kind = if lo == hi {
        "same"
    } else if dens.iter().all(|d| hi % d == 0) {
        "multiple"
    } else {
        "different"
    };
    let op = if text.contains('-') || text.contains('−') { "subtract" } else { "add" };
    vec!["fraction", "denominator", kind, op]
}

/// A skill found by a search, best first.
#[derive(Clone, Debug)]
pub struct SkillHit {
    pub skill: SetSkill,
    pub score: u32,
}

/// The skills that fit what a teacher typed, best first, at most `limit`: matched on the skill's
/// name (most), its keywords, then its strand, block and the words of its questions. Synonyms
/// count (adding, sum, plus), and fractions typed as an example ("1/3 and 1/6") count as what
/// they show (one denominator a multiple of the other).
pub fn search_skills(bank: &Bank, query: &str, limit: usize) -> Vec<SkillHit> {
    search_in(&set_skills(bank), query, limit)
}

/// [`search_skills`] over a list of skills already worked out.
pub fn search_in(skills: &[SetSkill], query: &str, limit: usize) -> Vec<SkillHit> {
    let mut q = words(query);
    let shown = fraction_words(query);
    // What typed fractions show about their denominators counts more than any one word.
    let kind = shown.get(2).copied();
    for w in shown {
        if !q.iter().any(|x| x == w) {
            q.push(w.to_string());
        }
    }
    if q.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u32, usize, usize, SetSkill)> = vec![];
    for sk in skills.iter().cloned() {
        let name = words(&sk.name);
        let keys = words(&sk.keywords.join(" "));
        let rest = words(&format!("{} {} {}", sk.strand, sk.year, sk.about));
        let mut score = 0;
        let mut matched = 0;
        for w in &q {
            let prefix = |list: &[String]| w.len() >= 4 && list.iter().any(|h| h.starts_with(w.as_str()));
            let got = if name.contains(w) {
                6
            } else if keys.contains(w) {
                3
            } else if rest.contains(w) {
                2
            } else if prefix(&name) {
                3
            } else if prefix(&keys) || prefix(&rest) {
                1
            } else {
                0
            };
            if got > 0 {
                matched += 1;
            }
            score += got;
        }
        // Most of what was typed must be there.
        if matched == 0 || matched * 2 < q.len() {
            continue;
        }
        if let Some(k) = kind
            && name.iter().any(|n| n == k)
        {
            score += 6;
        }
        let extra = name.iter().filter(|n| !q.contains(n)).count();
        hits.push((score, q.len() - matched, extra, sk));
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    hits.into_iter().take(limit).map(|(score, _, _, skill)| SkillHit { skill, score }).collect()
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
                out.push(SetSkill {
                    key,
                    name,
                    strand: q.topic.clone(),
                    year: q.year_group(),
                    levels: [0; 4],
                    keywords: vec![],
                    example: String::new(),
                    about: q.source.clone(),
                });
                out.len() - 1
            }
        };
        let sk = &mut out[at];
        // The example is the easiest level's question.
        let lowest = sk.levels.iter().position(|n| *n > 0).map(|i| i + 1).unwrap_or(9);
        if sk.example.is_empty() || usize::from(q.difficulty) < lowest {
            sk.example = q.text.clone();
        }
        if sk.about.len() < 2000 {
            sk.about.push(' ');
            sk.about.push_str(&crate::latex::plain(&q.text));
        }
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
    let found =
        match (str_param(p, "skill").map(str::trim).filter(|k| !k.is_empty()), str_param(p, "search").map(str::trim).filter(|k| !k.is_empty())) {
            (Some(k), _) => k.to_string(),
            (None, Some(words)) => search_skills(&bank, words, 1)
                .into_iter()
                .next()
                .map(|h| h.skill.key)
                .ok_or_else(|| bad(cmd, format!("no skill matches “{words}”; try other words")))?,
            (None, None) => return Err(bad(cmd, "say which `skill` (see questions.skills), or `search` words")),
        };
    let skill = found.as_str();
    let difficulty = match level_param(cmd, p)? {
        Some(d) => d,
        None => set_skills(&bank).iter().find(|k| k.key == skill).map(SetSkill::default_level).unwrap_or(2),
    };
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
        inline: bool_param(p, "inline").unwrap_or(true),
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
    if let Some(a) = bool_param(p, "inline") {
        state.inline = a;
    }
    let questions = set_questions(cmd, &bank, &state)?;
    let same_layout = state.items.len() == old.items.len()
        && state.columns == old.columns
        && state.title == old.title
        && state.lead == old.lead
        && state.inline == old.inline;
    let answers = if same_layout { refresh(s, index, &state, &questions, None)? } else { redraw(s, index, &state, &questions)? };
    Ok(result(index, &questions, answers))
}

fn list_skills(s: &mut Session, p: &Value) -> Result<Value> {
    let bank = bank_from(s, p, "questions.skills")?;
    let words = str_param(p, "search").unwrap_or("").trim();
    let found: Vec<SetSkill> =
        if words.is_empty() { set_skills(&bank) } else { search_skills(&bank, words, 50).into_iter().map(|h| h.skill).collect() };
    let skills: Vec<Value> = found
        .into_iter()
        .map(|k| json!({"key": k.key, "name": k.name, "strand": k.strand, "year": k.year, "levels": k.levels, "example": k.example}))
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

/// One left-aligned paragraph: the letter (`a)`) and a tab when there is one, then words and
/// inline equations (`$…$`). The letter hangs: wrapped lines line up with the question, not the
/// letter. A fraction stays in the line as an inline equation (`m:oMath`), as PowerPoint stores
/// maths typed among words, so the letter and the question share a baseline.
fn line_paragraph(label: Option<&str>, text: &str, size: f64, color: &str) -> Paragraph {
    use crate::latex::{Segment, segments};
    let fill = fill_of(color);
    let props = RunProps { size: Some(size), fill: Some(fill.clone()), ..Default::default() };
    let label_props = RunProps { bold: Some(true), fill: Some(fill_of(ACCENT)), ..props.clone() };
    let lead = label.map(|l| [Run::with(l.to_string(), label_props), Run::with("\t", props.clone())]).into_iter().flatten();
    let runs = lead
        .chain(segments(text).into_iter().map(|seg| match seg {
            Segment::Text(t) => Run::with(t, props.clone()),
            Segment::Math(m) => {
                let parsed = crate::equation::parse(&m);
                Run {
                    text: crate::equation::to_plain(&parsed),
                    props: RunProps { font: Some("Cambria Math".into()), ..props.clone() },
                    // The colour goes in the maths' own run properties too, where PowerPoint reads it.
                    kind: RunKind::Math {
                        omml: crate::equation::to_omml_inline_sized(&parsed, Some(size)).replace(
                            "i=\"1\"><a:latin",
                            &format!("i=\"1\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill><a:latin", color.trim_start_matches('#')),
                        ),
                    },
                }
            }
        }))
        .collect();
    let mut para = Paragraph { runs, ..Default::default() };
    para.props.align = Some(Align::Left);
    if label.is_some() {
        let hang = Grid::label(size);
        para.props.margin_left = Some(hang);
        para.props.indent = Some(-hang);
    }
    para
}

/// A question (with its letter) or an answer, in a box that is sized to its text.
fn body(label: Option<&str>, text: &str, size: f64, color: &str) -> TextBody {
    let mut body = TextBody { paragraphs: vec![line_paragraph(label, text, size, color)], ..Default::default() };
    body.body.wrap = Some(false);
    body.body.anchor = Some(if label.is_some() { Anchor::Top } else { Anchor::Middle });
    body.body.autofit = Some(AutoFit::Shape);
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

/// What goes after a question on the slide: "= ½" for a sum to work out, the answer alone when
/// it is a statement of its own ("x = 3") or the question is not a calculation.
pub fn answer_after(question: &str, answer: &str) -> String {
    let has_equals = crate::latex::plain(answer).contains('=');
    let sum = match split_lead(question) {
        // A bare sum ("$3 - 5$") with no words round it.
        None => crate::latex::segments(question).iter().all(|g| match g {
            crate::latex::Segment::Text(t) => !t.chars().any(char::is_alphabetic),
            crate::latex::Segment::Math(_) => true,
        }),
        Some((lead, _)) => {
            let l = lead.to_lowercase();
            ["work out", "calculate", "evaluate", "simplify", "expand", "factoris", "factoriz"].iter().any(|w| l.starts_with(w))
        }
    };
    if sum && !has_equals { format!("= {answer}") } else { answer.to_string() }
}

/// Maths as plain text for the notes, with a mixed number kept apart from its fraction
/// ("1 1/4", never "11/4").
pub fn notes_text(text: &str) -> String {
    let mut spaced = String::with_capacity(text.len() + 8);
    let mut prev: Option<char> = None;
    for (i, c) in text.char_indices() {
        if c == '\\' && prev.is_some_and(|p| p.is_ascii_digit()) && text[i..].starts_with("\\frac") {
            spaced.push_str("$ $");
        }
        spaced.push(c);
        prev = Some(c);
    }
    plain_answer(&spaced).replace("  ", " ")
}

/// The speaker notes: the answers, and what the set practises.
fn notes(state: &SetState, questions: &[Question]) -> String {
    let mut out = String::from("Answers:\n");
    for (i, q) in questions.iter().enumerate() {
        out.push_str(&format!("{} {}    ({})\n", letter(i), notes_text(&q.answer), notes_text(&q.text)));
    }
    let level = questions::LEVEL_NAMES.get(usize::from(state.difficulty).saturating_sub(1)).copied().unwrap_or("");
    out.push_str(&format!("\nSkill: {} ({level})", state.skill_name));
    if state.inline {
        out.push_str("\nEach click shows the next answer.");
    }
    out
}

/// One cell of a grid: the question (with its letter) and, when the answers are on the slide,
/// its answer right after it.
struct Cell<'a> {
    question: &'a str,
    answer: Option<String>,
}

fn shape_xfrm(s: &Session, index: usize, id: u64) -> Option<deckcraft_geom::Xfrm> {
    s.doc().ok()?.doc.slides.get(index)?.shapes.iter().find(|sh| u64::from(sh.id.0) == id)?.xfrm
}

fn edit_shape(s: &mut Session, index: usize, id: u64, f: impl FnOnce(&mut deckcraft_model::Shape)) -> Result<()> {
    s.edit(|doc, _| {
        if let Some(sl) = doc.slides.get_mut(index)
            && let Some(sh) = Arc::make_mut(sl).shapes.iter_mut().find(|sh| u64::from(sh.id.0) == id)
        {
            f(sh);
        }
        Ok(())
    })
}

/// Sizes the question box at `q` to its text inside `cell` (wrapping only when it must), and
/// puts the answer box `a` right after it on the same line. The slide at `index` is current.
fn place(s: &mut Session, index: usize, q: u64, a: Option<u64>, cell: [f64; 4]) -> Result<()> {
    use deckcraft_model::ShapeId;
    let fit = |s: &mut Session, id: u64| super::text::fit_text_box(s, ShapeId(u32::try_from(id).unwrap_or(0)));
    let answer_w = match a {
        Some(a) => {
            fit(s, a)?;
            shape_xfrm(s, index, a).map(|x| x.w).unwrap_or(0.0) + 6.0
        }
        None => 0.0,
    };
    fit(s, q)?;
    let room = (cell[2] - answer_w - 30.0).max(cell[2] * 0.5);
    if shape_xfrm(s, index, q).is_some_and(|x| x.w > room) {
        // Too long for one line beside its answer: wrap it in the room there is.
        edit_shape(s, index, q, |sh| {
            if let Some(x) = sh.xfrm.as_mut() {
                x.w = room;
            }
            if let Some(t) = sh.text.as_mut() {
                t.body.wrap = Some(true);
            }
        })?;
        fit(s, q)?;
    }
    // A statement ("x = 3") stands a little apart from its question; "= ½" follows on.
    let gap = match a {
        Some(a) => {
            let st = s.doc()?;
            let sh = st.doc.slides.get(index).and_then(|sl| sl.shapes.iter().find(|sh| u64::from(sh.id.0) == a));
            let text = sh.and_then(|sh| sh.text.as_ref()).map(|t| t.paragraphs.iter().map(|p| p.text()).collect::<String>()).unwrap_or_default();
            let size = sh.and_then(|sh| sh.text.as_ref()?.paragraphs.first()?.runs.first()?.props.size).unwrap_or(20.0);
            if text.trim_start().starts_with('=') { 0.0 } else { size * 1.2 }
        }
        None => 0.0,
    };
    if let (Some(a), Some(qx)) = (a, shape_xfrm(s, index, q)) {
        edit_shape(s, index, a, |sh| {
            if let Some(x) = sh.xfrm.as_mut() {
                // Level with the question's first line, just after its end.
                let one_line = qx.h.min(x.h.max(1.0) * 1.8);
                x.x = (qx.x + qx.w - 2.0 + gap).min(cell[0] + cell[2] - x.w).max(qx.x);
                x.y = qx.y;
                x.h = one_line.max(x.h);
            }
            if let Some(t) = sh.text.as_mut() {
                t.body.autofit = Some(AutoFit::None);
            }
        })?;
    }
    Ok(())
}

fn slide_size(s: &Session) -> Result<(f64, f64)> {
    let d = &s.doc()?.doc;
    Ok((d.slide_size.width.max(320.0), d.slide_size.height.max(240.0)))
}

/// The grid of `cells` and the text size that fits them.
fn layout(cells: &[Cell], columns: u8, w: f64, h: f64) -> (Grid, f64) {
    let joined: Vec<String> = cells.iter().map(|c| format!("{} {}", c.question, c.answer.as_deref().unwrap_or(""))).collect();
    let texts: Vec<&str> = joined.iter().map(String::as_str).collect();
    let grid = Grid::new(cells.len(), columns, &texts, w, h);
    let size = grid.fit(&texts);
    (grid, size)
}

/// A titled slide of `cells` at `at`; returns its index. Answers on the slide appear one per
/// click, in letter order.
fn draw_grid(s: &mut Session, title: &str, cells: &[Cell], columns: u8, shape: &str, color: &str, at: usize) -> Result<usize> {
    s.execute("slide.new", &json!({"layout": "titleOnly", "title": title, "at": at}))?;
    let index = s.doc()?.selection.slide;
    s.execute("slide.rename", &json!({"name": title, "index": index}))?;
    let (w, h) = slide_size(s)?;
    let title_id = s.doc()?.doc.slides.get(index).and_then(|sl| sl.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).map(|x| x.id.0));
    let u = (w / 960.0).min(h / 540.0);
    if let Some(id) = title_id {
        s.execute("shape.setBounds", &json!({"ids": [id], "x": 44.0 * u, "y": 18.0 * u, "w": w - 88.0 * u, "h": 60.0 * u}))?;
        edit_runs(s, u64::from(id), |r| r.size = Some(34.0 * u))?;
    }
    let (grid, size) = layout(cells, columns, w, h);
    let mut answers = vec![];
    for (i, c) in cells.iter().enumerate() {
        let cell = grid.cell(i);
        let q = text_box(s, format!("{shape}{}", letter(i)), cell, body(Some(&letter(i)), c.question, size, color))?;
        let a = match &c.answer {
            Some(text) => Some(text_box(s, format!("{ANSWER_ON_SLIDE}{}", letter(i)), cell, body(None, text, size, ANSWER_ACCENT))?),
            None => None,
        };
        place(s, index, q, a, cell)?;
        answers.extend(a);
    }
    for a in answers {
        s.execute("animation.add", &json!({"ids": [a], "effect": "appear", "start": "onClick"}))?;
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

fn question_cells<'a>(state: &SetState, questions: &'a [Question]) -> Vec<Cell<'a>> {
    questions.iter().map(|q| Cell { question: state.on_slide(&q.text), answer: state.inline.then(|| answer_after(&q.text, &q.answer)) }).collect()
}

/// Draws the separate answers slide after the set at `index`.
fn draw_answers_slide(s: &mut Session, state: &SetState, questions: &[Question], index: usize) -> Result<usize> {
    let cells: Vec<Cell> = questions.iter().map(|q| Cell { question: q.answer.as_str(), answer: None }).collect();
    let a = draw_grid(s, &format!("Answers: {}", state.title.trim_end_matches(':')), &cells, state.columns, ANSWER_SHAPE, ANSWER_TEXT, index + 1)?;
    s.execute("slide.notes", &json!({"text": format!("Answers to “{}”.", state.title), "index": a}))?;
    set_tag(s, a, ANSWERS_TAG, "1".into())?;
    Ok(a)
}

/// Draws the set (and its answers slide) at `at`. With `replacing`, the slide now just after the
/// new one is the slide it replaces, and is removed. Returns the set's index and the answers'.
fn draw(s: &mut Session, state: &SetState, questions: &[Question], at: usize, replacing: bool) -> Result<(usize, Option<usize>)> {
    let index = draw_grid(s, &state.title, &question_cells(state, questions), state.columns, QUESTION_SHAPE, TEXT, at)?;
    s.execute("slide.notes", &json!({"text": notes(state, questions), "index": index}))?;
    let tag = serde_json::to_string(state).map_err(|e| bad("questions.insertSet", e.to_string()))?;
    set_tag(s, index, SET_TAG, tag)?;
    if replacing {
        s.execute("slide.delete", &json!({"index": index + 1}))?;
    }
    let answers = if state.answers { Some(draw_answers_slide(s, state, questions, index)?) } else { None };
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

/// New questions (and answers) in the boxes already on the slide, so a box the teacher moved
/// stays where it is and the answers keep their click animations; each answer moves to just
/// after its new question. `only`: just that question changed. Falls back to drawing the slide
/// again when its boxes are not all there.
fn refresh(s: &mut Session, index: usize, state: &SetState, questions: &[Question], only: Option<usize>) -> Result<Option<usize>> {
    let answers_at = index + 1;
    let has_answers = s.doc()?.doc.slides.get(answers_at).is_some_and(|sl| sl.tags.iter().any(|(k, _)| k == ANSWERS_TAG));
    if has_answers != state.answers {
        return redraw(s, index, state, questions);
    }
    let cells = question_cells(state, questions);
    // The boxes by letter: (question, answer).
    let ids: Option<Vec<(u64, Option<u64>)>> = {
        let st = s.doc()?;
        let sl = st.doc.slides.get(index).ok_or_else(|| bad("questions.rerollAll", "no such slide"))?;
        let find = |name: String| sl.shapes.iter().find(|sh| sh.name == name && sh.xfrm.is_some()).map(|sh| u64::from(sh.id.0));
        let count = |prefix: &str| sl.shapes.iter().filter(|sh| sh.name.starts_with(prefix)).count();
        let answers_here = count(ANSWER_ON_SLIDE);
        let expected = if state.inline { cells.len() } else { 0 };
        if count(QUESTION_SHAPE) != cells.len() || answers_here != expected {
            None
        } else {
            (0..cells.len())
                .map(|i| {
                    let q = find(format!("{QUESTION_SHAPE}{}", letter(i)))?;
                    let a = if state.inline { Some(find(format!("{ANSWER_ON_SLIDE}{}", letter(i)))?) } else { None };
                    Some((q, a))
                })
                .collect()
        }
    };
    let Some(ids) = ids else { return redraw(s, index, state, questions) };
    let (w, h) = slide_size(s)?;
    let (grid, size) = layout(&cells, state.columns, w, h);
    // Measuring text needs its slide to be the current one; the teacher's place is kept.
    let was = s.doc()?.selection.slide;
    s.execute("slide.go", &json!({"index": index}))?;
    for (i, (c, (q, a))) in cells.iter().zip(&ids).enumerate() {
        let old_size = s
            .doc()?
            .doc
            .slides
            .get(index)
            .and_then(|sl| sl.shapes.iter().find(|sh| u64::from(sh.id.0) == *q))
            .and_then(|sh| sh.text.as_ref()?.paragraphs.first()?.runs.first()?.props.size);
        if only.is_some_and(|o| o != i) && old_size == Some(size) {
            continue;
        }
        let x = shape_xfrm(s, index, *q).unwrap_or_default();
        let qb = body(Some(&letter(i)), c.question, size, TEXT);
        edit_shape(s, index, *q, |sh| sh.text = Some(qb))?;
        if let (Some(a), Some(text)) = (a, &c.answer) {
            let ab = body(None, text, size, ANSWER_ACCENT);
            edit_shape(s, index, *a, |sh| sh.text = Some(ab))?;
        }
        // The cell starts where the teacher left the question; it is as wide as the grid's.
        let cell = [x.x, x.y, grid.cell(i)[2].min(w - x.x).max(40.0), grid.cell(i)[3]];
        place(s, index, *q, *a, cell)?;
    }
    if was != index {
        s.execute("slide.go", &json!({"index": was}))?;
    }
    let tag = serde_json::to_string(state).map_err(|e| bad("questions.rerollAll", e.to_string()))?;
    set_tag(s, index, SET_TAG, tag)?;
    s.execute("slide.notes", &json!({"text": notes(state, questions), "index": index}))?;
    if has_answers {
        s.execute("slide.delete", &json!({"index": answers_at}))?;
        draw_answers_slide(s, state, questions, index)?;
        s.execute("slide.go", &json!({"index": was.min(s.doc()?.doc.slides.len().saturating_sub(1))}))?;
    }
    Ok(has_answers.then_some(answers_at))
}

#[cfg(test)]
#[path = "tests_question_set.rs"]
mod tests;
