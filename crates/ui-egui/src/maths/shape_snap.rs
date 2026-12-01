//! Hold-to-snap shape recognition for Teacher Mode's pen: given a freehand stroke, decide
//! whether it was meant as a straight line, a circle or ellipse, a rectangle or a triangle.
//!
//! Pure geometry with no dependencies beyond egui's `Pos2`, so it runs the same on the Mac and
//! in the browser. Returning `None` is always safe: the stroke then stays as it was drawn.

use egui::{Pos2, pos2};

/// A recognised shape. Points are in the same space as the stroke.
#[derive(Clone, Debug, PartialEq)]
pub enum Snap {
    /// A straight line from one end to the other (exactly horizontal or vertical when close).
    Line(Pos2, Pos2),
    /// An ellipse filling this box; a circle when the box is a square.
    Ellipse { from: Pos2, to: Pos2 },
    /// An axis-aligned rectangle with these opposite corners (`from` is the top left).
    Rect { from: Pos2, to: Pos2 },
    /// A closed polygon: a triangle, or a tilted rectangle or diamond. The last point joins the first.
    Polygon(Vec<Pos2>),
}

/// Strokes smaller than this (in points, along the path and across the box) are never snapped.
const MIN_SIZE: f32 = 40.0;
const MIN_POINTS: usize = 8;
const SAMPLES: usize = 64;
/// A line may stray this far from the chord, as a fraction of the chord.
const LINE_DEVIATION: f32 = 0.08;
/// A line's path may be at most this much longer than its chord.
const LINE_STRAIGHTNESS: f32 = 0.9;
/// Lines this close to horizontal or vertical (degrees) are made exactly so.
const AXIS_SNAP_DEG: f32 = 6.0;
/// A closed shape's ends must be closer than this fraction of the path length...
const CLOSE_PATH_FRACTION: f32 = 0.12;
/// ...and this fraction of the box diagonal.
const CLOSE_DIAGONAL_FRACTION: f32 = 0.2;
/// An ellipse is made a circle when its sides differ by less than this fraction.
const CIRCLE_TOLERANCE: f32 = 0.15;
/// Corner-finding tolerance as a fraction of the box diagonal.
const CORNER_TOLERANCE: f32 = 0.07;
/// A bend gentler than this (degrees) is not a corner.
const STRAIGHT_BEND_DEG: f32 = 30.0;
/// A rectangle whose sides are within this many degrees of the axes is made axis-aligned.
const RECT_AXIS_DEG: f32 = 15.0;

/// Decide what, if anything, a finished freehand stroke was meant to be.
pub fn recognise(points: &[Pos2]) -> Option<Snap> {
    recognise_scaled(points, 1.0)
}

/// As [`recognise`], for ink drawn `scale` times bigger than at the 810pt reference height, so the
/// minimum size grows with it (a small scribble on a big board is not a shape).
pub fn recognise_scaled(points: &[Pos2], scale: f32) -> Option<Snap> {
    let scale = if scale.is_finite() { scale.clamp(0.25, 6.0) } else { 1.0 };
    let min_size = MIN_SIZE * scale;
    let pts = dedupe(points);
    if pts.len() < MIN_POINTS {
        return None;
    }
    let length = path_length(&pts);
    let (min, max) = bounds(&pts);
    let diag = (max - min).length();
    if !length.is_finite() || !diag.is_finite() || length < min_size || diag < min_size {
        return None;
    }
    let rs = resample(&pts, length, SAMPLES);
    let (first, last) = (*rs.first()?, *rs.last()?);
    let gap = (last - first).length();

    if let Some(line) = as_line(&rs, length, min_size) {
        return Some(line);
    }
    // Everything else is a closed outline.
    if gap > CLOSE_PATH_FRACTION * length || gap > CLOSE_DIAGONAL_FRACTION * diag {
        return None;
    }
    let turning = total_turning(&rs);
    if !(1.3 * std::f32::consts::PI..=2.6 * std::f32::consts::PI).contains(&turning) {
        return None; // a figure of eight, a spiral or a squiggle, not a simple loop
    }
    if let Some(e) = as_ellipse(&rs, min, max) {
        return Some(e);
    }
    as_polygon(&rs, length, diag)
}

fn as_line(rs: &[Pos2], length: f32, min_size: f32) -> Option<Snap> {
    let (a, b) = (*rs.first()?, *rs.last()?);
    let chord = (b - a).length();
    if chord < min_size || chord / length < LINE_STRAIGHTNESS {
        return None;
    }
    let dir = (b - a) / chord;
    let worst = rs.iter().map(|p| ((*p - a).x * dir.y - (*p - a).y * dir.x).abs()).fold(0.0_f32, f32::max);
    if worst > LINE_DEVIATION * chord {
        return None;
    }
    let angle = (b.y - a.y).atan2(b.x - a.x).to_degrees().abs();
    let tol = AXIS_SNAP_DEG;
    let (mut a, mut b) = (a, b);
    if angle < tol || angle > 180.0 - tol {
        let y = (a.y + b.y) / 2.0;
        (a.y, b.y) = (y, y);
    } else if (angle - 90.0).abs() < tol {
        let x = (a.x + b.x) / 2.0;
        (a.x, b.x) = (x, x);
    }
    Some(Snap::Line(a, b))
}

fn as_ellipse(rs: &[Pos2], min: Pos2, max: Pos2) -> Option<Snap> {
    let (w, h) = (max.x - min.x, max.y - min.y);
    if w.min(h) < 0.15 * w.max(h) {
        return None;
    }
    let (cx, cy) = ((min.x + max.x) / 2.0, (min.y + max.y) / 2.0);
    let (a, b) = (w / 2.0, h / 2.0);
    let mut sum = 0.0_f32;
    let mut worst = 0.0_f32;
    for p in rs {
        let r = (((p.x - cx) / a).powi(2) + ((p.y - cy) / b).powi(2)).sqrt();
        let d = (r - 1.0).abs();
        sum += d;
        worst = worst.max(d);
    }
    if sum / rs.len() as f32 > 0.07 || worst > 0.2 {
        return None;
    }
    if (w - h).abs() / w.max(h) < CIRCLE_TOLERANCE {
        let half = (w + h) / 4.0;
        return Some(Snap::Ellipse { from: pos2(cx - half, cy - half), to: pos2(cx + half, cy + half) });
    }
    Some(Snap::Ellipse { from: min, to: max })
}

fn as_polygon(rs: &[Pos2], length: f32, diag: f32) -> Option<Snap> {
    let mut corners = find_corners(rs, CORNER_TOLERANCE * diag)?;
    // A stroke started mid-edge leaves a straight "corner"; drop the flattest until none remain.
    while corners.len() > 3 {
        let (i, bend) = flattest(&corners)?;
        if bend >= STRAIGHT_BEND_DEG.to_radians() {
            break;
        }
        corners.remove(i);
    }
    let n = corners.len();
    if !(3..=4).contains(&n) {
        return None;
    }
    let bends: Vec<f32> = (0..n).map(|i| signed_bend(corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n])).collect();
    let sign = bends.iter().sum::<f32>().signum();
    // Every corner turns the same way and none is nearly straight.
    if bends.iter().any(|b| b * sign < STRAIGHT_BEND_DEG.to_radians()) {
        return None;
    }
    let sides: Vec<f32> = (0..n).map(|i| (corners[(i + 1) % n] - corners[i]).length()).collect();
    let perimeter: f32 = sides.iter().sum();
    if sides.iter().any(|s| *s < 0.12 * perimeter) || perimeter > 1.3 * length {
        return None;
    }
    // The outline must hug the polygon, not merely pass near its corners.
    let hug = rs.iter().map(|p| dist_to_polygon(*p, &corners)).sum::<f32>() / rs.len() as f32;
    if hug > 0.04 * diag {
        return None;
    }
    if n == 3 {
        return Some(Snap::Polygon(corners));
    }
    let right = |b: f32| (b.abs().to_degrees() - 90.0).abs() <= 25.0;
    let parallel = |x: f32, y: f32| x.min(y) / x.max(y) >= 0.7;
    if !bends.iter().all(|b| right(*b)) || !parallel(sides[0], sides[2]) || !parallel(sides[1], sides[3]) {
        return None;
    }
    let near_axis = |p: Pos2, q: Pos2| {
        let a = (q.y - p.y).atan2(q.x - p.x).to_degrees().rem_euclid(90.0);
        a.min(90.0 - a) <= RECT_AXIS_DEG
    };
    if (0..4).all(|i| near_axis(corners[i], corners[(i + 1) % 4])) {
        let (lo, hi) = bounds(&corners);
        return Some(Snap::Rect { from: lo, to: hi });
    }
    Some(Snap::Polygon(corners))
}

/// Corner points of a closed, resampled outline (Douglas-Peucker from the start and the
/// point farthest from it), in drawing order.
fn find_corners(rs: &[Pos2], eps: f32) -> Option<Vec<Pos2>> {
    let start = *rs.first()?;
    let far = rs.iter().enumerate().max_by(|a, b| (*a.1 - start).length().total_cmp(&(*b.1 - start).length()))?.0;
    let mut ring: Vec<Pos2> = rs.to_vec();
    ring.push(start);
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[far] = true;
    *keep.last_mut()? = true;
    simplify(&ring, 0, far, eps, &mut keep);
    simplify(&ring, far, ring.len() - 1, eps, &mut keep);
    let last = ring.len() - 1;
    Some(ring.iter().enumerate().filter(|(i, _)| keep[*i] && *i != last).map(|(_, p)| *p).collect())
}

fn simplify(pts: &[Pos2], lo: usize, hi: usize, eps: f32, keep: &mut [bool]) {
    if hi <= lo + 1 {
        return;
    }
    let (a, b) = (pts[lo], pts[hi]);
    let mut worst = (0.0_f32, lo);
    for (i, p) in pts.iter().enumerate().take(hi).skip(lo + 1) {
        let d = dist_to_segment(*p, a, b);
        if d > worst.0 {
            worst = (d, i);
        }
    }
    if worst.0 > eps {
        keep[worst.1] = true;
        simplify(pts, lo, worst.1, eps, keep);
        simplify(pts, worst.1, hi, eps, keep);
    }
}

/// The corner that bends least, and by how much (radians, unsigned).
fn flattest(corners: &[Pos2]) -> Option<(usize, f32)> {
    let n = corners.len();
    (0..n).map(|i| (i, signed_bend(corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]).abs())).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// How far the path turns at `b` going a -> b -> c (radians, signed).
fn signed_bend(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    let (u, v) = (b - a, c - b);
    wrap(v.y.atan2(v.x) - u.y.atan2(u.x))
}

/// Net turning along an open polyline, in radians (positive and negative turns cancel, so
/// hand wobble does not count).
fn total_turning(rs: &[Pos2]) -> f32 {
    let headings: Vec<f32> = rs.windows(2).map(|w| (w[1] - w[0]).y.atan2((w[1] - w[0]).x)).collect();
    headings.windows(2).map(|h| wrap(h[1] - h[0])).sum::<f32>().abs()
}

fn wrap(a: f32) -> f32 {
    let tau = std::f32::consts::TAU;
    (a + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 <= f32::EPSILON {
        return (p - a).length();
    }
    let t = (((p - a).x * ab.x + (p - a).y * ab.y) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn dist_to_polygon(p: Pos2, corners: &[Pos2]) -> f32 {
    let n = corners.len();
    (0..n).map(|i| dist_to_segment(p, corners[i], corners[(i + 1) % n])).fold(f32::INFINITY, f32::min)
}

/// Drop points that barely moved (a held pen repeats the same point) and non-finite ones.
fn dedupe(points: &[Pos2]) -> Vec<Pos2> {
    let mut out: Vec<Pos2> = Vec::with_capacity(points.len());
    for p in points.iter().filter(|p| p.x.is_finite() && p.y.is_finite()) {
        if out.last().is_none_or(|q| (*p - *q).length() >= 0.5) {
            out.push(*p);
        }
    }
    out
}

fn path_length(pts: &[Pos2]) -> f32 {
    pts.windows(2).map(|w| (w[1] - w[0]).length()).sum()
}

fn bounds(pts: &[Pos2]) -> (Pos2, Pos2) {
    let mut min = pos2(f32::INFINITY, f32::INFINITY);
    let mut max = pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for p in pts {
        min = pos2(min.x.min(p.x), min.y.min(p.y));
        max = pos2(max.x.max(p.x), max.y.max(p.y));
    }
    (min, max)
}

/// `n` points evenly spaced along the path, including both ends.
fn resample(pts: &[Pos2], length: f32, n: usize) -> Vec<Pos2> {
    let step = length / (n - 1) as f32;
    let mut out = Vec::with_capacity(n);
    let mut seg = 0;
    let mut travelled = 0.0_f32; // path length before the start of `seg`
    for k in 0..n {
        let target = step * k as f32;
        while seg + 2 < pts.len() && travelled + (pts[seg + 1] - pts[seg]).length() < target {
            travelled += (pts[seg + 1] - pts[seg]).length();
            seg += 1;
        }
        let (a, b) = (pts[seg], pts[(seg + 1).min(pts.len() - 1)]);
        let l = (b - a).length();
        let t = if l > f32::EPSILON { ((target - travelled) / l).clamp(0.0, 1.0) } else { 0.0 };
        out.push(a + (b - a) * t);
    }
    out
}
