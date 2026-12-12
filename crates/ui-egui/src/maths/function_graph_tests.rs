//! The Graph dialog: on the Insert tab with Maths on; typing a function and Insert puts a graph
//! on the slide; with a graph selected it opens on it and Update redraws it in place.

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

fn graphs(h: &egui_kittest::Harness<'static, SlideApp>) -> Vec<(u32, String)> {
    let st = h.state().session.active().unwrap();
    let slide = st.doc.slides.get(st.selection.slide).unwrap();
    slide.shapes.iter().filter(|s| s.name.starts_with("Graph ")).map(|s| (s.id.0, s.name.clone())).collect()
}

#[test]
fn the_graph_button_opens_the_dialog_and_insert_draws_the_typed_function() {
    let mut h = harness();
    assert!(h.query_by_label("Graph").is_none(), "only with Maths on");
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(3);
    h.get_by_label("Graph").click();
    h.run_steps(3);
    assert_eq!(h.state().maths.dialog.as_ref().map(|d| d.id.as_str()), Some("functionGraph"));
    assert!(h.query_by_label_contains("Type a function of x").is_some(), "an empty preview says what to do");
    // A mistake is explained and Insert waits.
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("function".into(), "y = 2a + 1".into());
    h.run_steps(3);
    assert!(h.query_by_label_contains("is not something a graph can use").is_some());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(2);
    assert!(graphs(&h).is_empty(), "nothing inserted while the function is wrong");
    // Choosing an example fills it in; Insert draws it and closes.
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("function".into(), String::new());
    h.run_steps(2);
    h.get_by_label("Reciprocal").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Insert").click();
    h.run_steps(3);
    assert!(h.state().maths.dialog.is_none(), "the dialog closes");
    assert_eq!(graphs(&h).iter().map(|g| g.1.as_str()).collect::<Vec<_>>(), ["Graph y = 1/x"]);
}

#[test]
fn with_a_graph_selected_the_dialog_opens_on_it_and_update_redraws_it_in_place() {
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.state_mut().run("insert.functionGraph", json!({"function": "y = sin(x)", "xMin": -180, "xMax": 180})).unwrap();
    h.run_steps(2);
    let before = graphs(&h);
    h.state_mut().run("app.dialog", json!({"id": "functionGraph"})).unwrap();
    h.run_steps(3);
    let d = h.state().maths.dialog.as_ref().unwrap();
    assert_eq!(d.fields.get("function").map(String::as_str), Some("y = sin(x)"));
    assert_eq!(d.fields.get("xMin").map(String::as_str), Some("-180"), "the graph's own window, not the default");
    assert!(h.query_by_label_contains("degrees").is_some());
    h.state_mut().maths.dialog.as_mut().unwrap().fields.insert("function".into(), "y = cos(x)".into());
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Update").click();
    h.run_steps(3);
    let after = graphs(&h);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].0, before[0].0, "the same object, redrawn");
    assert_eq!(after[0].1, "Graph y = cos(x)");
}
