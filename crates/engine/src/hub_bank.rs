//! The Y11 revision hub's questions, baked into a private build of DeckCraft.
//!
//! `tools/hub-import/hub_import.py` reads the hub's checked practice recipes and its exam bank from
//! their folders on the teacher's computer and writes them, in DeckCraft's own formats, to a folder
//! outside any repository: `questions.json` (a question bank of templates), `manifest.json` (where
//! from, when), `exam/items/exam/hub.json` (the exam questions) and `exam/derived/exam_crops/`
//! (their pictures). A private build reads that folder at build time (`DECKCRAFT_HUB_BANK`, see
//! `apps/deckcraft/build.rs` and `apps/deckcraft-web/build.rs`) and gives the text here
//! ([`from_parts`]). Nothing is read at run time and nothing is imported from inside the app.
//!
//! Those questions are the school's and an exam board's, so they never ship with DeckCraft: the
//! repository, the public web build and public releases have none, and run with the built-in
//! practice questions and no exam questions. `packaging/web/check-public.sh` looks for the
//! importer's format mark, `deckcraft-hub-bank/1`, which this code must therefore never contain.
//!
//! In a build that has them, the hub's questions are the only ones offered (the owner's decision,
//! 2026-12-12): no built-in question is mixed in, so a year group the hub has none for (Years 7 to 9
//! so far) has no questions. [`with_fallback`], which used to fill those years from the built-in
//! bank, is kept but not used. Its exam questions are the only exam questions DeckCraft has; they
//! carry a strand and a skill, no year. Malformed entries are skipped and counted, never fatal.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::exam_library::{self, Item};
use crate::questions::{self, Bank, Question};
use crate::template::Template;

/// Who the questions are from, when the manifest does not say.
pub const DEFAULT_LABEL: &str = "Y11 revision hub";

const MAX_BYTES: usize = 32 << 20;
const MAX_ENTRIES: usize = 20_000;
const MAX_TEXT: usize = 600;

/// Where an exam question's picture comes from.
#[derive(Clone, Debug, Default)]
pub enum Pictures {
    /// None: the exam questions cannot be put on a slide.
    #[default]
    None,
    /// Inside the app: the picture's bytes by file name (`<paper>-Q<n>.png`).
    Baked(fn(&str) -> Option<&'static [u8]>),
    /// Files in a folder, by name: a private web site serves them beside the app (fetched as they
    /// are needed); tests use a scratch folder.
    Folder(String),
}

impl Pictures {
    /// The picture called `name`. In the browser a picture still on its way is an error whose
    /// text is `web_files::LOADING`.
    pub fn get(&self, name: &str) -> Result<Cow<'static, [u8]>, String> {
        if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
            return Err(format!("{name}: not a picture name"));
        }
        match self {
            Pictures::None => Err("this copy of DeckCraft has no exam question pictures".into()),
            Pictures::Baked(find) => find(name).map(Cow::Borrowed).ok_or_else(|| format!("no picture {name} in this copy of DeckCraft")),
            Pictures::Folder(dir) => crate::io::read_file(&format!("{}/{name}", dir.trim_end_matches('/'))).map(Cow::Owned),
        }
    }
}

/// The revision hub's questions, ready to use.
#[derive(Clone, Debug)]
pub struct HubBank {
    /// The hub's practice questions, and no others.
    pub bank: Bank,
    /// Who the questions are from, e.g. “Y11 revision hub”.
    pub label: String,
    /// When they were imported, as the importer wrote it (may be empty).
    pub imported_at: String,
    /// Practice questions and templates taken from the hub.
    pub from_hub: usize,
    /// Entries left out because they were malformed, repeated or failed their own checks.
    pub skipped: usize,
    /// Year groups whose practice questions come from the built-in bank: none, since the hub's
    /// questions are the only ones offered.
    pub fallback_years: Vec<String>,
    /// The hub's exam questions that can be used (checked, and with a picture when the pictures
    /// are in the app), by paper and question number.
    pub exam: Vec<Item>,
    /// Where the exam questions' pictures come from.
    pub pictures: Pictures,
    /// Built into this copy of the app (a private Mac build): an update published for everyone
    /// would not have these questions.
    pub baked: bool,
}

impl HubBank {
    /// The facts a teacher or a script sees: where the questions come from and how many.
    pub fn status(&self) -> Value {
        serde_json::json!({
            "source": "hub",
            "label": self.label,
            "importedAt": self.imported_at,
            "questions": self.from_hub,
            "skipped": self.skipped,
            "fallbackYears": self.fallback_years,
            "exam": self.exam.len(),
            "baked": self.baked,
        })
    }

    /// The exam question with this id.
    pub fn exam_item(&self, id: &str) -> Option<&Item> {
        self.exam.iter().find(|i| i.id == id)
    }
}

fn text_ok(t: &str) -> bool {
    !t.trim().is_empty() && t.chars().count() <= MAX_TEXT
}

/// The questions and templates in `json` that are well formed and pass their own checks, and how
/// many were left out. Fails only when the text is not a question bank at all.
pub fn parse_lenient(json: &str) -> Result<(Bank, usize), String> {
    if json.len() > MAX_BYTES {
        return Err("the imported question bank is too large".into());
    }
    let root: Value = serde_json::from_str(json).map_err(|e| format!("the imported question bank is damaged: {e}"))?;
    if !root.is_object() || root.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("not a question bank (version 1)".into());
    }
    let list = |k: &str| root.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let (raw_templates, raw_questions) = (list("templates"), list("questions"));
    let mut skipped = 0;
    let mut seen = HashSet::new();
    let mut templates = vec![];
    for v in raw_templates {
        match serde_json::from_value::<Template>(v) {
            Ok(t) if templates.len() < MAX_ENTRIES && !t.id.is_empty() && !seen.contains(&t.id) && t.check().is_ok() => {
                seen.insert(t.id.clone());
                templates.push(t);
            }
            _ => skipped += 1,
        }
    }
    let mut qs = vec![];
    for v in raw_questions {
        match serde_json::from_value::<Question>(v) {
            Ok(q)
                if qs.len() < MAX_ENTRIES
                    && !q.id.is_empty()
                    && !seen.contains(&q.id)
                    && text_ok(&q.text)
                    && questions::DIFFICULTIES.contains(&q.difficulty) =>
            {
                seen.insert(q.id.clone());
                qs.push(q);
            }
            _ => skipped += 1,
        }
    }
    let note = root.get("note").and_then(Value::as_str).unwrap_or_default().chars().take(MAX_TEXT).collect();
    Ok((Bank { version: 1, note, questions: qs, templates }, skipped))
}

/// `hub` with the built-in questions added for every year group the hub has none for (and the
/// built-in general questions, which have no year). Returns the bank and those year groups.
pub fn with_fallback(hub: Bank, built_in: Bank) -> (Bank, Vec<String>) {
    let covered: HashSet<String> =
        hub.questions.iter().map(Question::year_group).chain(hub.templates.iter().map(template_year)).filter(|y| !y.is_empty()).collect();
    let ids: HashSet<String> = hub.questions.iter().map(|q| q.id.clone()).chain(hub.templates.iter().map(|t| t.id.clone())).collect();
    let mut years: Vec<String> = vec![];
    let mut keep = |year: String, id: &str| {
        if ids.contains(id) || covered.contains(&year) {
            return false;
        }
        if !year.is_empty() && !years.contains(&year) {
            years.push(year);
        }
        true
    };
    let mut bank = hub;
    let extra_t: Vec<Template> = built_in.templates.into_iter().filter(|t| keep(template_year(t), &t.id)).collect();
    let extra_q: Vec<Question> = built_in.questions.into_iter().filter(|q| keep(q.year_group(), &q.id)).collect();
    bank.templates.extend(extra_t);
    bank.questions.extend(extra_q);
    years.sort_by_key(|y| y.trim_start_matches('Y').parse::<u32>().unwrap_or(u32::MAX));
    (bank, years)
}

/// A template's year group, worked out as a question's is.
fn template_year(t: &Template) -> String {
    Question { year: t.year.clone(), source: t.source.clone(), ..Question::default() }.year_group()
}

/// Questions are chosen by skill alone, so a skill the hub teaches in two places (Foundation and
/// Higher) is one skill: later entries of the same topic and name take the first one's `source`,
/// which is what names a skill (`Question::skill_key`). Their year is left as it was.
fn one_entry_per_skill(bank: &mut Bank) {
    let mut first: HashMap<(String, String), String> = HashMap::new();
    let entries = bank
        .templates
        .iter_mut()
        .map(|t| (&t.topic, &t.subtopic, &mut t.source))
        .chain(bank.questions.iter_mut().map(|q| (&q.topic, &q.subtopic, &mut q.source)));
    for (topic, subtopic, source) in entries {
        if source.is_empty() || subtopic.trim().is_empty() {
            continue;
        }
        let name = (topic.trim().to_lowercase(), subtopic.trim().to_lowercase());
        source.clone_from(first.entry(name).or_insert_with(|| source.clone()));
    }
}

/// The hub's questions from the importer's files' text: `bank` (`questions.json`), `manifest`
/// (`manifest.json`) and `exam` (`exam/items/exam/hub.json`), any of which may be missing, and
/// where the exam pictures are. No built-in question is added. Fails when there is nothing usable at all, or a file is not what it should be.
pub fn from_parts(bank: Option<&str>, manifest: Option<&str>, exam: Option<&str>, pictures: Pictures) -> Result<HubBank, String> {
    let (mut hub, skipped) = match bank.filter(|t| !t.trim().is_empty()) {
        Some(text) => parse_lenient(text)?,
        None => (Bank { version: 1, note: String::new(), questions: vec![], templates: vec![] }, 0),
    };
    let from_hub = hub.questions.len() + hub.templates.len();
    one_entry_per_skill(&mut hub);
    let mut items = match exam.filter(|t| !t.trim().is_empty()) {
        Some(text) => {
            if text.len() > MAX_BYTES {
                return Err("the revision hub's exam questions are too large".into());
            }
            exam_library::parse_sorted(text)?
        }
        None => vec![],
    };
    items.retain(Item::usable);
    if let Pictures::Baked(find) = &pictures {
        items.retain(|i| find(&i.crop_name()).is_some());
    }
    items.truncate(MAX_ENTRIES);
    if from_hub == 0 && items.is_empty() {
        return Err(format!("the revision hub's questions have nothing usable ({skipped} left out)"));
    }
    let m: Value = manifest.and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    let field = |k: &str, max: usize| m.get(k).and_then(Value::as_str).map(|s| s.chars().take(max).collect::<String>()).unwrap_or_default();
    let label = Some(field("label", 60)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_LABEL.to_string());
    Ok(HubBank {
        bank: hub,
        label,
        imported_at: field("importedAt", 40),
        from_hub,
        skipped,
        fallback_years: vec![],
        exam: items,
        pictures,
        baked: false,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use serde_json::json;

    use super::*;

    fn template(id: &str, year: &str) -> Value {
        json!({"id": id, "topic": "Algebra", "subtopic": "Made up", "difficulty": 2, "year": year,
               "vars": [["a", {"int": [2, 9]}]], "calc": [["b", "a * 2"]], "check": ["b == 2 * a"],
               "text": "Double $[[a]]$", "answer": "$[[b]]$"})
    }

    fn bank(templates: Vec<Value>) -> String {
        json!({"version": 1, "templates": templates, "questions": []}).to_string()
    }

    #[test]
    fn bad_entries_are_skipped_and_counted() {
        let mut wrong = template("wrong", "Y11");
        wrong["check"] = json!(["b == 3 * a"]);
        let text = bank(vec![template("ok", "Y11"), template("ok", "Y11"), wrong, json!({"id": 5}), json!("nonsense")]);
        let (b, skipped) = parse_lenient(&text).unwrap();
        assert_eq!(b.templates.len(), 1);
        assert_eq!(skipped, 4);
    }

    #[test]
    fn damaged_or_foreign_files_are_refused_without_panic() {
        for text in ["", "{", "[]", "{\"version\": 2}", "\"x\""] {
            assert!(parse_lenient(text).is_err(), "{text}");
        }
        assert!(from_parts(Some(&bank(vec![])), None, None, Pictures::None).is_err());
    }

    #[test]
    fn a_skill_taught_in_two_units_is_one_skill_and_keeps_its_years() {
        let mut low = template("low", "Y10");
        low["source"] = json!("Y10 Foundation Autumn B2 Made up · S1 Made up");
        let mut high = template("high", "Y11");
        high["source"] = json!("Y11 Higher Autumn B2 Made up · S1 Made up");
        high["difficulty"] = json!(3);
        let hub = from_parts(Some(&bank(vec![low, high])), None, None, Pictures::None).unwrap();
        let skills = crate::cmd::question_set::set_skills(&hub.bank);
        assert_eq!(skills.len(), 1, "{:?}", skills.iter().map(|s| &s.key).collect::<Vec<_>>());
        assert_eq!(skills[0].levels, [0, 1, 1, 0]);
        assert_eq!(hub.bank.templates.iter().map(|t| t.year.as_str()).collect::<Vec<_>>(), ["Y10", "Y11"]);
    }

    #[test]
    fn a_build_with_the_hub_offers_no_built_in_question() {
        let exam = json!({"schema": "maths-workspace.items/2", "items": []}).to_string();
        let hub = from_parts(Some(&bank(vec![template("hub-1", "Y11")])), None, Some(&exam), Pictures::None).unwrap();
        assert_eq!(hub.bank.templates.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["hub-1"]);
        assert!(hub.bank.questions.is_empty() && hub.fallback_years.is_empty());
    }

    #[test]
    fn built_in_questions_fill_only_the_year_groups_the_hub_lacks() {
        let built_in = questions::starter().unwrap();
        let built_in_y7 = built_in.templates.iter().filter(|t| template_year(t) == "Y7").count();
        let built_in_y11 = built_in.templates.iter().filter(|t| template_year(t) == "Y11").count();
        assert!(built_in_y7 > 0 && built_in_y11 > 0);
        let (hub, _) = parse_lenient(&bank(vec![template("hub-1", "Y11")])).unwrap();
        let (merged, years) = with_fallback(hub, built_in);
        let count = |y: &str| merged.templates.iter().filter(|t| template_year(t) == y).count();
        assert_eq!(count("Y11"), 1, "the hub replaces the built-in Y11 questions");
        assert_eq!(count("Y7"), built_in_y7, "Y7 keeps the built-in questions");
        assert!(years.contains(&"Y7".to_string()) && !years.contains(&"Y11".to_string()));
    }

    #[test]
    fn the_manifest_names_the_source() {
        let hub =
            from_parts(Some(&bank(vec![template("hub-1", "Y11")])), Some(r#"{"label": "My hub", "importedAt": "2026-12-09"}"#), None, Pictures::None)
                .unwrap();
        assert_eq!(hub.label, "My hub");
        assert_eq!(hub.from_hub, 1);
        let plain = from_parts(Some(&bank(vec![template("hub-1", "Y11")])), Some("{damaged"), None, Pictures::None).unwrap();
        assert_eq!(plain.label, DEFAULT_LABEL);
    }

    fn exam_file() -> String {
        let item = |n: u32, status: &str| {
            json!({"id": format!("exam-TEST-1H-Q{n}"), "kind": "question", "tier": "Higher", "status": status, "text": "",
                   "parts": [], "answer": "x = 1", "source": {"record": "TEST-1H", "question": n},
                   "exam": {"exam_board": "Test board", "calculator": "calculator", "total_marks": 3, "paper": "1H",
                            "strand": "Algebra", "topic": "Made-up skill", "source_type": "past_paper"}})
        };
        json!({"schema": "maths-workspace.items/2", "items": [item(2, "checked"), item(1, "checked"), item(3, "needs_person")]}).to_string()
    }

    fn only_q1(name: &str) -> Option<&'static [u8]> {
        (name == "TEST-1H-Q1.png").then_some(b"png".as_slice())
    }

    #[test]
    fn exam_questions_alone_are_enough_and_held_back_or_unpictured_ones_are_left_out() {
        let hub = from_parts(None, None, Some(&exam_file()), Pictures::None).unwrap();
        assert_eq!(hub.from_hub, 0);
        assert_eq!(hub.exam.iter().map(|i| i.question).collect::<Vec<_>>(), vec![1, 2], "in paper order, the held-back one left out");
        assert!(hub.bank.templates.is_empty() && hub.bank.questions.is_empty(), "no built-in question stands in");
        let baked = from_parts(None, None, Some(&exam_file()), Pictures::Baked(only_q1)).unwrap();
        assert_eq!(baked.exam.len(), 1, "a baked question with no picture is left out");
        assert_eq!(baked.pictures.get("TEST-1H-Q1.png").unwrap().as_ref(), b"png");
        assert!(baked.pictures.get("TEST-1H-Q2.png").is_err());
        assert!(baked.pictures.get("../x.png").is_err());
        assert!(Pictures::None.get("TEST-1H-Q1.png").is_err());
        assert_eq!(baked.status()["exam"], 1);
    }

    #[test]
    fn nothing_usable_or_damaged_exam_files_are_refused_without_panic() {
        assert!(from_parts(None, None, None, Pictures::None).is_err());
        assert!(from_parts(Some(""), Some(""), Some(""), Pictures::None).is_err());
        assert!(from_parts(None, None, Some("{damaged"), Pictures::None).is_err());
        assert!(from_parts(None, None, Some("[]"), Pictures::None).is_err());
    }
}
