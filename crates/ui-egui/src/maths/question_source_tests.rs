//! Questions from the Y11 revision hub: used when imported, the teacher's choice kept, and shown
//! in the dialogs. The imported folder is made up in code; none of it is real.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};
use deckcraft_engine::Session;

/// A made-up import: one practice template and one exam question with its picture.
fn hub_folder() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("deckcraft-hub-ui-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("exam/items/exam")).unwrap();
    std::fs::create_dir_all(dir.join("exam/derived/exam_crops")).unwrap();
    let bank = json!({"version": 1, "templates": [{"id": "hub-made-up", "topic": "Number", "subtopic": "Made-up hub skill", "difficulty": 2,
        "year": "Y11", "source": "Made-up unit", "vars": [["a", {"int": [2, 9]}]], "calc": [["b", "a + 1"]], "check": ["b == a + 1"],
        "text": "Add one to $[[a]]$", "answer": "$[[b]]$"}]});
    std::fs::write(dir.join("questions.json"), bank.to_string()).unwrap();
    std::fs::write(dir.join("manifest.json"), json!({"label": "Y11 revision hub", "importedAt": "2026-12-09"}).to_string()).unwrap();
    let item = json!({"id": "exam-TEST-1H-Q1", "kind": "question", "tier": "Higher", "status": "checked", "text": "", "answer": "4",
        "source": {"record": "TEST-1H", "question": 1}, "exam": {"total_marks": 2, "paper": "1H", "strand": "Number", "topic": "Made up"}});
    std::fs::write(dir.join("exam/items/exam/hub.json"), json!({"items": [item]}).to_string()).unwrap();
    let pic = deckcraft_render::Image { width: 40, height: 20, pixels: vec![235; 40 * 20 * 4] }.to_png();
    std::fs::write(dir.join("exam/derived/exam_crops/TEST-1H-Q1.png"), pic).unwrap();
    dir
}

fn harness(hub: Option<&std::path::Path>, own_library: &str) -> egui_kittest::Harness<'static, SlideApp> {
    let hub = hub.map(|d| d.to_string_lossy().to_string());
    let own = own_library.to_string();
    let mut h = crate::test_harness::harness_set_up(
        Session::with_new(),
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)),
        move |app| {
            app.maths.hub_dir = hub;
            app.ui.maths.exam_library_dir = own;
            app.load_hub_questions();
        },
    );
    h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.run_steps(2);
    h
}

#[test]
fn an_import_is_used_by_default_and_shown_in_the_question_library() {
    let dir = hub_folder();
    let mut h = harness(Some(&dir), "/somewhere/else");
    assert_eq!(h.state().session.hub_bank.as_ref().unwrap().from_hub, 1);
    assert!(h.state().exam_library_dir().starts_with(&*dir.to_string_lossy()), "the hub's exam questions are the library");
    h.state_mut().maths.dialog = Some(crate::dialogs::maths::Dialog::new("examLibrary"));
    h.run_steps(4);
    assert!(h.query_by_label_contains("Questions from: Y11 revision hub").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn choosing_built_in_is_kept_and_undone_by_choosing_the_hub() {
    let dir = hub_folder();
    let mut h = harness(Some(&dir), "/my/library");
    h.state_mut().run("app.useBuiltInQuestions", json!({})).unwrap();
    assert!(h.state().session.hub_bank.is_none());
    assert_eq!(h.state().exam_library_dir(), "/my/library", "the teacher's own folder is back");
    // The choice is a setting: the next start leaves the import alone.
    h.state_mut().load_hub_questions();
    assert!(h.state().session.hub_bank.is_none());
    assert!(h.state().question_source_line().contains("built-in"));
    h.state_mut().run("app.useHubQuestions", json!({})).unwrap();
    assert!(h.state().session.hub_bank.is_some());
    assert!(h.state().ui.maths.question_source.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_an_import_the_built_in_questions_stay_and_switching_says_why_not() {
    let empty = std::env::temp_dir().join(format!("deckcraft-hub-ui-none-{}", std::process::id()));
    let mut h = harness(Some(&empty), "");
    assert!(h.state().session.hub_bank.is_none());
    assert!(h.state_mut().run("app.useHubQuestions", json!({})).is_err());
    let mut web = harness(None, "");
    assert!(web.state_mut().run("app.reimportQuestions", json!({})).is_err(), "the web app has nowhere to import into");
}

#[test]
fn manage_questions_lists_the_imported_questions_and_their_source() {
    let dir = hub_folder();
    let mut h = harness(Some(&dir), "");
    h.state_mut().maths.dialog = Some(crate::dialogs::maths::Dialog::new("questionBank"));
    h.run_steps(4);
    assert!(h.query_by_label_contains("Questions from: Y11 revision hub").is_some());
    assert!(h.query_by_label("Re-import from the revision hub").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}
