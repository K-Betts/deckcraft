//! Where the maths commands' questions come from: the built-in bank, or the Y11 revision hub's
//! questions when this build has them baked in (see `crate::hub_bank`).
//!
//! The app gives the baked questions to the session as it starts (`bank.hubLoad` with their text,
//! or the host directly when the pictures are inside the app); `bank.source` says which questions
//! are in use. Practice Questions and Get Ready use the hub's practice questions whenever they are
//! not given a bank of their own; Exam Question and the Question Library use its exam questions,
//! the only exam questions there are.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd, str_param};
use crate::hub_bank::{self, Pictures};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "bank.source",
            "Question Source",
            [],
            None,
            "{} → {source: hub|built-in, label, questions, skipped?, fallbackYears?, exam: n, importedAt?, baked?}",
            always,
            source
        ),
        cmd!(
            query "bank.hubLoad",
            "Use the Revision Hub Questions",
            [],
            None,
            "{json?: questions.json text, manifest?: manifest.json text, examJson?: the exam questions' file text, pictures?: the folder their pictures are in} (json or examJson) → the source, as bank.source",
            always,
            hub_load
        ),
    ]
}

fn built_in_status() -> Value {
    let n = crate::questions::starter().map(|b| b.questions.len() + b.templates.len()).unwrap_or(0);
    json!({"source": "built-in", "label": "Built-in questions", "questions": n, "exam": 0})
}

fn status(s: &Session) -> Value {
    s.hub_bank.as_ref().map_or_else(built_in_status, |h| h.status())
}

fn source(s: &mut Session, _p: &Value) -> Result<Value> {
    Ok(status(s))
}

fn hub_load(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "bank.hubLoad";
    let (bank, exam) = (str_param(p, "json"), str_param(p, "examJson"));
    if bank.is_none() && exam.is_none() {
        return Err(bad(CMD, "give `json` or `examJson`"));
    }
    let pictures = str_param(p, "pictures").filter(|d| !d.trim().is_empty()).map_or(Pictures::None, |d| Pictures::Folder(d.to_string()));
    let hub = hub_bank::from_parts(bank, str_param(p, "manifest"), exam, pictures).map_err(|e| bad(CMD, e))?;
    s.hub_bank = Some(Arc::new(hub));
    Ok(status(s))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use serde_json::json;

    use crate::Session;

    fn hub_bank_text() -> String {
        json!({"version": 1, "templates": [{
            "id": "hub-made-up", "topic": "Algebra", "subtopic": "Made-up hub skill", "difficulty": 2, "year": "Y11",
            "source": "Made-up unit", "vars": [["a", {"int": [2, 9]}]], "calc": [["b", "a + 1"]], "check": ["b == a + 1"],
            "text": "Add one to $[[a]]$", "answer": "$[[b]]$"}]})
        .to_string()
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        s
    }

    #[test]
    fn practice_uses_the_hub_bank_once_loaded() {
        let mut s = session();
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["source"], "built-in");
        assert!(s.execute("slide.practice", &json!({"skill": "Made-up unit", "seed": 3})).is_err(), "the built-in bank has no such skill");
        let v = s.execute("bank.hubLoad", &json!({"json": hub_bank_text(), "manifest": r#"{"label": "Y11 revision hub"}"#})).unwrap();
        assert_eq!(v["source"], "hub");
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["questions"], 1);
        let made = s.execute("slide.practice", &json!({"skill": "Made-up unit", "count": 2, "seed": 3})).unwrap();
        assert!(made["questions"].as_array().unwrap().iter().all(|q| q == "hub-made-up"));
    }

    #[test]
    fn a_damaged_bank_leaves_the_questions_in_use() {
        let mut s = session();
        s.execute("bank.hubLoad", &json!({"json": hub_bank_text()})).unwrap();
        assert!(s.execute("bank.hubLoad", &json!({"json": "{\"version\": 1, \"templates\": ["})).is_err());
        assert!(s.execute("bank.hubLoad", &json!({"examJson": "nonsense"})).is_err());
        assert!(s.execute("bank.hubLoad", &json!({})).is_err());
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["source"], "hub", "the earlier bank is still in use");
    }

    #[test]
    fn get_ready_draws_from_the_imported_bank() {
        let mut s = session();
        s.execute("bank.hubLoad", &json!({"json": hub_bank_text()})).unwrap();
        let v = s.execute("slide.getReady", &json!({"slots": [{"skill": "Made-up unit"}], "count": 1, "seed": 1})).unwrap();
        assert!(v.to_string().contains("hub-made-up"), "{v}");
    }
}
