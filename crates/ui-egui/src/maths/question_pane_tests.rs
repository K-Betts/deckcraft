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
    h.state_mut().run("view.pane", json!({"pane": "questions"})).unwrap();
    h.run_steps(3);
    assert_eq!(h.state().ui.pane.as_deref(), Some("questions"));

    let before = h.state().session.active().unwrap().doc.slides.len();
    h.state_mut().maths.qpane_choose_for_tests(TWO_STEP);
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert practice questions").click();
    h.run_steps(3);
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before + 1);
    let (state, shown) = current(&h);
    assert_eq!(state.expect("the new slide is a set").skill, TWO_STEP);
    assert_eq!(shown.len(), 8);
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

const MULTIPLE: &str = "Add fractions where one denominator is a multiple of the other";

/// Insert › Practice Questions: the words a teacher types find the skill, and Enter puts in a set of
/// eight with each answer after its question.
#[test]
fn typing_a_skill_in_practice_questions_and_pressing_enter_inserts_the_set() {
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Practice Questions").click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some(crate::dialogs::maths::insert_questions::ID));
    let before = h.state().session.active().unwrap().doc.slides.len();
    // The box has the focus as the dialog opens: typing goes straight in.
    h.event(egui::Event::Text("add fractions like 1/3 and 1/6".into()));
    h.run_steps(3);
    assert!(h.query_all_by_label(MULTIPLE).next().is_some(), "the related-denominators skill is listed");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_none(), "the dialog closes");
    assert_eq!(h.state().session.active().unwrap().doc.slides.len(), before + 1);
    let (state, shown) = current(&h);
    let state = state.expect("a set");
    assert_eq!(state.skill_name, MULTIPLE);
    assert_eq!(shown.len(), 8);
    assert!(state.inline);
}

fn rerolled_by_the_button(h: &mut egui_kittest::Harness<'static, SlideApp>, i: usize) -> (Vec<String>, Vec<String>) {
    let questions = |h: &egui_kittest::Harness<'static, SlideApp>| shown_questions(&h.state().session.active().unwrap().doc.slides[i]);
    let before = questions(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, crate::maths::reroll_overlay::LABEL).click();
    h.run_steps(3);
    (before, questions(h))
}

/// The Reroll button over the slide while editing: new questions, same skill and count, and one
/// Undo brings the old ones back. It is not a shape on the slide.
#[test]
fn the_reroll_button_on_the_slide_makes_new_questions_while_editing() {
    let mut h = harness();
    h.state_mut().run("questions.insertSet", json!({"skill": TWO_STEP, "count": 6, "seed": 3})).unwrap();
    h.run_steps(4);
    let i = h.state().session.active().unwrap().selection.slide;
    let shapes = h.state().session.active().unwrap().doc.slides[i].shapes.len();
    let (before, after) = rerolled_by_the_button(&mut h, i);
    assert_eq!(after.len(), 6);
    assert_ne!(after, before);
    let slide = &h.state().session.active().unwrap().doc.slides[i];
    assert_eq!(slide.shapes.len(), shapes, "the button is drawn, not added");
    assert_eq!(SetState::of(slide).unwrap().skill, TWO_STEP);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    h.run_steps(2);
    assert_eq!(shown_questions(&h.state().session.active().unwrap().doc.slides[i]), before);
}

/// While presenting a set, Reroll gives new questions and the slide starts again with every
/// answer hidden; the show stays on it.
#[test]
fn the_reroll_button_works_while_presenting() {
    let mut h = harness();
    h.state_mut().run("questions.insertSet", json!({"skill": TWO_STEP, "count": 4, "seed": 3})).unwrap();
    h.run_steps(3);
    let i = h.state().session.active().unwrap().selection.slide;
    h.state_mut().start_show(i, false);
    h.run_steps(2);
    h.hover_at(egui::pos2(700.0, 450.0));
    h.run_steps(2);
    let (before, after) = rerolled_by_the_button(&mut h, i);
    assert_ne!(after, before);
    let show = h.state().show.as_ref().expect("still presenting");
    assert_eq!(show.state.slide, i);
    assert_eq!(show.state.step, 0, "the answers are hidden again");
}
