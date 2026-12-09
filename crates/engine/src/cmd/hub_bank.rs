//! Where the maths commands' questions come from: the built-in bank, or the banks imported from
//! the Y11 revision hub (see `crate::hub_bank`).
//!
//! `bank.hubImport` runs the importer (`tools/hub-import/hub_import.py`, carried inside the app)
//! on the hub's folders and loads what it wrote; `bank.hubLoad` loads an earlier import;
//! `bank.useBuiltIn` goes back to the built-in questions; `bank.source` says which is in use.
//! Practice Questions, Get Ready and Exam Question use the loaded bank whenever they are not
//! given one of their own.

use std::sync::Arc;

use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd, str_param};
use crate::hub_bank::{self, HubBank};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            query "bank.source",
            "Question Source",
            [],
            None,
            "{} → {source: hub|built-in, label, questions, skipped?, fallbackYears?, exam?, importedAt?}",
            always,
            source
        ),
        cmd!(
            query "bank.hubLoad",
            "Use Imported Revision Hub Questions",
            [],
            None,
            "{dir?: the imported folder (settings folder/hub), json?: questions.json text, manifest?: manifest.json text} (at least one key) → the source, as bank.source",
            always,
            hub_load
        ),
        cmd!(query "bank.useBuiltIn", "Use Built-in Questions", [], None, "{} → the source, as bank.source", always, use_built_in),
        cmd!(
            query "bank.hubImport",
            "Re-import Revision Hub Questions",
            [],
            None,
            "{dir: where to write the import (settings folder/hub), revisionSite?: folder, hub?: folder} → {report: counts, …the source}",
            always,
            hub_import
        ),
    ]
}

fn built_in_status() -> Value {
    let n = crate::questions::starter().map(|b| b.questions.len() + b.templates.len()).unwrap_or(0);
    json!({"source": "built-in", "label": "Built-in questions", "questions": n})
}

fn status(s: &Session) -> Value {
    s.hub_bank.as_ref().map_or_else(built_in_status, |h| h.status())
}

fn source(s: &mut Session, _p: &Value) -> Result<Value> {
    Ok(status(s))
}

fn install(s: &mut Session, hub: HubBank) -> Value {
    s.hub_bank = Some(Arc::new(hub));
    status(s)
}

fn hub_load(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "bank.hubLoad";
    let hub = match (str_param(p, "json"), str_param(p, "dir")) {
        (Some(text), _) => hub_bank::from_text(text, str_param(p, "manifest")),
        (None, Some(dir)) => hub_bank::load_dir(dir),
        (None, None) => return Err(bad(CMD, "give `dir` or `json`")),
    }
    .map_err(|e| bad(CMD, e))?;
    Ok(install(s, hub))
}

fn use_built_in(s: &mut Session, _p: &Value) -> Result<Value> {
    s.hub_bank = None;
    Ok(status(s))
}

/// The importer, carried in the app so a teacher needs no copy of the repository.
#[cfg(not(target_arch = "wasm32"))]
const IMPORTER: &str = include_str!("../../../../tools/hub-import/hub_import.py");

#[cfg(not(target_arch = "wasm32"))]
fn hub_import(s: &mut Session, p: &Value) -> Result<Value> {
    use std::io::Write as _;
    const CMD: &str = "bank.hubImport";
    let dir = str_param(p, "dir").filter(|d| !d.trim().is_empty()).ok_or_else(|| bad(CMD, "give `dir`, the folder to import into"))?;
    let python = ["/usr/bin/python3", "/opt/homebrew/bin/python3", "/usr/local/bin/python3"]
        .into_iter()
        .find(|p| std::path::Path::new(p).is_file())
        .unwrap_or("python3");
    let mut cmd = std::process::Command::new(python);
    // -I: ignore the environment and the current folder, so nothing but the importer runs.
    cmd.args(["-I", "-", "--out", dir]);
    for (key, flag) in [("revisionSite", "--revision-site"), ("hub", "--hub")] {
        if let Some(v) = str_param(p, key) {
            cmd.args([flag, v]);
        }
    }
    let mut child = cmd
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| bad(CMD, format!("cannot run Python 3 to import the questions: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(IMPORTER.as_bytes()).map_err(|e| bad(CMD, format!("cannot start the importer: {e}")))?;
    }
    let out = child.wait_with_output().map_err(|e| bad(CMD, format!("the importer stopped: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("the importer failed").trim();
        return Err(bad(CMD, format!("the import did not finish, so the questions in use are unchanged: {last}")));
    }
    let hub = hub_bank::load_dir(dir).map_err(|e| bad(CMD, e))?;
    let mut v = install(s, hub);
    v["report"] = json!(String::from_utf8_lossy(&out.stdout).trim());
    Ok(v)
}

#[cfg(target_arch = "wasm32")]
fn hub_import(_s: &mut Session, _p: &Value) -> Result<Value> {
    Err(bad("bank.hubImport", "importing from the revision hub needs the Mac app; the web app uses what its site was published with"))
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

    /// A folder of its own under the system's temporary folder, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new() -> Scratch {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("deckcraft-hub-test-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn path(&self) -> &std::path::Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder_with(bank: &str) -> Scratch {
        let dir = Scratch::new();
        std::fs::write(dir.path().join(crate::hub_bank::BANK_FILE), bank).unwrap();
        std::fs::write(dir.path().join(crate::hub_bank::MANIFEST_FILE), r#"{"label": "Y11 revision hub"}"#).unwrap();
        dir
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", &json!({})).unwrap();
        s
    }

    #[test]
    fn practice_uses_the_imported_bank_once_loaded_and_the_built_in_one_after() {
        let mut s = session();
        let dir = folder_with(&hub_bank_text());
        let v = s.execute("bank.hubLoad", &json!({"dir": dir.path().to_string_lossy()})).unwrap();
        assert_eq!(v["source"], "hub");
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["questions"], 1);
        let made = s.execute("slide.practice", &json!({"skill": "Made-up unit", "count": 2, "seed": 3})).unwrap();
        assert!(made["questions"].as_array().unwrap().iter().all(|q| q == "hub-made-up"));
        s.execute("bank.useBuiltIn", &json!({})).unwrap();
        assert!(s.execute("slide.practice", &json!({"skill": "Made-up unit", "seed": 3})).is_err(), "the built-in bank has no such skill");
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["source"], "built-in");
    }

    #[test]
    fn a_missing_or_damaged_import_leaves_the_questions_in_use() {
        let mut s = session();
        let good = folder_with(&hub_bank_text());
        s.execute("bank.hubLoad", &json!({"dir": good.path().to_string_lossy()})).unwrap();
        let empty = Scratch::new();
        assert!(s.execute("bank.hubLoad", &json!({"dir": empty.path().to_string_lossy()})).is_err());
        let damaged = folder_with("{\"version\": 1, \"templates\": [");
        assert!(s.execute("bank.hubLoad", &json!({"dir": damaged.path().to_string_lossy()})).is_err());
        assert!(s.execute("bank.hubLoad", &json!({})).is_err());
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["source"], "hub", "the earlier import is still in use");
    }

    #[test]
    fn get_ready_draws_from_the_imported_bank() {
        let mut s = session();
        s.execute("bank.hubLoad", &json!({"json": hub_bank_text()})).unwrap();
        let v = s.execute("slide.getReady", &json!({"slots": [{"skill": "Made-up unit"}], "count": 1, "seed": 1})).unwrap();
        assert!(v.to_string().contains("hub-made-up"), "{v}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_failed_import_says_so_and_changes_nothing() {
        let mut s = session();
        let nowhere = Scratch::new();
        let out = Scratch::new();
        let r = s.execute(
            "bank.hubImport",
            &json!({"dir": out.path().join("hub").to_string_lossy(), "revisionSite": nowhere.path().to_string_lossy(), "hub": nowhere.path().to_string_lossy()}),
        );
        assert!(r.is_err());
        assert_eq!(s.execute("bank.source", &json!({})).unwrap()["source"], "built-in");
    }
}
