//! Working out which strokes belong together: lines of writing, the characters in a line, and
//! writing that must be left alone (fractions, roots, rings round things, powers).
//!
//! Every distance here is a fraction of the height of the writing.

use egui::{Pos2, Rect};

use super::ink_cloud::bounds_of;
use super::ink_profile::{path_length, resample};

/// Strokes are thinned to at most this many points before comparing them.
const MAX_STROKE_POINTS: usize = 64;
/// The smallest writing height assumed, in points at ink scale 1.
pub(crate) const MIN_HEIGHT: f32 = 24.0;

/// One input stroke, cleaned up.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    /// Its place in the caller's list.
    pub index: usize,
    pub points: Vec<Pos2>,
    pub rect: Rect,
    /// Distance between the ends over distance travelled: 1 is a straight line.
    pub straightness: f32,
}

impl Piece {
    pub(crate) fn new(index: usize, clean: &[Pos2]) -> Option<Piece> {
        let length = path_length(clean);
        let points = resample(clean, length / MAX_STROKE_POINTS as f32, MAX_STROKE_POINTS);
        let rect = bounds_of(points.iter());
        let (first, last) = (points.first()?, points.last()?);
        let straightness = if length > 0.0 { first.distance(*last) / length } else { 1.0 };
        Some(Piece { index, rect, straightness, points })
    }

    fn is_dot(&self, h: f32) -> bool {
        self.rect.width().max(self.rect.height()) < 0.2 * h
    }

    /// Whether the two strokes come within `reach` of each other.
    fn touches(&self, other: &Piece, reach: f32) -> bool {
        if !self.rect.expand(reach).intersects(other.rect) {
            return false;
        }
        self.points.iter().any(|p| distance_to_path(*p, &other.points) <= reach)
            || other.points.iter().any(|p| distance_to_path(*p, &self.points) <= reach)
    }
}

fn distance_to_path(p: Pos2, path: &[Pos2]) -> f32 {
    let single = path.first().map_or(f32::INFINITY, |q| q.distance(p));
    path.windows(2)
        .filter_map(|w| match w {
            [a, b] => {
                let ab = *b - *a;
                let t = if ab.length_sq() > 0.0 { ((p - *a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
                Some(p.distance(*a + ab * t))
            }
            _ => None,
        })
        .fold(single, f32::min)
}

/// The space between two boxes across and down; negative when they overlap that way.
fn gaps(a: Rect, b: Rect) -> (f32, f32) {
    ((a.min.x - b.max.x).max(b.min.x - a.max.x), (a.min.y - b.max.y).max(b.min.y - a.max.y))
}

/// The usual height of the taller strokes, never below the floor for `ink_scale`.
pub(crate) fn writing_height(pieces: &[Piece], ink_scale: f32) -> f32 {
    let mut heights: Vec<f32> = pieces.iter().map(|p| p.rect.height()).collect();
    heights.sort_by(f32::total_cmp);
    let typical = heights.get(heights.len() * 3 / 4).copied().unwrap_or(0.0);
    typical.max(MIN_HEIGHT * ink_scale)
}

/// Group the numbers `0..count` so that any two for which `joined` holds share a group.
fn cluster(count: usize, joined: impl Fn(usize, usize) -> bool) -> Vec<Vec<usize>> {
    let mut group: Vec<usize> = (0..count).collect();
    for i in 0..count {
        for j in i + 1..count {
            let (a, b) = (group.get(i).copied(), group.get(j).copied());
            if a != b && joined(i, j) {
                for g in &mut group {
                    if Some(*g) == b {
                        *g = a.unwrap_or(*g);
                    }
                }
            }
        }
    }
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, g) in group.iter().enumerate() {
        if let Some(list) = out.get_mut(*g) {
            list.push(i);
        }
    }
    out.retain(|l| !l.is_empty());
    out
}

fn same_line(a: &Piece, b: &Piece, height: f32) -> bool {
    let h = a.rect.height().max(b.rect.height()).clamp(0.6 * height, 1.5 * height);
    let (across, down) = gaps(a.rect, b.rect);
    let low = a.rect.height().min(b.rect.height());
    let side_by_side = -down >= 0.35 * low.max(0.2 * h) && across < 1.9 * h;
    // Generous on purpose: a power must land in the same line so that the line is left alone.
    let diagonal = down < 0.08 * h && across < 0.7 * h && across > -0.3 * h;
    // Bars and dots: =, ÷, i, and the bar of a fraction.
    let mark = low < 0.3 * h && across < 0.2 * h && down < 0.6 * h;
    side_by_side || diagonal || mark
}

/// Lines (or separate runs) of writing, as lists of positions in `pieces`.
pub(crate) fn lines(pieces: &[Piece], height: f32) -> Vec<Vec<usize>> {
    cluster(pieces.len(), |i, j| pieces.get(i).zip(pieces.get(j)).is_some_and(|(a, b)| same_line(a, b, height)))
}

fn same_character(a: &Piece, b: &Piece, h: f32) -> bool {
    let (across, down) = gaps(a.rect, b.rect);
    if a.is_dot(h) || b.is_dot(h) {
        // Dots join what they sit above or below (i, j, ?, ÷), not what they sit beside.
        return !(a.is_dot(h) && b.is_dot(h)) && across < 0.15 * h && down > 0.06 * h && down < 0.6 * h;
    }
    // A power can brush the character it belongs to; keep them apart so that it shows as raised.
    let substantial = |p: &Piece| p.rect.height() > 0.2 * h && p.rect.width() > 0.05 * h;
    if substantial(a) && substantial(b) && (is_corner_script(a.rect, b.rect) || is_corner_script(b.rect, a.rect)) {
        return false;
    }
    let narrow = a.rect.width().min(b.rect.width());
    let stacked = -across >= 0.35 * narrow - 0.02 * h && down < 0.6 * h;
    stacked || a.touches(b, 0.06 * h)
}

/// The characters of one line, left to right, as lists of positions in `pieces`.
pub(crate) fn characters(pieces: &[Piece], line: &[usize], h: f32) -> Vec<Vec<usize>> {
    let get = |i: usize| line.get(i).and_then(|&p| pieces.get(p));
    let mut found: Vec<Vec<usize>> = cluster(line.len(), |i, j| get(i).zip(get(j)).is_some_and(|(a, b)| same_character(a, b, h)))
        .into_iter()
        .map(|group| group.into_iter().filter_map(|i| line.get(i).copied()).collect())
        .collect();
    let centre = |group: &Vec<usize>| rect_of(pieces, group).center().x;
    found.sort_by(|a, b| centre(a).total_cmp(&centre(b)));
    found
}

pub(crate) fn rect_of(pieces: &[Piece], group: &[usize]) -> Rect {
    group.iter().filter_map(|&i| pieces.get(i)).fold(Rect::NOTHING, |r, p| r.union(p.rect))
}

/// Whether `bar` is a flat stroke with writing both above and below it, as in a fraction.
fn is_fraction_bar(bar: &Piece, pieces: &[Piece], height: f32) -> Option<Vec<usize>> {
    let r = bar.rect;
    if r.width() < 0.35 * height || r.height() > (0.3 * r.width()).min(0.35 * height) {
        return None;
    }
    let near = |p: &&Piece| {
        let c = p.rect.center().x;
        p.rect.height() > 0.3 * height
            && c > r.min.x - 0.1 * height
            && c < r.max.x + 0.1 * height
            && gaps(r, p.rect).1 < 0.8 * height
            && !bar.touches(p, 0.03 * height)
    };
    let above: Vec<usize> = pieces.iter().filter(near).filter(|p| p.rect.center().y < r.min.y).map(|p| p.index).collect();
    let below: Vec<usize> = pieces.iter().filter(near).filter(|p| p.rect.center().y > r.max.y).map(|p| p.index).collect();
    (!above.is_empty() && !below.is_empty()).then(|| [vec![bar.index], above, below].concat())
}

/// Strokes lying inside the box of a bent stroke without touching it: under a root, in a ring.
fn wrapped(outer: &Piece, pieces: &[Piece], height: f32) -> Option<Vec<usize>> {
    if outer.straightness > 0.85 || outer.rect.width() < 0.5 * height {
        return None;
    }
    let inside: Vec<usize> = pieces
        .iter()
        .filter(|p| {
            p.index != outer.index
                && p.rect.height() > 0.25 * height
                && outer.rect.shrink(0.03 * height).contains(p.rect.center())
                && outer.rect.width() > 1.3 * p.rect.width()
                && !outer.touches(p, 0.03 * height)
        })
        .map(|p| p.index)
        .collect();
    (!inside.is_empty()).then(|| [vec![outer.index], inside].concat())
}

/// The caller's indices of strokes that are part of stacked or enclosed writing.
pub(crate) fn stacked_strokes(pieces: &[Piece], height: f32) -> Vec<usize> {
    pieces.iter().flat_map(|p| [is_fraction_bar(p, pieces, height), wrapped(p, pieces, height)]).flatten().flatten().collect()
}

/// One stroke poking out of the other's top or bottom right-hand corner.
fn is_corner_script(small: Rect, base: Rect) -> bool {
    small.height() < 0.75 * base.height()
        && small.center().x > base.max.x - 0.15 * base.width()
        && (small.center().y < base.min.y + 0.15 * base.height() || small.center().y > base.max.y - 0.15 * base.height())
}

/// Whether `small` hangs over the middle of `base` like a power written inside a line.
pub(crate) fn is_raised_within(small: Rect, base: Rect) -> bool {
    let h = base.height();
    small.height() < 0.8 * h
        && small.width() < (3.0 * h).min(0.5 * base.width())
        && small.center().x > base.min.x
        && small.center().x < base.max.x
        && small.max.y < base.center().y
        && gaps(small, base).1 < 0.45 * h
}

/// Whether `small` looks like a power or subscript of `base`: a smaller run just to its right,
/// well above or below its line.
pub(crate) fn is_script_of(small: Rect, base: Rect) -> bool {
    let h = base.height();
    let (across, down) = gaps(small, base);
    // A digit used as a power can be taller than a small letter such as x.
    small.height() < 1.45 * h
        && small.width() < 3.0 * h
        && across < 1.2 * h
        && down < 0.9 * h
        // At the right-hand end of the base, not another line of writing above or below it.
        && small.center().x > base.max.x - 0.3 * h
        // A line written underneath starts level with this one; a power starts well along it.
        && small.min.x > base.center().x
        && (small.max.y < base.center().y || small.min.y > base.center().y)
}
