//! The hold-to-snap recogniser: wobbly hand-drawn shapes become clean ones, and handwriting
//! and scribbles are left alone.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f32::consts::{PI, TAU};

use egui::{Pos2, pos2};

use crate::maths::shape_snap::{Snap, recognise};

/// Deterministic pseudo-random value in -1..1.
fn jitter(i: usize, seed: f32) -> f32 {
    let x = (i as f32 * 12.9898 + seed * 78.233).sin() * 43758.547;
    (x - x.floor()) * 2.0 - 1.0
}

/// Points every ~`step` along a polyline, with slow wobble plus jitter of up to `amp`.
fn along(corners: &[Pos2], step: f32, amp: f32, seed: f32) -> Vec<Pos2> {
    let mut out = Vec::new();
    for w in corners.windows(2) {
        let len = (w[1] - w[0]).length();
        let n = (len / step).ceil().max(1.0) as usize;
        for k in 0..n {
            out.push(w[0] + (w[1] - w[0]) * (k as f32 / n as f32));
        }
    }
    if let Some(l) = corners.last() {
        out.push(*l);
    }
    wobble(out, amp, seed)
}

fn wobble(pts: Vec<Pos2>, amp: f32, seed: f32) -> Vec<Pos2> {
    pts.into_iter()
        .enumerate()
        .map(|(i, p)| {
            let slow = (i as f32 * 0.11 + seed).sin() * amp;
            let slow2 = (i as f32 * 0.07 + seed * 2.0).cos() * amp;
            p + egui::vec2(slow + jitter(i, seed) * amp * 0.5, slow2 + jitter(i + 999, seed) * amp * 0.5)
        })
        .collect()
}

/// An ellipse arc from angle `a0` to `a1` (radians), centre `c`, radii `rx`, `ry`.
fn arc(c: Pos2, (rx, ry): (f32, f32), (a0, a1): (f32, f32), n: usize, (amp, seed): (f32, f32)) -> Vec<Pos2> {
    let pts = (0..=n)
        .map(|k| {
            let a = a0 + (a1 - a0) * k as f32 / n as f32;
            pos2(c.x + rx * a.cos(), c.y + ry * a.sin())
        })
        .collect();
    wobble(pts, amp, seed)
}

fn near(a: Pos2, b: Pos2, tol: f32) -> bool {
    (a - b).length() <= tol
}

// ---- lines ----

#[test]
fn wobbly_line_snaps_to_a_line() {
    let pts = along(&[pos2(100.0, 100.0), pos2(400.0, 230.0)], 6.0, 2.0, 1.0);
    match recognise(&pts) {
        Some(Snap::Line(a, b)) => {
            assert!(near(a, pos2(100.0, 100.0), 6.0) && near(b, pos2(400.0, 230.0), 6.0), "{a:?} {b:?}");
        }
        other => panic!("expected a line, got {other:?}"),
    }
}

#[test]
fn near_horizontal_line_becomes_exactly_horizontal() {
    let pts = along(&[pos2(100.0, 300.0), pos2(500.0, 312.0)], 5.0, 1.5, 2.0);
    let Some(Snap::Line(a, b)) = recognise(&pts) else { panic!("expected a line") };
    assert_eq!(a.y, b.y);
}

#[test]
fn near_vertical_line_becomes_exactly_vertical_both_directions() {
    let down = along(&[pos2(300.0, 100.0), pos2(310.0, 450.0)], 5.0, 1.5, 3.0);
    let Some(Snap::Line(a, b)) = recognise(&down) else { panic!("expected a line") };
    assert_eq!(a.x, b.x);
    let up = along(&[pos2(310.0, 450.0), pos2(300.0, 100.0)], 5.0, 1.5, 4.0);
    let Some(Snap::Line(a, b)) = recognise(&up) else { panic!("expected a line") };
    assert_eq!(a.x, b.x);
    assert!(a.y > b.y, "direction is kept");
}

#[test]
fn clearly_diagonal_line_is_not_axis_snapped() {
    let pts = along(&[pos2(100.0, 100.0), pos2(400.0, 250.0)], 5.0, 1.0, 5.0);
    let Some(Snap::Line(a, b)) = recognise(&pts) else { panic!("expected a line") };
    assert!(a.y != b.y && a.x != b.x);
}

#[test]
fn held_pen_repeated_points_do_not_matter() {
    let mut pts = along(&[pos2(100.0, 100.0), pos2(400.0, 100.0)], 6.0, 1.0, 6.0);
    let last = *pts.last().unwrap();
    pts.extend(std::iter::repeat_n(last, 40));
    assert!(matches!(recognise(&pts), Some(Snap::Line(..))));
}

#[test]
fn gently_curved_line_is_left_alone() {
    // A shallow arc bulging by about 20% of its length: a curve, not a line.
    let pts: Vec<Pos2> = (0..=60)
        .map(|k| {
            let t = k as f32 / 60.0;
            pos2(100.0 + 300.0 * t, 200.0 - 60.0 * (PI * t).sin())
        })
        .collect();
    assert_eq!(recognise(&pts), None);
}

// ---- circles and ellipses ----

#[test]
fn wobbly_circle_becomes_a_circle() {
    let pts = arc(pos2(300.0, 300.0), (100.0, 100.0), (0.0, TAU), 120, (2.5, 7.0));
    let Some(Snap::Ellipse { from, to }) = recognise(&pts) else { panic!("expected an ellipse") };
    assert!(((to.x - from.x) - (to.y - from.y)).abs() < 0.01, "a circle has equal sides");
    assert!(near(pos2((from.x + to.x) / 2.0, (from.y + to.y) / 2.0), pos2(300.0, 300.0), 6.0));
    assert!(((to.x - from.x) - 200.0).abs() < 12.0);
}

#[test]
fn circle_with_overshoot_still_snaps() {
    // Drawn a little past the start, as people do.
    let pts = arc(pos2(300.0, 300.0), (90.0, 90.0), (-1.5, -1.5 + TAU + 0.3), 130, (2.0, 8.0));
    assert!(matches!(recognise(&pts), Some(Snap::Ellipse { .. })));
}

#[test]
fn wide_ellipse_stays_an_ellipse() {
    let pts = arc(pos2(300.0, 300.0), (160.0, 70.0), (1.0, 1.0 + TAU), 140, (2.0, 9.0));
    let Some(Snap::Ellipse { from, to }) = recognise(&pts) else { panic!("expected an ellipse") };
    let (w, h) = (to.x - from.x, to.y - from.y);
    assert!(w > 1.8 * h, "{w} x {h}");
}

#[test]
fn closed_letter_o_may_become_an_ellipse() {
    let pts = arc(pos2(200.0, 200.0), (30.0, 45.0), (0.0, TAU), 80, (1.0, 10.0));
    assert!(matches!(recognise(&pts), Some(Snap::Ellipse { .. })));
}

// ---- rectangles and triangles ----

fn rect_corners(x0: f32, y0: f32, x1: f32, y1: f32) -> Vec<Pos2> {
    vec![pos2(x0, y0), pos2(x1, y0), pos2(x1, y1), pos2(x0, y1), pos2(x0, y0)]
}

#[test]
fn wobbly_rectangle_becomes_an_axis_aligned_rect() {
    let pts = along(&rect_corners(100.0, 100.0, 420.0, 280.0), 6.0, 2.5, 11.0);
    let Some(Snap::Rect { from, to }) = recognise(&pts) else { panic!("expected a rect") };
    assert!(near(from, pos2(100.0, 100.0), 10.0) && near(to, pos2(420.0, 280.0), 10.0), "{from:?} {to:?}");
}

#[test]
fn rectangle_started_mid_edge_and_drawn_anticlockwise() {
    let mut c = vec![pos2(260.0, 100.0), pos2(100.0, 100.0), pos2(100.0, 280.0), pos2(420.0, 280.0), pos2(420.0, 100.0)];
    c.push(pos2(260.0, 100.0));
    let pts = along(&c, 6.0, 2.0, 12.0);
    assert!(matches!(recognise(&pts), Some(Snap::Rect { .. })));
}

#[test]
fn slightly_tilted_rectangle_is_made_axis_aligned() {
    let (s, c) = (0.08_f32.sin(), 0.08_f32.cos());
    let rot = |p: Pos2| pos2(300.0 + (p.x - 300.0) * c - (p.y - 200.0) * s, 200.0 + (p.x - 300.0) * s + (p.y - 200.0) * c);
    let corners: Vec<Pos2> = rect_corners(100.0, 100.0, 500.0, 300.0).into_iter().map(rot).collect();
    let pts = along(&corners, 6.0, 1.5, 13.0);
    assert!(matches!(recognise(&pts), Some(Snap::Rect { .. })));
}

#[test]
fn diamond_becomes_a_polygon_not_a_rect() {
    let c = vec![pos2(300.0, 100.0), pos2(420.0, 220.0), pos2(300.0, 340.0), pos2(180.0, 220.0), pos2(300.0, 100.0)];
    let pts = along(&c, 6.0, 2.0, 14.0);
    match recognise(&pts) {
        Some(Snap::Polygon(v)) => assert_eq!(v.len(), 4),
        other => panic!("expected a polygon, got {other:?}"),
    }
}

#[test]
fn wobbly_triangle_becomes_a_triangle() {
    let c = vec![pos2(300.0, 100.0), pos2(480.0, 380.0), pos2(120.0, 380.0), pos2(300.0, 100.0)];
    let pts = along(&c, 6.0, 2.5, 15.0);
    let Some(Snap::Polygon(v)) = recognise(&pts) else { panic!("expected a triangle") };
    assert_eq!(v.len(), 3);
    for want in [pos2(300.0, 100.0), pos2(480.0, 380.0), pos2(120.0, 380.0)] {
        assert!(v.iter().any(|p| near(*p, want, 20.0)), "no corner near {want:?} in {v:?}");
    }
}

#[test]
fn triangle_started_mid_side() {
    let c = vec![pos2(390.0, 240.0), pos2(480.0, 380.0), pos2(120.0, 380.0), pos2(300.0, 100.0), pos2(390.0, 240.0)];
    let pts = along(&c, 6.0, 2.0, 16.0);
    let Some(Snap::Polygon(v)) = recognise(&pts) else { panic!("expected a triangle") };
    assert_eq!(v.len(), 3);
}

// ---- things that must not snap ----

#[test]
fn tiny_strokes_never_snap() {
    assert_eq!(recognise(&[]), None);
    assert_eq!(recognise(&[pos2(10.0, 10.0)]), None);
    let dot = along(&[pos2(100.0, 100.0), pos2(103.0, 101.0)], 0.5, 0.2, 17.0);
    assert_eq!(recognise(&dot), None);
    let short = along(&[pos2(100.0, 100.0), pos2(125.0, 100.0)], 2.0, 0.2, 18.0);
    assert_eq!(recognise(&short), None);
    let small_circle = arc(pos2(100.0, 100.0), (8.0, 8.0), (0.0, TAU), 40, (0.3, 19.0));
    assert_eq!(recognise(&small_circle), None);
}

#[test]
fn non_finite_points_do_not_panic() {
    let pts = vec![pos2(f32::NAN, 0.0), pos2(1.0, f32::INFINITY), pos2(0.0, 0.0)];
    assert_eq!(recognise(&pts), None);
}

#[test]
fn wobbly_s_is_left_alone() {
    let mut pts = arc(pos2(200.0, 150.0), (50.0, 50.0), (-0.3, -0.3 - PI * 1.1), 40, (1.5, 20.0));
    let end = *pts.last().unwrap();
    pts.extend(arc(pos2(end.x + 20.0, end.y + 50.0), (50.0, 50.0), (-PI * 1.1 - 0.6, -PI * 1.1 - 0.6 + PI * 1.1), 40, (1.5, 21.0)));
    // Whatever the exact S is, it is not a closed outline.
    assert_eq!(recognise(&pts), None);
}

#[test]
fn handwritten_two_is_left_alone() {
    let mut c = arc(pos2(200.0, 150.0), (45.0, 45.0), (PI, TAU + 0.6), 40, (1.0, 22.0));
    let last = *c.last().unwrap();
    c.extend(along(&[last, pos2(150.0, 300.0), pos2(260.0, 300.0)], 5.0, 1.0, 23.0));
    assert_eq!(recognise(&c), None);
}

#[test]
fn handwritten_five_is_left_alone() {
    let mut c = along(&[pos2(260.0, 100.0), pos2(170.0, 100.0), pos2(160.0, 180.0)], 5.0, 1.0, 24.0);
    c.extend(arc(pos2(190.0, 235.0), (60.0, 55.0), (-2.0, 2.2), 40, (1.0, 25.0)));
    assert_eq!(recognise(&c), None);
}

#[test]
fn zigzag_is_left_alone() {
    let c = vec![pos2(100.0, 100.0), pos2(180.0, 200.0), pos2(260.0, 100.0), pos2(340.0, 200.0), pos2(420.0, 100.0)];
    assert_eq!(recognise(&along(&c, 6.0, 1.5, 26.0)), None);
}

#[test]
fn spiral_is_left_alone() {
    let pts: Vec<Pos2> = (0..200)
        .map(|k| {
            let a = k as f32 * 0.07;
            let r = 10.0 + a * 7.0;
            pos2(300.0 + r * a.cos(), 300.0 + r * a.sin())
        })
        .collect();
    assert_eq!(recognise(&pts), None);
}

#[test]
fn open_c_is_left_alone() {
    let pts = arc(pos2(200.0, 200.0), (60.0, 80.0), (0.7, TAU - 0.7), 80, (1.0, 27.0));
    assert_eq!(recognise(&pts), None);
}

#[test]
fn zero_written_with_a_gap_is_left_alone() {
    let pts = arc(pos2(200.0, 200.0), (50.0, 80.0), (-1.2, -1.2 + TAU - 1.0), 90, (1.0, 28.0));
    assert_eq!(recognise(&pts), None);
}

#[test]
fn figure_of_eight_is_left_alone() {
    let pts: Vec<Pos2> = (0..=120)
        .map(|k| {
            let a = k as f32 / 120.0 * TAU;
            pos2(300.0 + 80.0 * a.sin(), 300.0 + 80.0 * (2.0 * a).sin() * 0.9)
        })
        .collect();
    assert_eq!(recognise(&pts), None);
}

#[test]
fn scribble_is_left_alone() {
    let pts: Vec<Pos2> = (0..150).map(|i| pos2(200.0 + jitter(i, 30.0) * 80.0, 200.0 + jitter(i + 500, 30.0) * 80.0)).collect();
    assert_eq!(recognise(&pts), None);
}

#[test]
fn minimum_size_grows_with_ink_scale() {
    use super::shape_snap::recognise_scaled;
    let line = along(&[pos2(100.0, 100.0), pos2(170.0, 100.0)], 3.0, 0.2, 31.0);
    assert!(recognise_scaled(&line, 1.0).is_some(), "a 70pt line snaps at the reference size");
    assert_eq!(recognise_scaled(&line, 2.0), None, "the same 70pt mark is small on a board twice as tall");
    assert_eq!(recognise_scaled(&line, f32::NAN).is_some(), true, "a bad scale falls back to 1");
    let huge = [pos2(0.0, 0.0), pos2(1e30, 0.0), pos2(1e30, 1e30), pos2(0.0, 1e30), pos2(0.0, 0.0)];
    let _ = recognise(&huge);
}
