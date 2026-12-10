//! The Questions pane: opened from the ribbon (Maths on) and by itself on a question set; it
//! inserts a set on a chosen skill, rerolls all of it or one question, and every change is one
//! Undo.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_engine::cmd::question_set::{SetState, shown_questions};

const TWO_STEP: &str = "Y7 Autumn B8 Solving equations · S3 Solve two-step equations";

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

fn current(h: &egui_kittest::Harness<'static, SlideApp>) -> (Option<SetState>, Vec<String>) {
    let st = h.state().session.active().unwrap();
    let slide = &st.doc.slides[st.selection.slide];
    (SetState::of(slide), shown_questions(slide))
}

#[test]
fn the_ribbon_opens_the_pane_which_inserts_a_set_on_the_chosen_skill() {
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Questions").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.pane.as_deref(), Some("questions"));

    let before = h.state().session.active().unwrap().doc.slides.len();
    h.state_mut().maths.qpane_choose_for_tests(TWO_STEP);
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert question set").click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before + 1);
    let (state, shown) = current(&h);
    assert_eq!(state.expect("the new slide is a set").skill, TWO_STEP);
    assert_eq!(shown.len(), 12);
}

#[test]
fn reroll_all_and_one_are_each_one_undo() {
    let mut h = harness();
    h.state_mut().run("questions.insertSet", json!({"skill": TWO_STEP, "count": 6, "seed": 3})).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().ui.pane.as_deref(), Some("questions"), "a set slide opens the pane");
    let (_, first) = current(&h);

    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reroll all").click();
    h.run_steps(3);
    let (_, all) = current(&h);
    assert_ne!(all, first);

    h.get_by_role_and_label(egui::accesskit::Role::Button, "New question for c)").click();
    h.run_steps(3);
    let (_, one) = current(&h);
    assert_ne!(one[2], all[2]);
    assert_eq!([&one[..2], &one[3..]], [&all[..2], &all[3..]], "only c) changes");

    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(current(&h).1, all);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(current(&h).1, first);
}
