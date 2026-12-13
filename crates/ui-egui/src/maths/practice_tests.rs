//! The Insert tab's three question entries, and the Practice Questions dialog: type a skill or pick
//! one from the list, then a set of questions or one worked example goes in.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::dialogs::maths::insert_questions::ID;
use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_engine::cmd::practice::State;
use deckcraft_engine::cmd::question_set::SetState;

const TWO_STEP: &str = "Y7 Autumn B3 Expressions and equations · S7 Solve 2-step equations";

fn harness() -> egui_kittest::Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_set_up(
        Session::with_new(),
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 900.0)),
        |app| {
            app.ui.tab = "Insert".into();
        },
    );
    h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    h.run_steps(3);
    h
}

fn dialog_id(h: &egui_kittest::Harness<'static, SlideApp>) -> Option<String> {
    h.state().maths.dialog.as_ref().map(|d| d.id.clone())
}

#[test]
fn the_insert_tab_has_exactly_three_question_entries() {
    let mut h = harness();
    assert!(h.query_by_label_contains("Questions").is_none() && h.query_by_label_contains("Get Ready").is_none(), "only with Maths on");
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    for (name, id) in [("Get Ready Starter", "getReady"), ("Practice Questions", ID), ("Exam Questions", "examQuestion")] {
        h.get_by_role_and_label(Role::Button, name).click();
        h.run_steps(3);
        assert_eq!(dialog_id(&h).as_deref(), Some(id), "{name}");
        h.state_mut().maths.dialog = None;
        h.run_steps(2);
    }
    for gone in ["Question Library", "Exam Question", "Questions"] {
        assert!(h.query_by_role_and_label(Role::Button, gone).is_none(), "no {gone} button");
    }
}

#[test]
fn a_skill_picked_from_the_list_gives_one_worked_example() {
    let mut h = harness();
    h.state_mut().run("app.dialog", json!({"id": ID})).unwrap();
    h.run_steps(4);
    // Nothing typed: the skills are listed to browse.
    assert!(h.query_by_label_contains("or pick one below").is_some());
    assert!(h.query_all_by_role(Role::ListItem).count() > 5, "the skills are listed");
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("q".into(), "2-step equations".into());
    h.run_steps(3);
    h.get_by_label("One worked example").click();
    h.run_steps(3);
    let before = h.state().session.active().unwrap().doc.slides.len();
    h.get_by_role_and_label(Role::Button, "Insert").click();
    h.run_steps(3);
    let err = h.state().maths.dialog.as_ref().and_then(|d| d.fields.get("error").cloned());
    assert!(h.state().maths.dialog.is_none(), "inserted: {err:?}");
    let st = h.state().session.active().unwrap();
    assert_eq!(st.doc.slides.len(), before + 1);
    let slide = &st.doc.slides[st.selection.slide];
    assert!(SetState::of(slide).is_none());
    let example = State::of(slide).expect("an example slide");
    assert!(example.is_example());
    assert_eq!(example.questions.len(), 1);
    assert_eq!(example.questions[0].source, TWO_STEP);

    // Reroll on the slide: new numbers for the same kind of question, still one slide.
    let before_text = example.questions[0].text.clone();
    let mut text = before_text.clone();
    for _ in 0..5 {
        h.run_steps(3);
        h.get_by_role_and_label(Role::Button, crate::maths::reroll_overlay::LABEL).click();
        h.run_steps(3);
        let st = h.state().session.active().unwrap();
        assert_eq!(st.doc.slides.len(), before + 1, "replaced, not added");
        text = State::of(&st.doc.slides[st.selection.slide]).unwrap().questions[0].text.clone();
        if text != before_text {
            break;
        }
    }
    assert_ne!(text, before_text);
}

#[test]
fn enter_on_the_empty_box_inserts_nothing_until_a_skill_is_picked() {
    let mut h = harness();
    let before = h.state().session.active().unwrap().doc.slides.len();
    h.state_mut().run("app.dialog", json!({"id": ID})).unwrap();
    h.run_steps(4);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before);
    assert_eq!(dialog_id(&h).as_deref(), Some(ID), "still open");
    // ↓ picks the first skill, and Enter then inserts it.
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before + 1);
    assert!(dialog_id(&h).is_none());
}
