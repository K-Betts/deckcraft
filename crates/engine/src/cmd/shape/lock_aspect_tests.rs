//! Lock aspect ratio: a saved per-shape setting that corner handles follow, as in PowerPoint.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use deckcraft_model::ShapeId;
use serde_json::{Value, json};

use crate::Session;
use crate::tools::{Mods, PointerEvent, PointerKind};

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A blank slide with a 100 × 50 pt rectangle at (100, 100) and a 200 × 100 pt picture at
/// (300, 100); guides and grid off so a drag lands where it is sent.
fn scene() -> (Session, u64, u64) {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s.prefs.smart_guides = false;
    s.prefs.snap_to_grid = false;
    let rect = s.execute("shape.insert", &json!({"preset": "rect", "rect": [100, 100, 100, 50]})).unwrap()["id"].as_u64().unwrap();
    let pic = s
        .execute("insert.picture", &json!({"name": "a.png", "data": crate::cmd::base64_encode(&png()), "rect": [300, 100, 200, 100]}))
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    (s, rect, pic)
}

fn shape(s: &Session, id: u64) -> deckcraft_model::Shape {
    s.active().unwrap().shape(ShapeId(id as u32)).unwrap().clone()
}

/// Drags from `from` to `to` with no modifier keys; returns the pointer-down answer.
fn drag(s: &mut Session, from: (f64, f64), to: (f64, f64)) -> Value {
    let ev = |kind, (x, y): (f64, f64)| PointerEvent { kind, x, y, mods: Mods::default(), tol: 3.0, pressure: None };
    let down = s.pointer(ev(PointerKind::Down, from)).unwrap();
    s.pointer(ev(PointerKind::Drag, ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0))).unwrap();
    s.pointer(ev(PointerKind::Drag, to)).unwrap();
    s.pointer(ev(PointerKind::Up, to)).unwrap();
    down
}

fn size(s: &Session, id: u64) -> (f64, f64) {
    let x = shape(s, id).xfrm.unwrap();
    (x.w, x.h)
}

#[test]
fn lock_aspect_is_saved_on_the_shape_and_undoes() {
    let (mut s, rect, pic) = scene();
    assert!(!shape(&s, rect).keeps_aspect(), "a shape starts unlocked");
    assert!(shape(&s, pic).keeps_aspect(), "a picture starts locked");
    s.execute("shape.lockAspect", &json!({"locked": true, "ids": [rect]})).unwrap();
    assert_eq!(shape(&s, rect).lock_aspect, Some(true));
    s.execute("shape.lockAspect", &json!({"ids": [pic]})).unwrap();
    assert_eq!(shape(&s, pic).lock_aspect, Some(false), "no value toggles");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(shape(&s, pic).keeps_aspect());
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(!shape(&s, rect).keeps_aspect());
}

#[test]
fn corner_drag_keeps_proportions_of_a_locked_shape() {
    let (mut s, rect, _) = scene();
    s.execute("edit.select", &json!({"ids": [rect]})).unwrap();
    // Unlocked: the bottom-right corner goes where it is dragged.
    let down = drag(&mut s, (200.0, 150.0), (250.0, 160.0));
    assert_eq!(down["hit"]["kind"], "resize");
    assert_eq!(size(&s, rect), (150.0, 60.0));
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("shape.lockAspect", &json!({"locked": true})).unwrap();
    drag(&mut s, (200.0, 150.0), (250.0, 160.0));
    let (w, h) = size(&s, rect);
    assert!((w / h - 2.0).abs() < 1e-9 && w > 100.0, "{w} × {h} keeps 2:1");
}

#[test]
fn corner_drag_of_an_unlocked_picture_is_free() {
    let (mut s, _, pic) = scene();
    s.execute("edit.select", &json!({"ids": [pic]})).unwrap();
    drag(&mut s, (500.0, 200.0), (550.0, 210.0));
    let (w, h) = size(&s, pic);
    assert!((w / h - 2.0).abs() < 1e-9, "a picture keeps its proportions by default: {w} × {h}");
    s.execute("edit.undo", &json!({})).unwrap();
    s.execute("shape.lockAspect", &json!({"locked": false})).unwrap();
    drag(&mut s, (500.0, 200.0), (550.0, 210.0));
    assert_eq!(size(&s, pic), (250.0, 110.0));
}

#[test]
fn size_dialog_opens_with_the_saved_lock() {
    let (mut s, rect, pic) = scene();
    for (id, want) in [(rect, false), (pic, true)] {
        s.execute("shape.sizePosition", &json!({"ids": [id]})).unwrap();
        match s.ui_requests.last().unwrap() {
            crate::UiRequest::Dialog { params, .. } => assert_eq!(params["lockAspect"], want),
            other => panic!("expected a dialog, got {other:?}"),
        }
    }
}
