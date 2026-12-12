//! The Equation dialog: type or click, see it drawn, insert it.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::{Event, Key, Modifiers};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_model::text::RunKind;

fn harness() -> egui_kittest::Harness<'static, SlideApp> {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 0})).unwrap();
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1000.0, 700.0)).with_step_dt(1.0 / 60.0),
        |app| {
            app.ui.presenter_view = false;
        },
    );
    h.run_steps(2);
    h.state_mut().run("app.dialog", json!({"id": "equation"})).unwrap();
    h.run_steps(4);
    h
}

fn typed(h: &egui_kittest::Harness<'static, SlideApp>) -> String {
    h.state().maths.dialog.as_ref().and_then(|d| d.fields.get("eq").cloned()).unwrap_or_default()
}

fn type_text(h: &mut egui_kittest::Harness<'static, SlideApp>, s: &str) {
    h.event(Event::Text(s.into()));
    h.run_steps(3);
}

fn tab(h: &mut egui_kittest::Harness<'static, SlideApp>) {
    h.event(Event::Key { key: Key::Tab, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.event(Event::Key { key: Key::Tab, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
}

fn equation_shape(h: &egui_kittest::Harness<'static, SlideApp>) -> Option<deckcraft_model::Shape> {
    let d = h.state().session.active()?;
    d.doc.slides[0].shapes.iter().find(|s| s.name == "Equation").cloned()
}

#[test]
fn the_field_is_ready_to_type_in_and_the_picture_follows() {
    let mut h = harness();
    type_text(&mut h, "x^2/3");
    assert_eq!(typed(&h), "x^2/3");
    h.render().unwrap().save("/tmp/equation_typed.png").unwrap();
}

#[test]
fn a_button_types_boxes_and_tab_moves_between_them() {
    let mut h = harness();
    h.get_all_by_label("Fraction").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(typed(&h), "(□)/(□)");
    type_text(&mut h, "1");
    tab(&mut h);
    type_text(&mut h, "2");
    assert_eq!(typed(&h), "(1)/(2)");
    h.render().unwrap().save("/tmp/equation_boxes.png").unwrap();
}

#[test]
fn a_power_goes_on_what_was_just_typed() {
    let mut h = harness();
    type_text(&mut h, "x");
    h.get_all_by_label("Squared").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(typed(&h), "x^2");
    h.get_all_by_label("Power").next().unwrap().click();
    h.run_steps(3);
    assert_eq!(typed(&h), "x^2^(□)");
}

#[test]
fn insert_waits_for_the_boxes_then_puts_a_real_equation_on_the_slide() {
    let mut h = harness();
    h.get_all_by_label("Fraction").next().unwrap().click();
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_some());
    assert!(h.get_all_by_label("Insert").last().unwrap().accesskit_node().is_disabled(), "boxes left empty: Insert is off");
    assert!(equation_shape(&h).is_none());
    type_text(&mut h, "1");
    tab(&mut h);
    type_text(&mut h, "2");
    assert_eq!(typed(&h), "(1)/(2)");
    h.get_all_by_label("Insert").last().unwrap().click();
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_none());
    let shape = equation_shape(&h).expect("the equation is on the slide");
    let run = &shape.text.as_ref().unwrap().paragraphs[0].runs[0];
    assert!(matches!(&run.kind, RunKind::Math { omml } if omml.contains("<m:f>")));
    assert_eq!(run.text, "1/2");
}

#[test]
fn an_equation_on_the_slide_reopens_in_the_dialog_and_updates_in_place() {
    let mut h = harness();
    type_text(&mut h, "x^2/3");
    h.get_all_by_label("Insert").last().unwrap().click();
    h.run_steps(3);
    let before = equation_shape(&h).expect("inserted");
    // It is selected: the dialog opens on what was typed.
    h.state_mut().run("app.dialog", json!({"id": "equation"})).unwrap();
    h.run_steps(4);
    assert_eq!(typed(&h), "(x^2)/(3)");
    type_text(&mut h, "+1");
    h.get_all_by_label("Update").last().unwrap().click();
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_none());
    let d = h.state().session.active().unwrap();
    let all: Vec<_> = d.doc.slides[0].shapes.iter().filter(|s| s.name == "Equation").collect();
    assert_eq!(all.len(), 1, "changed in place, not added again");
    assert_eq!(all[0].id, before.id);
    let run = &all[0].text.as_ref().unwrap().paragraphs[0].runs[0];
    assert!(matches!(&run.kind, RunKind::Math { omml } if omml.contains("<m:f>") && omml.contains('1')));
}

/// A harness editing a text box that reads "Solve {x^2} now", with the dialog not yet open.
fn editing_a_line() -> (egui_kittest::Harness<'static, SlideApp>, u32) {
    let mut s = Session::with_new();
    s.prefs.ac_maths = false;
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let id = s.execute("insert.textBox", &json!({"rect": [60, 120, 600, 80], "text": ""})).unwrap()["id"].as_u64().unwrap() as u32;
    s.execute("text.edit", &json!({"id": id, "end": true})).unwrap();
    s.execute("text.insert", &json!({"text": "Solve "})).unwrap();
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1000.0, 700.0)).with_step_dt(1.0 / 60.0),
        |app| {
            app.ui.presenter_view = false;
        },
    );
    h.run_steps(2);
    (h, id)
}

fn line(h: &egui_kittest::Harness<'static, SlideApp>, id: u32) -> Vec<deckcraft_model::text::Run> {
    let d = h.state().session.active().unwrap();
    let sh = d.doc.slides[d.selection.slide].shapes.iter().find(|s| s.id.0 == id).unwrap();
    sh.text.as_ref().unwrap().paragraphs[0].runs.clone()
}

#[test]
fn the_dialog_puts_an_equation_into_the_line_being_typed_and_changes_it_there() {
    let (mut h, id) = editing_a_line();
    h.state_mut().run("app.dialog", json!({"id": "equation"})).unwrap();
    h.run_steps(4);
    assert_eq!(typed(&h), "", "a caret alone opens a new equation");
    type_text(&mut h, "x^2");
    h.get_all_by_label("Insert").last().unwrap().click();
    h.run_steps(3);
    let runs = line(&h, id);
    assert_eq!(runs.len(), 2, "{runs:?}");
    assert_eq!(runs[0].text, "Solve ");
    assert!(matches!(runs[1].kind, RunKind::Math { .. }), "the equation is in the line, not a new box");
    assert!(equation_shape(&h).is_none());
    // Typing carries on after it; a double-click on it selects it, and the dialog changes it there.
    h.state_mut().session.execute("text.insert", &json!({"text": " now"})).unwrap();
    h.state_mut().session.execute("text.selectWord", &json!({"at": [0, 6]})).unwrap();
    h.state_mut().run("app.dialog", json!({"id": "equation"})).unwrap();
    h.run_steps(4);
    assert_eq!(typed(&h), "x^2");
    type_text(&mut h, "+1");
    h.get_all_by_label("Update").last().unwrap().click();
    h.run_steps(3);
    let runs = line(&h, id);
    assert_eq!(runs.len(), 3, "{runs:?}");
    assert_eq!((runs[0].text.as_str(), runs[2].text.as_str()), ("Solve ", " now"));
    assert!(matches!(&runs[1].kind, RunKind::Math { omml } if omml.contains("<m:sSup>")), "{:?}", runs[1]);
    assert_eq!(runs[1].text, "𝑥² + 1", "the equation in the line is the changed one");
}
