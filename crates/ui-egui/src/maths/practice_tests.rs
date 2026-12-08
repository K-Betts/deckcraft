//! The Practice Questions dialog: on the Insert tab with Maths on; it needs a skill, then inserts
//! a practice slide (or one example) of that skill's questions.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_engine::cmd::practice::State;

const TWO_STEP: &str = "Y7 Autumn B3 Expressions and equations · S7 Solve 2-step equations";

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

fn practice_state(h: &egui_kittest::Harness<'static, SlideApp>) -> Option<State> {
    let st = h.state().session.active().unwrap();
    st.doc.slides.get(st.selection.slide).and_then(|s| State::of(s))
}

#[test]
fn the_insert_tab_has_practice_questions_with_maths_on() {
    let mut h = harness();
    assert!(h.query_by_label_contains("Practice").is_none(), "only with Maths on");
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    h.get_by_label_contains("Practice").click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some("practice"));
}

#[test]
fn the_dialog_inserts_practice_on_the_chosen_skill_and_one_example() {
    let mut h = harness();
    let before = h.state().session.active().unwrap().doc.slides.len();
    h.state_mut().run("app.dialog", json!({"id": "practice"})).unwrap();
    h.run_steps(3);
    // No skill yet: nothing to insert.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(2);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before);

    // The skill picker comes back to this dialog with the skill.
    h.get_by_label_contains("Choose a skill").click();
    h.run_steps(3);
    assert!(h.query_by_label_contains("Choose the skill to practise").is_some());
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("q".into(), "2-step equations".into());
    h.run_steps(3);
    h.query_all_by_label("Choose").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some("practice"));
    h.get_by_label("8").click();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_none(), "the dialog closes");
    let st = practice_state(&h).expect("a practice slide");
    assert_eq!(st.questions.len(), 8);
    assert!(st.questions.iter().all(|q| q.source == TWO_STEP), "{:?}", st.questions.iter().map(|q| &q.source).collect::<Vec<_>>());

    h.state_mut().run("app.dialog", json!({"id": "practice"})).unwrap();
    h.run_steps(3);
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("skill".into(), TWO_STEP.into());
    h.run_steps(2);
    h.get_by_label("One example").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(3);
    let err = h.state().maths.dialog.as_ref().and_then(|d| d.fields.get("error").cloned());
    assert!(h.state().maths.dialog.is_none(), "inserted: {err:?}");
    let st = practice_state(&h).expect("an example slide");
    assert!(st.is_example());
    assert_eq!(st.questions.len(), 1);
}
