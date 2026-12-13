//! Questions from the Y11 revision hub, baked into a build: used by the dialogs, shown with their
//! source, and nothing to import or switch at run time. Everything here is made up in code.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};

use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_engine::hub_bank::{self, HubBank, Pictures};

/// A made-up exam question, `n` of the paper `record` (whose last two letters are the paper).
pub(crate) fn exam_question(record: &str, n: u32, tier: &str, strand: &str, skill: &str, marks: u32, calc: &str) -> Value {
    json!({"id": format!("exam-{record}-Q{n}"), "kind": "question", "tier": tier, "status": "checked", "text": "Made-up question.",
           "parts": [{"label": "a", "text": "p", "answer": "x = 2", "marks": marks}], "answer": "", "source": {"record": record, "question": n},
           "exam": {"exam_board": "Test board", "qual_code": "T1", "calculator": calc, "total_marks": marks, "series": "Summer", "year_sat": 2021,
                    "paper": &record[record.len() - 2..], "strand": strand, "topic": skill, "source_type": "past_paper"}})
}

/// Four made-up exam questions in two papers: two skills in Algebra, one in Number.
pub(crate) fn exam_file() -> String {
    let items = vec![
        exam_question("TEST-1F", 1, "Foundation", "Algebra", "Simultaneous equations", 3, "calculator"),
        exam_question("TEST-1F", 2, "Foundation", "Number", "Indices", 2, "non-calculator"),
        exam_question("TEST-1H", 1, "Higher", "Algebra", "Simultaneous equations", 5, "non-calculator"),
        exam_question("TEST-1H", 2, "Higher", "Algebra", "Quadratics", 4, "calculator"),
    ];
    json!({"schema": "maths-workspace.items/2", "items": items}).to_string()
}

/// A folder with a picture for each question in [`exam_file`].
pub(crate) fn pictures() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("deckcraft-hub-ui-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let pic = deckcraft_render::Image { width: 120, height: 48, pixels: vec![235; 120 * 48 * 4] }.to_png();
    for name in ["TEST-1F-Q1", "TEST-1F-Q2", "TEST-1H-Q1", "TEST-1H-Q2"] {
        std::fs::write(dir.join(format!("{name}.png")), &pic).unwrap();
    }
    dir
}

/// The made-up hub: one practice template, the exam questions of [`exam_file`] and their pictures in `dir`.
pub(crate) fn hub(dir: &std::path::Path) -> HubBank {
    let bank = json!({"version": 1, "templates": [{"id": "hub-made-up", "topic": "Number", "subtopic": "Made-up hub skill", "difficulty": 2,
        "year": "Y11", "source": "Made-up unit", "vars": [["a", {"int": [2, 9]}]], "calc": [["b", "a + 1"]], "check": ["b == a + 1"],
        "text": "Add one to $[[a]]$", "answer": "$[[b]]$"}]});
    let manifest = json!({"label": "Y11 revision hub", "importedAt": "2026-12-09"}).to_string();
    hub_bank::from_parts(Some(&bank.to_string()), Some(&manifest), Some(&exam_file()), Pictures::Folder(dir.to_string_lossy().into_owned())).unwrap()
}

/// A window with the made-up hub baked in (`Some(pictures folder)`) or none, and `dialog` open.
pub(crate) fn harness(dir: Option<&std::path::Path>, dialog: &str) -> egui_kittest::Harness<'static, SlideApp> {
    let hub = dir.map(hub);
    let mut h = crate::test_harness::harness_set_up(
        Session::with_new(),
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)),
        move |app| {
            if let Some(hub) = hub {
                app.use_baked_hub(hub);
            }
        },
    );
    h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    if !dialog.is_empty() {
        h.state_mut().maths.dialog = Some(crate::dialogs::maths::Dialog::new(dialog));
    }
    h.run_steps(4);
    h
}

#[test]
fn the_baked_hub_is_used_and_named_in_manage_questions() {
    let dir = pictures();
    let h = harness(Some(&dir), "questionBank");
    let app = h.state();
    assert_eq!(app.session.hub_bank.as_ref().unwrap().from_hub, 1);
    assert_eq!(app.hub_exam().unwrap().exam.len(), 4);
    let line = app.question_source_line();
    assert!(line.contains("Y11 revision hub") && line.contains("4 exam questions") && line.contains("imported 2026-12-09"), "{line}");
    assert!(h.query_by_label_contains("Questions from: Y11 revision hub").is_some());
    for gone in ["Re-import", "Use built-in questions", "Use revision hub questions"] {
        assert!(h.query_by_label_contains(gone).is_none(), "no {gone} button: the questions are built in");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_baked_hub_the_built_in_questions_and_no_exam_questions_are_used() {
    let h = harness(None, "questionBank");
    assert!(h.state().hub_exam().is_none() && !h.state().hub_baked());
    assert!(h.query_by_label_contains("Questions from: the built-in question bank").is_some());
}

#[test]
fn the_removed_import_commands_are_gone() {
    let mut h = harness(None, "");
    for id in ["app.useHubQuestions", "app.useBuiltInQuestions", "app.reimportQuestions"] {
        assert!(h.state_mut().run(id, json!({})).is_err(), "{id}");
        assert!(crate::app::catalog::UI_COMMANDS.iter().all(|c| c.id != id), "{id} is not listed");
    }
}

#[test]
fn with_the_hub_get_ready_opens_on_choosing_by_skill_even_with_a_curriculum() {
    let dir = pictures();
    let mut h = harness(Some(&dir), "");
    h.state_mut().ui.maths.curriculum = "{}".into();
    h.state_mut().maths.dialog = Some(crate::dialogs::maths::Dialog::new("getReady"));
    h.run_steps(4);
    assert!(h.query_by_label_contains("Set all to").is_some(), "Choose each question is open");
    let _ = std::fs::remove_dir_all(&dir);
}
