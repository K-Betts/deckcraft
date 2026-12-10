//! Crop mode (Picture Format › Crop): crop handles, moving and scaling the picture under the
//! frame, the crop commands, one undo step per session, and saving the crop as `srcRect`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use deckcraft_geom::Xfrm;
use deckcraft_model::ShapeKind;
use serde_json::json;

use crate::Session;
use crate::tools::{Hit, Mods, PointerEvent, PointerKind};

fn png(w: u32, h: u32) -> Vec<u8> {
    let mut img = image::RgbaImage::new(w, h);
    for (x, _, p) in img.enumerate_pixels_mut() {
        *p = if x < w / 2 { image::Rgba([200, 30, 30, 255]) } else { image::Rgba([30, 30, 200, 255]) };
    }
    let mut out = Vec::new();
    image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A blank slide with one 200 × 100 pt picture at (100, 100), selected.
fn session() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    s.execute("insert.picture", &json!({"name": "a.png", "data": crate::cmd::base64_encode(&png(40, 20)), "rect": [100, 100, 200, 100]})).unwrap();
    let x = frame(&s);
    assert_eq!((x.x, x.y, x.w, x.h), (100.0, 100.0, 200.0, 100.0), "{x:?}");
    s
}

fn picture(s: &Session) -> deckcraft_model::Shape {
    s.doc().unwrap().selected_shapes()[0].clone()
}

fn frame(s: &Session) -> Xfrm {
    picture(s).xfrm.unwrap()
}

fn crop(s: &Session) -> [f64; 4] {
    match picture(s).kind {
        ShapeKind::Picture { fill } => fill.crop,
        _ => panic!("not a picture"),
    }
}

/// The whole picture's box on the slide.
fn whole(s: &Session) -> deckcraft_geom::Rect {
    let x = frame(s);
    deckcraft_render::crop_dest(deckcraft_geom::Rect::new(x.x, x.y, x.x + x.w, x.y + x.h), crop(s))
}

fn undo_steps(s: &Session) -> usize {
    s.doc().unwrap().history.undo.len()
}

fn ev(s: &mut Session, kind: PointerKind, x: f64, y: f64) {
    s.pointer(PointerEvent { kind, x, y, mods: Mods::default(), tol: 4.0, pressure: None }).unwrap();
}

fn drag(s: &mut Session, from: (f64, f64), to: (f64, f64)) {
    ev(s, PointerKind::Down, from.0, from.1);
    ev(s, PointerKind::Drag, (from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    ev(s, PointerKind::Drag, to.0, to.1);
    ev(s, PointerKind::Up, to.0, to.1);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn crop_handles_pan_and_scale_make_one_undo_step() {
    let mut s = session();
    let steps = undo_steps(&s);
    s.execute("picture.cropMode", &json!({"on": true})).unwrap();
    let id = picture(&s).id;
    assert_eq!(s.tool.cropping(s.doc().unwrap()), Some(id));
    // The crop handles replace the resize handles.
    assert_eq!(s.hit_test(deckcraft_geom::Point::new(300.0, 150.0), 4.0), Some(Hit::CropEdge { id, handle: 3 }));
    // Right crop handle in by 50: the frame narrows, the picture stays.
    drag(&mut s, (300.0, 150.0), (250.0, 150.0));
    let x = frame(&s);
    assert!(near(x.x, 100.0) && near(x.w, 150.0), "{x:?}");
    assert!(near(crop(&s)[2], 0.25), "{:?}", crop(&s));
    let w = whole(&s);
    assert!(near(w.x0, 100.0) && near(w.x1, 300.0), "{w:?}");
    // Top-left corner in by (20, 10).
    drag(&mut s, (100.0, 100.0), (120.0, 110.0));
    let x = frame(&s);
    assert!(near(x.x, 120.0) && near(x.y, 110.0) && near(x.w, 130.0) && near(x.h, 90.0), "{x:?}");
    // Drag inside: the picture moves under the fixed frame.
    drag(&mut s, (180.0, 150.0), (170.0, 150.0));
    assert!(near(frame(&s).x, 120.0) && near(frame(&s).w, 130.0));
    let w = whole(&s);
    assert!(near(w.x0, 90.0) && near(w.x1, 290.0), "{w:?}");
    // The picture's own corner (bottom right, now at 290, 200) scales it, its top left staying.
    assert_eq!(s.hit_test(deckcraft_geom::Point::new(290.0, 200.0), 4.0), Some(Hit::CropScale { id, corner: 2 }));
    drag(&mut s, (290.0, 200.0), (490.0, 300.0));
    let w = whole(&s);
    assert!(near(w.x0, 90.0) && near(w.y0, 100.0) && near(w.width(), 400.0) && near(w.height(), 200.0), "{w:?}");
    assert_eq!(undo_steps(&s), steps, "nothing is an undo step until crop mode ends");
    // Enter ends crop mode: one undo step, which takes the whole crop back.
    assert_eq!(s.key("Enter", Mods::default()).unwrap()["handled"], true);
    assert!(s.tool.crop.is_none());
    assert_eq!(undo_steps(&s), steps + 1);
    assert_eq!(s.doc().unwrap().history.undo.last().unwrap().label, "Crop");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(crop(&s), [0.0; 4]);
    let x = frame(&s);
    assert_eq!((x.x, x.y, x.w, x.h), (100.0, 100.0, 200.0, 100.0));
}

#[test]
fn shift_alt_and_outcrop() {
    let mut s = session();
    s.execute("picture.cropMode", &json!({})).unwrap();
    // Alt: the left edge moves too.
    s.pointer(PointerEvent { kind: PointerKind::Down, x: 300.0, y: 150.0, tol: 4.0, ..Default::default() }).unwrap();
    s.pointer(PointerEvent {
        kind: PointerKind::Drag,
        x: 280.0,
        y: 150.0,
        tol: 4.0,
        mods: Mods { alt: true, ..Default::default() },
        ..Default::default()
    })
    .unwrap();
    s.pointer(PointerEvent { kind: PointerKind::Up, x: 280.0, y: 150.0, tol: 4.0, ..Default::default() }).unwrap();
    let x = frame(&s);
    assert!(near(x.x, 120.0) && near(x.w, 160.0), "{x:?}");
    // Dragging a handle past the picture adds space around it: a negative crop.
    drag(&mut s, (200.0, 200.0), (200.0, 220.0));
    assert!(near(crop(&s)[3], -0.2), "{:?}", crop(&s));
    // Shift on a corner keeps the frame's shape.
    let before = frame(&s);
    let corner = (before.x + before.w, before.y + before.h);
    s.pointer(PointerEvent { kind: PointerKind::Down, x: corner.0, y: corner.1, tol: 4.0, ..Default::default() }).unwrap();
    s.pointer(PointerEvent {
        kind: PointerKind::Drag,
        x: corner.0 - 40.0,
        y: corner.1,
        tol: 4.0,
        mods: Mods { shift: true, ..Default::default() },
        ..Default::default()
    })
    .unwrap();
    s.pointer(PointerEvent { kind: PointerKind::Up, x: corner.0 - 40.0, y: corner.1, tol: 4.0, ..Default::default() }).unwrap();
    let after = frame(&s);
    assert!(near(after.w / after.h, before.w / before.h), "{before:?} {after:?}");
}

#[test]
fn double_click_starts_crop_and_a_click_elsewhere_ends_it() {
    let mut s = session();
    let steps = undo_steps(&s);
    ev(&mut s, PointerKind::Down, 200.0, 150.0);
    ev(&mut s, PointerKind::Up, 200.0, 150.0);
    ev(&mut s, PointerKind::DoubleClick, 200.0, 150.0);
    assert!(s.tool.crop.is_some(), "double-click a picture: crop mode");
    drag(&mut s, (200.0, 100.0), (200.0, 130.0));
    assert!(near(crop(&s)[1], 0.3));
    // A click on empty slide ends it and keeps the crop.
    ev(&mut s, PointerKind::Down, 600.0, 450.0);
    ev(&mut s, PointerKind::Up, 600.0, 450.0);
    assert!(s.tool.crop.is_none());
    assert_eq!(undo_steps(&s), steps + 1);
    let sh = s.doc().unwrap().doc.slides[s.doc().unwrap().selection.slide].shapes[0].clone();
    let ShapeKind::Picture { fill } = sh.kind else { panic!() };
    assert!(near(fill.crop[1], 0.3));
    // Double-click in crop mode ends it too; Escape and Crop again as well.
    s.execute("edit.select", &json!({"ids": [sh.id]})).unwrap();
    s.execute("picture.cropMode", &json!({})).unwrap();
    ev(&mut s, PointerKind::DoubleClick, 200.0, 150.0);
    assert!(s.tool.crop.is_none());
    s.execute("picture.cropMode", &json!({})).unwrap();
    assert_eq!(s.key("Escape", Mods::default()).unwrap()["handled"], true);
    assert!(s.tool.crop.is_none());
    s.execute("picture.cropMode", &json!({})).unwrap();
    s.execute("picture.cropMode", &json!({})).unwrap();
    assert!(s.tool.crop.is_none(), "Crop again ends it");
    assert_eq!(undo_steps(&s), steps + 1, "sessions that changed nothing add no step");
}

#[test]
fn other_edits_and_undo_end_crop_mode_first() {
    let mut s = session();
    let steps = undo_steps(&s);
    s.execute("picture.cropMode", &json!({})).unwrap();
    // Crop commands in crop mode join its step.
    s.execute("picture.cropEdges", &json!({"left": 20})).unwrap();
    s.execute("picture.cropPan", &json!({"dx": -5})).unwrap();
    assert!(s.tool.crop.is_some());
    assert_eq!(undo_steps(&s), steps);
    // Undo in crop mode takes the whole crop back.
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.tool.crop.is_none());
    assert_eq!(crop(&s), [0.0; 4]);
    // Another edit ends crop mode first: two steps, the crop and the edit.
    s.execute("picture.cropMode", &json!({})).unwrap();
    s.execute("picture.cropEdges", &json!({"top": 10})).unwrap();
    s.execute("picture.adjust", &json!({"brightness": 0.2})).unwrap();
    assert!(s.tool.crop.is_none());
    let labels: Vec<String> = s.doc().unwrap().history.undo.iter().rev().take(2).map(|e| e.label.clone()).collect();
    assert_eq!(labels[1], "Crop", "{labels:?}");
    // Selecting something else (another slide) ends it too, keeping the step.
    s.execute("picture.cropMode", &json!({})).unwrap();
    s.execute("picture.cropEdges", &json!({"bottom": 10})).unwrap();
    let before = undo_steps(&s);
    s.execute("edit.select", &json!({"ids": []})).ok();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    assert!(s.tool.crop.is_none());
    assert_eq!(undo_steps(&s), before + 2, "the crop step and the new slide");
}

#[test]
fn crop_commands_outside_crop_mode_are_each_an_undo_step() {
    let mut s = session();
    let steps = undo_steps(&s);
    s.execute("picture.cropEdges", &json!({"left": 50, "right": -20})).unwrap();
    let x = frame(&s);
    assert!(near(x.x, 150.0) && near(x.w, 170.0), "{x:?}");
    assert!(near(crop(&s)[0], 0.25) && near(crop(&s)[2], -0.1));
    s.execute("picture.cropReset", &json!({})).unwrap();
    assert_eq!(crop(&s), [0.0; 4]);
    let x = frame(&s);
    assert!(near(x.x, 100.0) && near(x.w, 200.0), "reset gives the whole picture back where it was: {x:?}");
    s.execute("picture.cropAspect", &json!({"ratio": 1.0})).unwrap();
    let x = frame(&s);
    assert!(near(x.w, 100.0) && near(x.h, 100.0) && near(x.x, 150.0), "{x:?}");
    s.execute("picture.cropFit", &json!({"mode": "fit"})).unwrap();
    let w = whole(&s);
    assert!(near(w.width(), 100.0) && near(w.height(), 50.0), "{w:?}");
    s.execute("picture.cropFit", &json!({"mode": "fill"})).unwrap();
    let w = whole(&s);
    assert!(near(w.width(), 200.0) && near(w.height(), 100.0), "{w:?}");
    s.execute("picture.cropScale", &json!({"by": 1.5})).unwrap();
    assert!(near(whole(&s).width(), 300.0));
    assert_eq!(undo_steps(&s), steps + 6);
}

#[test]
fn bad_crops_never_crash_or_change_anything() {
    let mut s = session();
    for (id, p) in [
        ("picture.cropEdges", json!({"left": f64::MAX})),
        ("picture.cropEdges", json!({"left": 150, "right": 150})),
        ("picture.cropEdges", json!({})),
        ("picture.cropPan", json!({"dx": "x"})),
        ("picture.cropScale", json!({"by": 0})),
        ("picture.cropScale", json!({"by": -1})),
        ("picture.cropAspect", json!({"ratio": 0})),
        ("picture.cropFit", json!({"mode": "stretch"})),
    ] {
        let _ = s.execute(id, &p);
        assert!(crop(&s).iter().all(|v| v.is_finite() && *v > -10.0 - 1e-9 && *v <= 0.99 + 1e-9), "{id} {p}: {:?}", crop(&s));
        assert!(frame(&s).w > 0.0, "{id} {p}");
    }
    // Wild drags stay in range.
    s.execute("picture.cropMode", &json!({})).unwrap();
    drag(&mut s, (300.0, 150.0), (-9000.0, 150.0));
    drag(&mut s, (150.0, 150.0), (90_000.0, -90_000.0));
    ev(&mut s, PointerKind::Drag, f64::NAN, 3.0);
    assert!(crop(&s).iter().all(|v| v.is_finite() && *v >= -10.0 - 1e-9 && *v <= 0.99 + 1e-9), "{:?}", crop(&s));
    // A cancelled crop drag puts the frame back.
    let before = (frame(&s), crop(&s));
    let x = before.0;
    ev(&mut s, PointerKind::Down, x.x + x.w, x.y + x.h / 2.0);
    ev(&mut s, PointerKind::Drag, x.x + x.w - 10.0, x.y + x.h / 2.0);
    s.cancel_drag();
    assert_eq!((frame(&s), crop(&s)), before);
    s.end_crop();
    // Crop mode needs a picture; a locked one can't be cropped.
    s.execute("shape.lock", &json!({"locked": true})).unwrap();
    assert!(s.execute("picture.cropMode", &json!({"on": true})).is_err());
    assert!(s.execute("picture.cropEdges", &json!({"left": 5})).is_err());
    s.execute("edit.select", &json!({"ids": []})).ok();
    s.execute("insert.textBox", &json!({})).ok();
    assert!(s.execute("picture.cropMode", &json!({"on": true})).is_err());
}

/// A deck made here with a crop that cuts in on two sides and reaches past the picture on a
/// third saves it as `srcRect` (negative for the outcrop) and reads it back the same.
#[test]
fn crop_round_trips_as_src_rect() {
    let mut s = session();
    s.execute("picture.cropEdges", &json!({"left": 50, "top": 10, "bottom": -20})).unwrap();
    let want = crop(&s);
    let want_frame = frame(&s);
    let index = s.doc().unwrap().selection.slide;
    let part = format!("ppt/slides/slide{}.xml", index + 1);
    let xml_of = |bytes: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut z.by_name(&part).unwrap(), &mut xml).unwrap();
        let start = xml.find("<p:pic").unwrap();
        let end = xml[start..].find("</p:pic>").unwrap() + start;
        xml[start..end].to_string()
    };
    let bytes = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
    let pic = xml_of(&bytes);
    assert!(pic.contains(r#"<a:srcRect l="25000" t="10000" r="0" b="-20000"/>"#), "{pic}");
    let back = deckcraft_pptx::import(&bytes).unwrap();
    let sh = &back.slides[index].shapes[0];
    let ShapeKind::Picture { fill } = &sh.kind else { panic!("not a picture") };
    for (a, b) in fill.crop.iter().zip(want) {
        assert!((a - b).abs() < 1e-5, "{:?} {want:?}", fill.crop);
    }
    let x = sh.xfrm.unwrap();
    assert!((x.x - want_frame.x).abs() < 0.01 && (x.w - want_frame.w).abs() < 0.01 && (x.h - want_frame.h).abs() < 0.01);
    // Saved again, the picture's XML is the same.
    let again = deckcraft_pptx::export(&back).unwrap();
    assert_eq!(xml_of(&again), pic);
}
