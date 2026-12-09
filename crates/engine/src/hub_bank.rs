//! Question banks imported from the Y11 revision hub, used in place of the built-in bank.
//!
//! `tools/hub-import/hub_import.py` reads the hub's checked practice recipes and its exam bank from
//! their folders on the teacher's computer and writes them, in DeckCraft's own formats, to a folder
//! beside the app's settings (see [`DIR`]): `questions.json` (a question bank of templates),
//! `manifest.json` (where from, when) and `exam/` (a Question Library folder). Those questions are
//! the school's and an exam board's, so they never ship with DeckCraft: a private web build may
//! carry them, the public one never does (`packaging/web/check-public.sh` looks for the importer's
//! format mark, `deckcraft-hub-bank/1`, which this code must therefore never contain).
//!
//! The hub covers GCSE (Years 10 and 11). For any year group it has no questions for, the
//! built-in questions stay in use ([`with_fallback`]), so Years 7 to 9 lose nothing.
//! Malformed entries are skipped and counted, never fatal.

use std::collections::HashSet;

use serde_json::Value;

use crate::questions::{self, Bank, Question};
use crate::template::Template;

/// The folder, inside the app's settings folder, the importer writes to.
pub const DIR: &str = "hub";
pub const BANK_FILE: &str = "questions.json";
pub const MANIFEST_FILE: &str = "manifest.json";
/// The Question Library folder inside [`DIR`] (`items/exam/*.json`, `derived/exam_crops/*.png`).
pub const EXAM_DIR: &str = "exam";
/// Who the questions are from, when the manifest does not say.
pub const DEFAULT_LABEL: &str = "Y11 revision hub";

const MAX_BYTES: usize = 32 << 20;
const MAX_ENTRIES: usize = 20_000;
const MAX_TEXT: usize = 600;

/// An imported bank, ready to use.
#[derive(Clone, Debug)]
pub struct HubBank {
    /// The hub's questions plus the built-in ones for year groups the hub does not cover.
    pub bank: Bank,
    /// Who the questions are from, e.g. “Y11 revision hub”.
    pub label: String,
    /// When they were imported, as the importer wrote it (may be empty).
    pub imported_at: String,
    /// Questions and templates taken from the hub.
    pub from_hub: usize,
    /// Entries left out because they were malformed, repeated or failed their own checks.
    pub skipped: usize,
    /// Year groups whose questions still come from the built-in bank.
    pub fallback_years: Vec<String>,
    /// The Question Library folder that came with it, when there is one with questions in it.
    pub exam_dir: Option<String>,
    /// Usable exam questions in [`HubBank::exam_dir`].
    pub exam_count: usize,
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
            "exam": self.exam_count,
            "examDir": self.exam_dir,
        })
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

/// An imported bank from its files' text: `bank` (`questions.json`) and, when there is one, the
/// `manifest`. The built-in bank fills the year groups the hub does not cover.
pub fn from_text(bank: &str, manifest: Option<&str>) -> Result<HubBank, String> {
    let (hub, skipped) = parse_lenient(bank)?;
    let from_hub = hub.questions.len() + hub.templates.len();
    if from_hub == 0 {
        return Err(format!("the imported question bank has no usable questions ({skipped} left out)"));
    }
    let m: Value = manifest.and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
    let field = |k: &str, max: usize| m.get(k).and_then(Value::as_str).map(|s| s.chars().take(max).collect::<String>()).unwrap_or_default();
    let label = Some(field("label", 60)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| DEFAULT_LABEL.to_string());
    let (bank, fallback_years) = with_fallback(hub, questions::starter()?);
    Ok(HubBank { bank, label, imported_at: field("importedAt", 40), from_hub, skipped, fallback_years, exam_dir: None, exam_count: 0 })
}

/// The imported bank in the folder `dir` (see [`DIR`]), with its Question Library when it has one.
pub fn load_dir(dir: &str) -> Result<HubBank, String> {
    let dir = dir.trim_end_matches('/');
    let read = |name: &str| -> Result<String, String> {
        let bytes = crate::io::read_file(&format!("{dir}/{name}"))?;
        String::from_utf8(bytes).map_err(|_| format!("{name} is not text"))
    };
    let bank = read(BANK_FILE).map_err(|_| format!("no imported question bank in {dir}"))?;
    let mut hub = from_text(&bank, read(MANIFEST_FILE).ok().as_deref())?;
    let exam = format!("{dir}/{EXAM_DIR}");
    if let Ok(items) = crate::exam_library::load_dir(&exam) {
        hub.exam_count = items.iter().filter(|i| i.usable()).count();
        if hub.exam_count > 0 {
            hub.exam_dir = Some(exam);
        }
    }
    Ok(hub)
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
        assert!(from_text(&bank(vec![]), None).is_err());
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
        let hub = from_text(&bank(vec![template("hub-1", "Y11")]), Some(r#"{"label": "My hub", "importedAt": "2026-12-09"}"#)).unwrap();
        assert_eq!(hub.label, "My hub");
        assert_eq!(hub.from_hub, 1);
        let plain = from_text(&bank(vec![template("hub-1", "Y11")]), Some("{damaged")).unwrap();
        assert_eq!(plain.label, DEFAULT_LABEL);
    }
}
