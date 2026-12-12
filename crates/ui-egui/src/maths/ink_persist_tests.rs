//! Teacher Mode ink belongs to the slide of the deck it was drawn on: it is saved with the deck,
//! survives a save and reopen, and never shows on another deck. Marks here are made-up squiggles.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::{Rect, pos2, vec2};
use serde_json::json;

use crate::maths::teacher_overlay::TeacherOverlay;
use crate::{Services, SlideApp};
use deckcraft_engine::Session;

type H = egui_kittest::Harness<'static, SlideApp>;

fn harness_for(s: Session, size: egui::Vec2) -> H {
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(size).with_step_dt(1.0 / 60.0),
        |app| app.ui.presenter_view = false,
    );
    h.run_steps(2);
    h
}

fn deck_of_three() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 0})).unwrap();
    s
}

fn teacher_on(h: &mut H) {
    h.state_mut().run("show.teacher", json!({"on": true})).unwrap();
    h.run_steps(3);
}

fn teacher_off(h: &mut H) {
    h.state_mut().run("show.end", json!({})).unwrap();
    h.run_steps(2);
}

fn overlay(h: &mut H) -> &mut TeacherOverlay {
    h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap()
}

/// The slide's rectangle on screen and a squiggle drawn inside it, `(x, y)` as fractions of it.
fn squiggle(h: &mut H, at: &[(f32, f32)]) {
    let r = overlay(h).slide_rect_for_test().expect("a frame has been drawn");
    let pts: Vec<_> = at.iter().map(|&(x, y)| pos2(r.min.x + x * r.width(), r.min.y + y * r.height())).collect();
    overlay(h).ink_for_test(&pts);
}

fn tags_with_ink(h: &H) -> Vec<usize> {
    let doc = &h.state().session.active().unwrap().doc;
    doc.slides.iter().enumerate().filter(|(_, s)| deckcraft_engine::cmd::teacher_ink::read_ink(s).is_some()).map(|(i, _)| i).collect()
}

/// Where the first stroke's points sit in the slide, as fractions of it.
fn first_stroke_fractions(h: &mut H) -> Vec<(f32, f32)> {
    let r: Rect = overlay(h).slide_rect_for_test().unwrap();
    overlay(h).strokes[0].points.iter().map(|p| ((p.x - r.min.x) / r.width(), (p.y - r.min.y) / r.height())).collect()
}

const LINE: [(f32, f32); 4] = [(0.2, 0.3), (0.4, 0.35), (0.6, 0.5), (0.8, 0.45)];

/// Two decks open at once. No frame is drawn while both are open (the tab strip needs fonts a
/// bare checkout lacks), so the overlay is driven directly.
#[test]
fn ink_does_not_follow_the_teacher_to_another_deck() {
    let mut a = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut a);
    squiggle(&mut a, &LINE);
    teacher_off(&mut a);
    assert_eq!(tags_with_ink(&a), vec![0], "the ink is on deck A's first slide");
    let a_uid = a.state().session.active().unwrap().uid;

    // A second deck in the same window, with a slide at the same index.
    a.state_mut().session.execute("file.new", &json!({})).unwrap();
    assert_eq!(a.state().session.documents().len(), 2);
    assert_ne!(a.state().session.active().unwrap().uid, a_uid);
    a.state_mut().set_teacher_mode(true);
    {
        let o = a.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap();
        assert!(o.strokes.is_empty() && o.shapes.is_empty() && o.texts.is_empty(), "deck B starts clean");
        assert_ne!(o.deck(), Some(a_uid));
    }
    a.state_mut().set_teacher_mode(false);
    assert!(tags_with_ink(&a).is_empty(), "deck B got none of deck A's ink");

    // Back to deck A: its ink is still on it.
    a.state_mut().session.execute("window.next", &json!({"index": 0})).unwrap();
    assert_eq!(a.state().session.active().unwrap().uid, a_uid);
    assert_eq!(tags_with_ink(&a), vec![0]);
}

/// The old fault: Teacher Mode's marks were kept for the whole app, so deck A's ink came back on
/// whichever deck was opened next, even after A was closed.
#[test]
fn ink_does_not_reappear_on_a_deck_opened_after_the_first_is_closed() {
    let mut h = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut h);
    squiggle(&mut h, &LINE);
    teacher_off(&mut h);
    h.state_mut().session.execute("file.new", &json!({})).unwrap();
    h.state_mut().session.execute("window.next", &json!({"index": 0})).unwrap();
    h.state_mut().session.execute("file.close", &json!({"discard": true})).ok();
    h.run_steps(2);
    teacher_on(&mut h);
    let o = overlay(&mut h);
    assert!(o.strokes.is_empty() && o.shapes.is_empty() && o.texts.is_empty());
}

fn round_trip(format: &str, second_window: egui::Vec2) {
    let mut a = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut a);
    squiggle(&mut a, &LINE);
    let before = first_stroke_fractions(&mut a);
    teacher_off(&mut a);

    let saved = a.state_mut().session.execute("file.saveBytes", &json!({"format": format})).unwrap();
    let bytes = saved["data"].as_str().unwrap().to_string();

    // A brand new window with nothing remembered: the ink can only come from the file.
    let mut s = Session::new();
    s.execute("file.openBytes", &json!({"name": format!("deck.{format}"), "data": bytes})).unwrap();
    let mut b = harness_for(s, second_window);
    assert_eq!(tags_with_ink(&b), vec![0], "the ink came back with the file ({format})");
    teacher_on(&mut b);
    assert_eq!(overlay(&mut b).strokes.len(), 1);
    let after = first_stroke_fractions(&mut b);
    assert_eq!(before.len(), after.len());
    for (x, y) in before.iter().zip(&after) {
        assert!((x.0 - y.0).abs() < 0.001 && (x.1 - y.1).abs() < 0.001, "{x:?} vs {y:?}: ink keeps its place on the slide");
    }
}

#[test]
fn ink_survives_save_and_reopen_in_deckcraft_format() {
    round_trip("deckcraft", vec2(1200.0, 800.0));
}

#[test]
fn ink_survives_save_and_reopen_in_pptx() {
    round_trip("pptx", vec2(1200.0, 800.0));
}

#[test]
fn ink_keeps_its_place_on_a_bigger_screen() {
    round_trip("deckcraft", vec2(1800.0, 1100.0));
}

#[test]
fn opening_and_leaving_teacher_mode_without_drawing_changes_nothing() {
    let mut h = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut h);
    squiggle(&mut h, &LINE);
    teacher_off(&mut h);
    let (rev, undo) = {
        let d = h.state().session.active().unwrap();
        (d.revision, d.history.undo.len())
    };
    teacher_on(&mut h);
    teacher_off(&mut h);
    let d = h.state().session.active().unwrap();
    assert_eq!((d.revision, d.history.undo.len()), (rev, undo), "no write, so no new undo step or edit");
}

#[test]
fn erasing_all_the_ink_removes_it_from_the_slide() {
    let mut h = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut h);
    squiggle(&mut h, &LINE);
    teacher_off(&mut h);
    teacher_on(&mut h);
    overlay(&mut h).clear();
    teacher_off(&mut h);
    assert!(tags_with_ink(&h).is_empty());
}

#[test]
fn undoing_another_edit_keeps_the_ink() {
    let mut h = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    teacher_on(&mut h);
    squiggle(&mut h, &LINE);
    teacher_off(&mut h);
    h.state_mut().session.execute("slide.new", &json!({})).unwrap();
    h.state_mut().session.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(tags_with_ink(&h), vec![0]);
}

#[test]
fn unreadable_stored_ink_is_no_ink() {
    let mut h = harness_for(deck_of_three(), vec2(1200.0, 800.0));
    for bad in ["", "not json", "{\"v\":99}", "{\"v\":1,\"strokes\":[{\"p\":[],\"c\":[0,0,0,255],\"w\":0.1}]}"] {
        let mut o = TeacherOverlay::new();
        o.load_stored(0, bad);
        o.set_slide_rect(Rect::from_min_size(pos2(0.0, 0.0), vec2(960.0, 540.0)));
        assert!(o.strokes.is_empty());
    }
    teacher_on(&mut h);
    assert!(overlay(&mut h).strokes.is_empty());
}

#[test]
fn ink_saved_before_the_thinner_pens_keeps_its_width_as_a_share_of_the_slide() {
    // A stroke saved at the old medium width (0.62% of the slide's height) is shown at that share
    // on any screen: thinner pens change new ink only.
    let mut o = TeacherOverlay::default();
    o.start_on_slide(0);
    o.load_stored(0, r#"{"v":1,"strokes":[{"p":[[0.1,0.1],[0.5,0.5]],"c":[230,40,40,255],"w":0.0062}]}"#);
    o.set_slide_rect(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(3840.0, 2160.0)));
    let w = o.strokes[0].width;
    assert!((w - 0.0062 * 2160.0).abs() < 0.01, "the old stroke is {w} points wide on a 2160-point slide");
}
