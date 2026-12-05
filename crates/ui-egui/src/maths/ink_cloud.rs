//! A written character as a cloud of points, and how far apart two of them are. In the family of
//! the $P and $Q recognisers: stroke order and direction make no difference. Each point also
//! carries the line it lies on (as a doubled angle, so either direction gives the same value).
//! Characters are not rotated to match: 6 and 9, or + and ×, must stay different.

use egui::{Pos2, Rect, Vec2, vec2};

use super::ink_profile::{path_length, point_at};

/// About how many points describe one character.
const POINTS: f32 = 40.0;
/// Characters smaller than this fraction of the line's height are not blown up to full size, so
/// a dot stays a dot however it wobbles.
const SIZE_FLOOR: f32 = 0.3;
/// A stroke smaller than this fraction of the height of the writing is a dot.
const DOT_SIZE: f32 = 0.16;
/// Ink further than this (as a share of the character's size) from any ink of the other is stray,
/// and counts this heavily.
const STRAY_LIMIT: f32 = 0.16;
const STRAY_WEIGHT: f32 = 1.0;
/// How much a point's line direction counts against its position.
const ANGLE_WEIGHT: f32 = 0.06;
/// Softens the aspect ratio of very thin characters.
const ASPECT_SOFTEN: f32 = 0.15;

#[derive(Clone, Copy, Debug)]
struct CloudPoint {
    at: Vec2,
    line: Vec2,
}

#[derive(Clone, Debug)]
pub(crate) struct Cloud {
    points: Vec<CloudPoint>,
    /// Log of width over height.
    aspect: f32,
    /// Path length over the size used to normalise.
    length: f32,
    strokes: usize,
    /// How many of the strokes are mere dots.
    dots: usize,
}

pub(crate) fn bounds_of<'a>(strokes: impl Iterator<Item = &'a Pos2>) -> Rect {
    strokes.fold(Rect::NOTHING, |mut r, p| {
        r.extend_with(*p);
        r
    })
}

impl Cloud {
    /// `reference` is the height of the writing around the character, in the strokes' own units.
    /// Strokes must be finite; `None` if there are no points at all.
    pub(crate) fn new(strokes: &[&[Pos2]], reference: f32) -> Option<Cloud> {
        let bounds = bounds_of(strokes.iter().flat_map(|s| s.iter()));
        if !bounds.is_finite() || !reference.is_finite() || reference <= 0.0 {
            return None;
        }
        let size = bounds.width().max(bounds.height()).max(reference * SIZE_FLOOR);
        let total: f32 = strokes.iter().map(|s| path_length(s)).sum();
        let spacing = (total / POINTS).max(size / POINTS);
        let mut points = Vec::new();
        for stroke in strokes {
            add_points(&mut points, stroke, spacing);
        }
        if points.is_empty() {
            return None;
        }
        let centre = points.iter().fold(Vec2::ZERO, |sum, p| sum + p.at) / points.len() as f32;
        for p in &mut points {
            p.at = (p.at - centre) / size;
        }
        let aspect = ((bounds.width() / reference + ASPECT_SOFTEN) / (bounds.height() / reference + ASPECT_SOFTEN)).ln();
        let dots = strokes.iter().filter(|s| bounds_of(s.iter()).size().max_elem() < DOT_SIZE * reference).count();
        Some(Cloud { points, aspect, length: total / size, strokes: strokes.len(), dots })
    }

    /// The cheap part of the difference: shape of the box, amount of ink and number of strokes.
    pub(crate) fn outline_cost(&self, other: &Cloud) -> f32 {
        let aspect = 0.05 * (self.aspect - other.aspect).abs();
        let length = 0.06 * (((self.length + 0.5) / (other.length + 0.5)).ln().abs() - 0.15).max(0.0);
        let strokes = 0.015 * self.strokes.abs_diff(other.strokes).min(3) as f32;
        // A dot is hardly any points, but "3." is not "3".
        let dots = 0.05 * self.dots.abs_diff(other.dots).min(2) as f32;
        aspect + length + strokes + dots
    }

    /// The difference in shape, 0 for identical clouds.
    pub(crate) fn shape_cost(&self, other: &Cloud) -> f32 {
        let (a_mean, a_worst, a_apart) = one_way(&self.points, &other.points);
        let (b_mean, b_worst, b_apart) = one_way(&other.points, &self.points);
        // A whole part with no counterpart (the waist of an 8 against a 0) is another symbol.
        let stray = (a_apart.max(b_apart) - STRAY_LIMIT).max(0.0);
        // The worst point catches a missing or extra part that an average would hide.
        0.5 * (a_mean + b_mean) + 0.2 * a_worst.max(b_worst) + STRAY_WEIGHT * stray
    }
}

/// Evenly spaced points along one stroke, taken at the middle of each step so that drawing the
/// stroke backwards gives the same points.
fn add_points(out: &mut Vec<CloudPoint>, stroke: &[Pos2], spacing: f32) {
    let Some(first) = stroke.first() else { return };
    let length = path_length(stroke);
    if length <= spacing * 0.5 {
        let at = bounds_of(stroke.iter()).center();
        let at = if at.is_finite() { at } else { *first };
        out.push(CloudPoint { at: at.to_vec2(), line: Vec2::ZERO });
        return;
    }
    let count = ((length / spacing).round() as usize).clamp(1, 256);
    let step = length / count as f32;
    for i in 0..count {
        let d = (i as f32 + 0.5) * step;
        let along = point_at(stroke, (d + step).min(length)) - point_at(stroke, (d - step).max(0.0));
        let line = if along.length_sq() > 0.0 {
            let u = along.normalized();
            vec2(u.x * u.x - u.y * u.y, 2.0 * u.x * u.y)
        } else {
            Vec2::ZERO
        };
        out.push(CloudPoint { at: point_at(stroke, d).to_vec2(), line });
    }
}

/// Mean and largest difference from each point of `from` to its nearest point of `to`, and the
/// largest distance in position alone.
fn one_way(from: &[CloudPoint], to: &[CloudPoint]) -> (f32, f32, f32) {
    let mut sum = 0.0;
    let mut worst = 0.0_f32;
    let mut apart = 0.0_f32;
    for p in from {
        let mut best = f32::INFINITY;
        let mut nearest = f32::INFINITY;
        for q in to {
            let position = (p.at - q.at).length_sq();
            nearest = nearest.min(position);
            best = best.min(position + ANGLE_WEIGHT * ANGLE_WEIGHT * (p.line - q.line).length_sq());
        }
        let d = best.sqrt();
        sum += d;
        worst = worst.max(d);
        apart = apart.max(nearest.sqrt());
    }
    (sum / from.len().max(1) as f32, worst, apart)
}
