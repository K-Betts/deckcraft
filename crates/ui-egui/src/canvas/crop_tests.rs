//! Crop mode with the pointer: double-click a picture, drag its black crop handles and the
//! picture under them, Enter ends it as one undo step; the canvas menu starts it too.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use deckcraft_engine::Session;
use deckcraft_geom::Point;
use deckcraft_model::ShapeKind;
use egui::accesskit::Role;
use egui::{Event, Modifiers, Pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};

/// A blank slide with a 200 × 100 pt picture at (100, 100), not selected.
fn harness() -> Harness<'static, SlideApp> {
    let mut s = Session::with_new();
    s.execute("slide.layout", &json!({"layout": "blank"})).unwrap();
    // This fixture's pixels are generated here and belong to this test.
    let mut pixels = Vec::new();
    for _ in 0..(40 * 20) {
        pixels.extend([40, 120, 200, 255]);
    }
    let png = deckcraft_render::Image { width: 40, height: 20, pixels }.to_png();
    s.execute("insert.picture", &json!({"name": "crop.png", "data": deckcraft_engine::cmd::base64_encode(&png), "rect": [100, 100, 200, 100]}))
        .unwrap();
    s.execute("edit.deselect", &json!({})).unwrap();
    let mut h = crate::test_harness::harness_with(s, Services::default(), Harness::builder().with_size(vec2(1200.0, 800.0)), |_| {});
    h.run_steps(3);
    h
}

fn screen(h: &Harness<'_, SlideApp>, x: f64, y: f64) -> Pos2 {
    h.state().canvas_view.to_screen(Point::new(x, y))
}

fn click(h: &mut Harness<'static, SlideApp>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        let t = h.ctx.input(|i| i.time) + 0.05;
        h.input_mut().time = Some(t);
        h.event(Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.step();
    }
}

/// Drags from slide point `from` to `to`.
fn drag(h: &mut Harness<'static, SlideApp>, from: (f64, f64), to: (f64, f64)) {
    let (p, q) = (screen(h, from.0, from.1), screen(h, to.0, to.1));
    h.hover_at(p);
    h.step();
    h.drag_at(p);
    h.step();
    for k in 1..=4 {
        h.hover_at(p + (q - p) * k as f32 / 4.0);
        h.step();
    }
    h.drop_at(q);
    h.run_steps(2);
}

fn picture(h: &Harness<'_, SlideApp>) -> (deckcraft_geom::Xfrm, [f64; 4]) {
    let st = h.state().session.active().unwrap();
    st.shapes()
        .iter()
        .find_map(|sh| match &sh.kind {
            ShapeKind::Picture { fill } => Some((sh.xfrm.unwrap(), fill.crop)),
            _ => None,
        })
        .unwrap()
}

fn cropping(h: &Harness<'_, SlideApp>) -> bool {
    let st = h.state().session.active().unwrap();
    h.state().session.tool.cropping(st).is_some()
}

fn undo_steps(h: &Harness<'_, SlideApp>) -> usize {
    h.state().session.active().unwrap().history.undo.len()
}

#[test]
fn double_click_crop_handles_and_enter() {
    let mut h = harness();
    let steps = undo_steps(&h);
    let inside = screen(&h, 200.0, 150.0);
    click(&mut h, inside);
    click(&mut h, inside);
    h.run_steps(2);
    assert!(cropping(&h), "double-clicking a picture starts crop mode");
    // The right crop handle shows a sideways resize cursor and crops when dragged.
    let right = screen(&h, 300.0, 150.0);
    h.hover_at(right);
    h.run_steps(2);
    assert_eq!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal);
    drag(&mut h, (300.0, 150.0), (250.0, 150.0));
    let (x, crop) = picture(&h);
    assert!((x.w - 150.0).abs() < 1.0 && (x.x - 100.0).abs() < 0.01, "{x:?}");
    assert!((crop[2] - 0.25).abs() < 0.01, "{crop:?}");
    // Dragging inside moves the picture under the frame.
    drag(&mut h, (180.0, 150.0), (160.0, 150.0));
    let (x2, crop2) = picture(&h);
    assert!((x2.x - x.x).abs() < 0.01 && (x2.w - x.w).abs() < 0.01, "the frame stays: {x2:?}");
    assert!(crop2[0] > 0.05, "the picture moved left under it: {crop2:?}");
    assert!(cropping(&h));
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert!(!cropping(&h), "Enter ends crop mode");
    assert_eq!(undo_steps(&h), steps + 1, "the whole crop session is one undo step");
}

#[test]
fn the_canvas_menu_starts_crop_and_a_click_outside_ends_it() {
    let mut h = harness();
    let inside = screen(&h, 200.0, 150.0);
    click(&mut h, inside);
    h.event(Event::PointerButton { pos: inside, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    h.event(Event::PointerButton { pos: inside, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.get_by_role_and_label(Role::MenuItem, "Crop").click();
    h.run_steps(3);
    assert!(cropping(&h), "the canvas menu's Crop starts crop mode");
    drag(&mut h, (200.0, 100.0), (200.0, 120.0));
    assert!((picture(&h).1[1] - 0.2).abs() < 0.01, "{:?}", picture(&h).1);
    let outside = screen(&h, 700.0, 450.0);
    click(&mut h, outside);
    h.run_steps(2);
    assert!(!cropping(&h), "a click elsewhere ends crop mode");
    assert!((picture(&h).1[1] - 0.2).abs() < 0.01, "and keeps the crop");
}
