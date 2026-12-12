//! Format Shape › Text Box: PowerPoint's Top/Middle/Bottom Centered vertical alignment and the
//! body properties the pane shows when a shape keeps no value of its own.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use deckcraft_model::text::{Anchor, AutoFit};
use serde_json::json;

use crate::Session;
use crate::cmd::text::resolved_body;

fn session_with(cmd: &str, params: serde_json::Value) -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s.execute(cmd, &params).unwrap();
    s
}

fn body(s: &Session) -> deckcraft_model::text::BodyProps {
    let st = s.doc().unwrap();
    resolved_body(st, st.selected_shapes()[0])
}

#[test]
fn anchor_centered_sets_and_clears_anchor_ctr() {
    let mut s = session_with("insert.textBox", json!({"text": "x = 3", "rect": [50.0, 50.0, 200.0, 100.0]}));
    s.execute("format.anchor", &json!({"anchor": "middle", "centered": true})).unwrap();
    let b = body(&s);
    assert_eq!((b.anchor, b.anchor_ctr), (Some(Anchor::Middle), Some(true)));
    // Home › Align Text sends no `centered`: the block stays centred, only the anchor moves.
    s.execute("format.anchor", &json!({"anchor": "bottom"})).unwrap();
    let b = body(&s);
    assert_eq!((b.anchor, b.anchor_ctr), (Some(Anchor::Bottom), Some(true)));
    s.execute("format.anchor", &json!({"anchor": "top", "centered": false})).unwrap();
    let b = body(&s);
    assert_eq!((b.anchor, b.anchor_ctr), (Some(Anchor::Top), Some(false)));
    // One undo step per change.
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(body(&s).anchor_ctr, Some(true));
}

#[test]
fn anchor_centered_must_be_a_bool() {
    let mut s = session_with("insert.textBox", json!({"text": "y", "rect": [50.0, 50.0, 200.0, 100.0]}));
    let rev = s.doc().unwrap().revision;
    let e = s.execute("format.anchor", &json!({"anchor": "top", "centered": "yes"})).unwrap_err().to_string();
    assert!(e.contains("`centered` must be true or false"), "{e}");
    assert_eq!(s.doc().unwrap().revision, rev, "a refused call changes nothing");
}

/// Regression: the pane read the shape's own body, so a rectangle (drawn with its text in the
/// middle) showed Vertical alignment Top, and a text box (which grows to fit) showed Do not Autofit.
#[test]
fn resolved_body_reads_powerpoints_defaults() {
    let s = session_with("shape.insert", json!({"preset": "rect", "rect": [40.0, 40.0, 120.0, 80.0]}));
    let b = body(&s);
    assert_eq!(b.anchor, Some(Anchor::Middle));
    assert_eq!(b.anchor_ctr, Some(false));
    assert_eq!((b.inset_l, b.inset_r, b.inset_t, b.inset_b), (Some(7.2), Some(7.2), Some(3.6), Some(3.6)));
    assert_eq!(b.wrap, Some(true));
    let s = session_with("insert.textBox", json!({"text": "z", "rect": [50.0, 50.0, 200.0, 100.0]}));
    let b = body(&s);
    assert_eq!(b.anchor, Some(Anchor::Top));
    assert!(matches!(b.autofit, Some(AutoFit::Shape)), "{:?}", b.autofit);
}

/// What a shape sets itself wins over the defaults.
#[test]
fn resolved_body_keeps_the_shapes_own_values() {
    let mut s = session_with("shape.insert", json!({"preset": "rect", "rect": [40.0, 40.0, 120.0, 80.0]}));
    s.execute("format.margins", &json!({"left": 0, "bottom": 12})).unwrap();
    s.execute("format.anchor", &json!({"anchor": "bottom"})).unwrap();
    let b = body(&s);
    assert_eq!((b.inset_l, b.inset_b, b.inset_r), (Some(0.0), Some(12.0), Some(7.2)));
    assert_eq!(b.anchor, Some(Anchor::Bottom));
}
