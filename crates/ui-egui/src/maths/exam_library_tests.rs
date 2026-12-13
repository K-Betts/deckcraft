//! Insert › Exam Questions: the revision hub's exam questions, browsed by strand and skill,
//! searched, narrowed by tier, and inserted. The questions are made up in code; none is from a
//! real paper.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;

use super::question_source_tests::{harness, pictures};
use crate::SlideApp;

fn slides(h: &egui_kittest::Harness<'static, SlideApp>) -> usize {
    h.state().session.active().unwrap().doc.slides.len()
}

#[test]
fn a_build_without_exam_questions_says_so_and_offers_no_folder() {
    let h = harness(None, "examQuestion");
    assert!(h.query_by_label_contains("has no exam questions").is_some());
    assert!(h.query_by_label_contains("Choose folder").is_none() && h.query_by_label_contains("Use my own folder").is_none());
}

#[test]
fn searching_lists_the_questions_and_the_tier_chip_narrows_them() {
    let dir = pictures();
    let mut h = harness(Some(&dir), "examQuestion");
    assert!(h.query_by_label("4 questions").is_some());
    h.state_mut().maths.exam_lib.query.text = "simultaneous equations".into();
    h.run_steps(3);
    assert!(h.query_by_label("2 questions").is_some());
    h.get_by_label("Higher").click();
    h.run_steps(3);
    assert!(h.query_by_label("1 question").is_some());
    assert!(h.query_by_label("Insert exam-TEST-1H-Q1").is_some());
    assert!(h.query_by_label("Insert exam-TEST-1F-Q1").is_none());
    // Clear brings everything back.
    h.get_by_label("Clear").click();
    h.run_steps(3);
    assert!(h.query_by_label("4 questions").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn strand_and_skill_narrow_the_list_and_there_is_no_year_filter() {
    let dir = pictures();
    let mut h = harness(Some(&dir), "examQuestion");
    assert!(h.query_by_label("Any year").is_none() && h.query_by_label("Year sat").is_none(), "no year filter");
    assert!(h.query_by_label_contains("2021").is_none(), "no year labels in the list");
    h.state_mut().maths.exam_lib.query.strand = Some("Algebra".into());
    h.run_steps(3);
    assert!(h.query_by_label("3 questions").is_some());
    h.state_mut().maths.exam_lib.query.skill = Some("Quadratics".into());
    h.run_steps(3);
    assert!(h.query_by_label("1 question").is_some());
    assert!(h.query_by_label("Insert exam-TEST-1H-Q2").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn insert_puts_the_question_on_a_new_slide() {
    let dir = pictures();
    let mut h = harness(Some(&dir), "examQuestion");
    let before = slides(&h);
    h.get_by_label("Insert exam-TEST-1H-Q1").click();
    h.run_steps(3);
    assert_eq!(slides(&h), before + 1);
    assert!(h.query_by_label_contains("Inserted").is_some());
    assert!(h.state().maths.dialog.is_some(), "the dialog stays open for the next question");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_random_match_inserts_one_of_the_questions_shown_and_blank_is_not_offered() {
    let dir = pictures();
    let mut h = harness(Some(&dir), "examQuestion");
    assert!(h.query_by_label_contains("Blank").is_none(), "exam questions only");
    h.state_mut().maths.exam_lib.query.skill = Some("Quadratics".into());
    h.run_steps(3);
    let before = slides(&h);
    h.get_by_label("Insert a random match").click();
    h.run_steps(3);
    assert_eq!(slides(&h), before + 1);
    let st = h.state().session.active().unwrap();
    let notes = st.doc.slides[st.selection.slide].notes_text();
    assert!(notes.contains("Skill: Quadratics"), "{notes}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "writes a screenshot for review"]
fn screenshot() {
    let _gpu = crate::gpu_lock::gpu_lock();
    let dir = pictures();
    let mut h = harness(Some(&dir), "examQuestion");
    h.state_mut().maths.exam_lib.query.text = "equations".into();
    h.run_steps(4);
    let path = std::env::var("DECKCRAFT_SHOT").unwrap_or_else(|_| "/tmp/exam-questions.png".into());
    h.render().unwrap().save(path).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
