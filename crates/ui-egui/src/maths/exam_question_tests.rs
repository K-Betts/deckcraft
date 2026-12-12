//! The Exam Question dialog: only with Maths on; the revision hub's questions by strand and skill
//! (made up in code), Blank, and Reroll.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};
use deckcraft_engine::Session;

fn harness() -> egui_kittest::Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_set_up(
        Session::with_new(),
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 800.0)),
        |app| {
            app.ui.tab = "Insert".into();
        },
    );
    h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.run_steps(3);
    h
}

fn current(h: &egui_kittest::Harness<'static, SlideApp>) -> (usize, Vec<(String, String)>) {
    let st = h.state().session.active().unwrap();
    let slide = st.doc.slides.get(st.selection.slide).unwrap();
    let texts = slide
        .shapes
        .iter()
        .map(|s| (s.name.clone(), s.text.as_ref().map(|t| t.paragraphs.iter().map(|p| p.text()).collect::<Vec<_>>().join(" ")).unwrap_or_default()))
        .collect();
    (st.doc.slides.len(), texts)
}

#[test]
fn the_insert_tab_has_the_exam_buttons_beside_get_ready_with_maths_on() {
    let mut h = harness();
    assert!(h.query_by_label_contains("Exam").is_none() && h.query_by_label_contains("Library").is_none(), "only with Maths on");
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Get Ready").is_some(), "the Get Ready starter stays");
    h.get_by_label_contains("Exam").click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some("examQuestion"));
    h.state_mut().maths.dialog = None;
    h.run_steps(2);
    h.get_by_label_contains("Library").click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some("examLibrary"));
}

#[test]
fn without_exam_questions_the_dialog_says_so_and_inserts_a_blank_one_then_rerolls_in_place() {
    let mut h = harness();
    let (before, _) = current(&h);
    h.state_mut().run("app.dialog", json!({"id": "examQuestion"})).unwrap();
    h.run_steps(3);
    assert!(h.query_by_label_contains("has no exam questions").is_some());
    assert!(h.query_by_label("Reroll this slide").is_none(), "nothing to reroll yet");
    assert!(h.query_by_label_contains("Any skill").is_none() && h.query_by_label_contains("Y7").is_none(), "no year-tagged skills");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(3);
    let (n, texts) = current(&h);
    assert_eq!(n, before + 1);
    assert!(h.state().maths.dialog.is_none(), "the dialog closes");
    assert!(texts.iter().any(|(name, t)| name == "Question" && t == "Type the question here."), "a blank question: {texts:?}");

    // Three parts, question 5: reroll replaces the slide just made.
    h.state_mut().run("app.dialog", json!({"id": "examQuestion"})).unwrap();
    h.run_steps(4);
    h.get_by_label("(a) to (c)").click();
    h.run_steps(2);
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("number".into(), "5".into());
    h.run_steps(2);
    h.get_by_label("Reroll this slide").click();
    h.run_steps(3);
    let (n, texts) = current(&h);
    assert_eq!(n, before + 1, "reroll replaces, it does not add");
    assert!(texts.iter().any(|(name, t)| name == "Part (c) text" && t == "Type part (c) here."), "{texts:?}");
    assert!(texts.iter().any(|(name, t)| name == "Question number" && t == "5"));
}

#[test]
fn with_the_hub_a_skill_gives_its_exam_question_and_a_reroll_replaces_it() {
    let dir = super::question_source_tests::pictures();
    let mut h = super::question_source_tests::harness(Some(&dir), "examQuestion");
    let (before, _) = current(&h);
    assert!(h.query_by_label_contains("4 exam questions for this choice").is_some());
    {
        let d = h.state_mut().maths.dialog.as_mut().unwrap();
        d.fields.insert("strand".into(), "Algebra".into());
        d.fields.insert("skill".into(), "Quadratics".into());
    }
    h.run_steps(3);
    assert!(h.query_by_label_contains("1 exam question for this choice").is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(3);
    let (n, texts) = current(&h);
    assert_eq!(n, before + 1);
    assert!(texts.iter().any(|(name, _)| name == "Question") && texts.iter().any(|(name, _)| name == "Answers"), "{texts:?}");
    let notes = {
        let st = h.state().session.active().unwrap();
        st.doc.slides[st.selection.slide].notes_text()
    };
    assert!(notes.contains("Skill: Quadratics"), "{notes}");

    h.state_mut().run("app.dialog", json!({"id": "examQuestion"})).unwrap();
    h.run_steps(4);
    h.get_by_label("Reroll this slide").click();
    h.run_steps(3);
    assert_eq!(current(&h).0, before + 1, "reroll replaces, it does not add");
    let _ = std::fs::remove_dir_all(&dir);
}
