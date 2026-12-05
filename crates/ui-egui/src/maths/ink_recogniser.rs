//! "Tidy writing": turn handwriting into typed text using the teacher's own [`Profile`].
//!
//! The rule is *when unsure, leave the ink*. A run of writing is converted only if every
//! character in it is recognised with confidence. Powers, fractions, roots and anything else
//! raised or stacked stays as it was written.
//!
//! Pure geometry (no clocks, files or platform calls), so it runs the same on the Mac and the web.

use std::collections::BTreeMap;

use egui::{Pos2, Rect};

use super::ink_cloud::{Cloud, bounds_of};
use super::ink_layout::{self as layout, MIN_HEIGHT, Piece};
use super::ink_profile::{Profile, clean_stroke};

/// Every character needs at least this confidence for its run to be converted.
pub const CONFIDENCE_FLOOR: f32 = 0.5;
/// More strokes than this at once are left alone.
pub const MAX_INK_STROKES: usize = 800;
/// A match this close is as good as it gets; one this far is no match.
const GOOD_COST: f32 = 0.08;
const BAD_COST: f32 = 0.19;
/// The runner-up must be this much worse (as a fraction of its cost) for full confidence.
const FULL_SEPARATION: f32 = 0.2;
/// Cost per cap height that a character's top or bottom is out of place, beyond the slack.
const PLACE_WEIGHT: f32 = 0.14;
const PLACE_SLACK: f32 = 0.08;
/// Added to a reading that does not suit its neighbours.
const CONTEXT_PENALTY: f32 = 0.05;
/// A very slight preference for small letters when nothing else decides.
const CAPITAL_BIAS: f32 = 0.001;
/// Readings of a run's size this close in cost per character are both believable.
const RIVAL_MARGIN: f32 = 0.006;
/// Shapes with a larger outline difference are not compared point by point.
const OUTLINE_LIMIT: f32 = 0.14;
/// Symbols and samples of each kept as candidates for a character.
const KEEP_SYMBOLS: usize = 12;
const KEEP_SAMPLES: usize = 3;
/// A space is a gap wider than this fraction of the cap height.
const SPACE_GAP: f32 = 0.45;
/// A letter or digit whose foot is this far (in cap heights) off the line is raised or lowered.
const OFF_LINE: f32 = 0.28;
/// Alone, these are far more likely a ring, a cross, a line or an arrow head than writing.
const DRAWN_ALONE: &str = "0oO1lI|xX×+-()<>cC.,=÷";
/// A character on its own, with nothing to compare it with, needs to be surer than this.
const LONE_FLOOR: f32 = 0.75;
/// The letter x and the times sign are told apart by where they sit: the foot must be this
/// share of the way from the other's usual place.
const TIMES_CLEARANCE: f32 = 0.6;
/// A full-height character may be this much smaller or larger than the rest of its line suggests.
const SIZE_RANGE: (f32, f32) = (0.68, 1.45);
/// Two neighbouring letters or digits whose feet differ by more than this (in cap heights of the
/// larger) are not on one line.
const STEP: f32 = 0.35;
/// A smaller difference is enough when one of the two is also this much smaller than the other,
/// which is what a power or subscript looks like.
const SCRIPT_STEP: f32 = 0.15;
const SCRIPT_SIZE: f32 = 0.85;
/// Characters longer than this in one run are left alone.
const MAX_RUN: usize = 80;

/// A run of writing that can be replaced by text.
#[derive(Clone, Debug, PartialEq)]
pub struct Tidied {
    pub text: String,
    /// The box round the ink being replaced.
    pub bbox: Rect,
    /// The `y` the writing sits on.
    pub baseline: f32,
    /// The height of a capital letter or digit in this run.
    pub height: f32,
    /// The least confident character, from [`CONFIDENCE_FLOOR`] to 1.
    pub confidence: f32,
    /// Positions in the caller's list of the strokes the text replaces, in rising order.
    pub stroke_indices: Vec<usize>,
}

/// The outcome of [`tidy`]. Every input stroke is in exactly one of the two lists.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tidy {
    /// Converted runs, top to bottom.
    pub lines: Vec<Tidied>,
    /// Strokes to leave as written, in rising order.
    pub left_as_ink: Vec<usize>,
}

struct Template {
    symbol: char,
    cloud: Cloud,
    /// Top and bottom against the baseline, in cap heights.
    top: f32,
    bottom: f32,
    strokes: usize,
}

fn template(symbol: char, strokes: &[Vec<Pos2>]) -> Option<Template> {
    let bounds = bounds_of(strokes.iter().flatten());
    let views: Vec<&[Pos2]> = strokes.iter().map(Vec::as_slice).collect();
    let cloud = Cloud::new(&views, 1.0)?;
    Some(Template { symbol, cloud, top: bounds.min.y, bottom: bounds.max.y, strokes: strokes.len() })
}

fn templates(profile: &Profile) -> Vec<Template> {
    profile.symbols().flat_map(|(c, list)| list.iter().filter_map(move |s| template(c, &s.strokes()))).collect()
}

#[derive(Clone, Copy, Debug)]
struct Candidate {
    symbol: char,
    /// Difference in shape and outline.
    cost: f32,
    top: f32,
    bottom: f32,
    /// Extra cost from context.
    penalty: f32,
    /// The most strokes any sample of the symbol was written in.
    most_strokes: usize,
}

struct Glyph {
    rect: Rect,
    strokes: usize,
    /// One straight stroke and nothing else.
    plain_line: bool,
    candidates: Vec<Candidate>,
}

/// The best few samples of the best few symbols, cheapest first.
fn candidates(cloud: &Cloud, templates: &[Template]) -> Vec<Candidate> {
    let mut by_symbol: BTreeMap<char, Vec<Candidate>> = BTreeMap::new();
    for t in templates {
        let outline = cloud.outline_cost(&t.cloud);
        if outline > OUTLINE_LIMIT {
            continue;
        }
        let cost = outline + cloud.shape_cost(&t.cloud);
        let list = by_symbol.entry(t.symbol).or_default();
        list.push(Candidate { symbol: t.symbol, cost, top: t.top, bottom: t.bottom, penalty: 0.0, most_strokes: 0 });
        list.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        list.truncate(KEEP_SAMPLES);
    }
    let mut groups: Vec<Vec<Candidate>> = by_symbol.into_values().collect();
    let first = |g: &Vec<Candidate>| g.first().map_or(f32::INFINITY, |c| c.cost);
    groups.sort_by(|a, b| first(a).total_cmp(&first(b)));
    groups.truncate(KEEP_SYMBOLS);
    let mut out: Vec<Candidate> = groups.into_iter().flatten().collect();
    out.sort_by(|a, b| a.cost.total_cmp(&b.cost));
    for c in &mut out {
        c.most_strokes = templates.iter().filter(|t| t.symbol == c.symbol).map(|t| t.strokes).max().unwrap_or(0);
    }
    out
}

fn glyph(pieces: &[Piece], group: &[usize], templates: &[Template], height: f32) -> Glyph {
    let strokes: Vec<&[Pos2]> = group.iter().filter_map(|&i| pieces.get(i)).map(|p| p.points.as_slice()).collect();
    let plain_line = group.len() == 1 && group.iter().filter_map(|&i| pieces.get(i)).all(|p| p.straightness > 0.93);
    let found = Cloud::new(&strokes, height).map(|c| candidates(&c, templates)).unwrap_or_default();
    Glyph { rect: layout::rect_of(pieces, group), strokes: group.len(), plain_line, candidates: found }
}

/// Digits and letters that are often written alike.
fn is_lookalike(c: char) -> bool {
    "0oO1lI5sS2zZ".contains(c)
}

/// Letters that say a word is made of letters: not the lookalikes, nor x, which sits among digits.
fn marks_letters(c: char) -> bool {
    c.is_alphabetic() && !is_lookalike(c) && !matches!(c, 'x' | 'X' | '×')
}

fn marks_digits(c: char) -> bool {
    c.is_ascii_digit() && !is_lookalike(c)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Digits,
    Letters,
}

fn kind_of(symbols: &[char]) -> Option<Kind> {
    let digits = symbols.iter().any(|&c| marks_digits(c));
    let letters = symbols.iter().any(|&c| marks_letters(c));
    match (digits, letters) {
        (true, false) => Some(Kind::Digits),
        (false, true) => Some(Kind::Letters),
        _ => None,
    }
}

/// Where each word starts and ends, splitting at gaps wide for writing `height` tall.
fn words(glyphs: &[Glyph], height: f32) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut right = f32::NEG_INFINITY;
    for (i, g) in glyphs.iter().enumerate() {
        if i > start && g.rect.min.x - right > SPACE_GAP * height {
            out.push((start, i));
            start = i;
        }
        right = right.max(g.rect.max.x);
    }
    if start < glyphs.len() {
        out.push((start, glyphs.len()));
    }
    out
}

/// Penalise readings that do not suit the characters around them.
fn apply_context(glyphs: &mut [Glyph], height: f32) {
    let first: Vec<char> = glyphs.iter().map(|g| g.candidates.first().map_or(' ', |c| c.symbol)).collect();
    let line = kind_of(&first);
    let count = glyphs.len();
    for (start, end) in words(glyphs, height) {
        let word = first.get(start..end).unwrap_or_default();
        let digits = word.iter().any(|&c| marks_digits(c));
        let letters = word.iter().any(|&c| marks_letters(c));
        let kind = if digits || letters { kind_of(word) } else { line };
        for i in start..end {
            let after_small = i > start && first.get(i - 1).is_some_and(|c| c.is_lowercase());
            let at_end = i == 0 || i + 1 == count;
            let Some(g) = glyphs.get_mut(i) else { continue };
            for c in &mut g.candidates {
                c.penalty = penalty(c.symbol, kind, after_small, at_end);
            }
        }
    }
}

fn penalty(symbol: char, kind: Option<Kind>, after_small: bool, at_end: bool) -> f32 {
    let wrong_kind = is_lookalike(symbol)
        && match kind {
            Some(Kind::Digits) => !symbol.is_ascii_digit(),
            Some(Kind::Letters) => symbol.is_ascii_digit(),
            None => false,
        };
    let mut out = 0.0;
    if wrong_kind {
        out += CONTEXT_PENALTY;
    }
    if after_small && symbol.is_uppercase() {
        out += 0.6 * CONTEXT_PENALTY;
    }
    // A times sign needs something on both sides.
    if at_end && symbol == '×' {
        out += 0.8 * CONTEXT_PENALTY;
    }
    out
}

/// A guess at a run's size: cap height and baseline.
#[derive(Clone, Copy, Debug)]
struct Frame {
    height: f32,
    baseline: f32,
}

fn place_cost(rect: Rect, c: &Candidate, f: Frame) -> f32 {
    let top = (rect.min.y - f.baseline) / f.height;
    let bottom = (rect.max.y - f.baseline) / f.height;
    PLACE_WEIGHT * (((top - c.top).abs() - PLACE_SLACK).max(0.0) + ((bottom - c.bottom).abs() - PLACE_SLACK).max(0.0))
}

fn full_cost(rect: Rect, c: &Candidate, f: Frame) -> f32 {
    let bias = if c.symbol.is_uppercase() { CAPITAL_BIAS } else { 0.0 };
    c.cost + c.penalty + bias + place_cost(rect, c, f)
}

fn best_in(g: &Glyph, f: Frame) -> Option<(&Candidate, f32)> {
    g.candidates.iter().map(|c| (c, full_cost(g.rect, c, f))).min_by(|a, b| a.1.total_cmp(&b.1))
}

struct Reading {
    frame: Frame,
    total: f32,
    symbols: Vec<char>,
}

fn read_with(glyphs: &[Glyph], frame: Frame) -> Reading {
    let mut total = 0.0;
    let symbols = glyphs
        .iter()
        .map(|g| {
            let (symbol, cost) = best_in(g, frame).map_or((' ', BAD_COST), |(c, cost)| (c.symbol, cost));
            total += cost.min(2.0 * BAD_COST);
            symbol
        })
        .collect();
    Reading { frame, total, symbols }
}

/// Every size of writing suggested by reading one character as one of its likely symbols.
fn readings(glyphs: &[Glyph], ink_scale: f32) -> Vec<Reading> {
    let mut out = Vec::new();
    for g in glyphs {
        let limit = g.candidates.first().map_or(0.0, |c| c.cost + 0.04);
        for c in g.candidates.iter().filter(|c| c.cost <= limit).take(6) {
            let tall = c.bottom - c.top;
            // Flat marks (- = .) say nothing about size.
            if tall < 0.3 {
                continue;
            }
            let height = g.rect.height() / tall;
            if height < 0.5 * MIN_HEIGHT * ink_scale {
                continue;
            }
            out.push(read_with(glyphs, Frame { height, baseline: g.rect.max.y - c.bottom * height }));
        }
    }
    out
}

fn confidence_of(g: &Glyph, frame: Frame) -> f32 {
    let Some((best, cost)) = best_in(g, frame) else { return 0.0 };
    let fit = ((BAD_COST - (cost - best.penalty)) / (BAD_COST - GOOD_COST)).clamp(0.0, 1.0);
    let other = g.candidates.iter().filter(|c| c.symbol != best.symbol).map(|c| full_cost(g.rect, c, frame)).fold(BAD_COST, f32::min);
    let separation = ((other - cost) / other.max(1.0e-6) / FULL_SEPARATION).clamp(0.0, 1.0);
    fit.min(separation)
}

/// Whether a believable different size of writing would read character `i` differently.
fn disputed(chosen: &Reading, all: &[Reading], i: usize, in_word: bool) -> bool {
    let limit = chosen.total + RIVAL_MARGIN * chosen.symbols.len() as f32;
    let Some(&mine) = chosen.symbols.get(i) else { return true };
    all.iter().filter(|r| r.total <= limit).filter_map(|r| r.symbols.get(i)).any(|&theirs| {
        // In a word, "cos" is not held back because it could be a smaller "COS".
        let only_case = in_word && mine.is_lowercase() && mine.to_uppercase().eq(std::iter::once(theirs));
        theirs != mine && !only_case
    })
}

/// Whether a character is raised, lowered, or much too small or large for its line, as powers
/// and subscripts are.
fn out_of_place(g: &Glyph, frame: Frame) -> bool {
    let Some((best, _)) = best_in(g, frame) else { return true };
    let foot = (g.rect.max.y - frame.baseline) / frame.height;
    let shape_says_text = g.candidates.first().is_some_and(|c| c.symbol.is_alphanumeric());
    let raised = shape_says_text && -foot > OFF_LINE + 0.05;
    let expected = best.bottom - best.top;
    let size = g.rect.height() / frame.height / expected.max(0.01);
    let wrong_size = expected >= 0.45 && !(SIZE_RANGE.0..=SIZE_RANGE.1).contains(&size);
    raised || wrong_size || (foot - best.bottom).abs() > OFF_LINE
}

/// Whether a character is written in more strokes than its symbol ever was in training. The extra
/// one is probably something else (a power touching a bracket, a correction), which typing the
/// symbol would silently throw away.
fn has_extra_ink(g: &Glyph, frame: Frame) -> bool {
    best_in(g, frame).is_none_or(|(c, _)| g.strokes > c.most_strokes)
}

/// Whether two neighbouring letters or digits (signs between them aside) step up or down as a
/// power or subscript does. They are compared with each other, not with the line's frame: a
/// frame fitted to a base and its power sits halfway between and finds nothing wrong with either.
fn has_script_step(glyphs: &[Glyph], frame: Frame) -> bool {
    // Each one's own idea of the cap height, and where it and its template put its foot.
    let sized: Vec<(f32, f32, f32)> = glyphs
        .iter()
        .filter_map(|g| best_in(g, frame).map(|(c, _)| (g.rect, c)))
        .filter(|(_, c)| c.symbol.is_alphanumeric() && c.bottom - c.top >= 0.3)
        .map(|(r, c)| (r.height() / (c.bottom - c.top), r.max.y, c.bottom))
        .collect();
    sized.windows(2).any(|w| {
        let [(a, a_foot, a_bottom), (b, b_foot, b_bottom)] = w else { return false };
        let cap = a.max(*b);
        let step = ((a_foot - a_bottom * cap) - (b_foot - b_bottom * cap)).abs() / cap;
        step > STEP || (step > SCRIPT_STEP && a.min(*b) < SCRIPT_SIZE * cap)
    })
}

fn median(mut values: Vec<f32>) -> Option<f32> {
    values.sort_by(f32::total_cmp);
    let n = values.len();
    Some((values.get(n.checked_sub(1)? / 2)? + values.get(n / 2)?) * 0.5)
}

/// The size and baseline the characters of a reading agree on, leaving out character `skip`
/// and any x or times sign.
fn settled_frame(glyphs: &[Glyph], frame: Frame, skip: Option<usize>) -> Option<Frame> {
    let picks: Vec<(Rect, &Candidate)> = glyphs
        .iter()
        .enumerate()
        .filter(|(i, _)| Some(*i) != skip)
        .filter_map(|(_, g)| best_in(g, frame).map(|(c, _)| (g.rect, c)))
        .filter(|(_, c)| c.bottom - c.top >= 0.3 && !matches!(c.symbol, 'x' | 'X' | '×'))
        .collect();
    let height = median(picks.iter().map(|(r, c)| r.height() / (c.bottom - c.top)).collect())?;
    let baseline = median(picks.iter().map(|(r, c)| r.max.y - c.bottom * height).collect())?;
    Some(Frame { height, baseline })
}

/// Whether character `i`, read as x or ×, could well be the other one: the rest of the line must
/// show clearly that it sits where this one does.
fn times_in_doubt(glyphs: &[Glyph], frame: Frame, i: usize) -> bool {
    let Some(g) = glyphs.get(i) else { return true };
    let Some((best, _)) = best_in(g, frame) else { return true };
    let twin = match best.symbol {
        'x' => '×',
        '×' => 'x',
        _ => return false,
    };
    // If the other was never trained, assume the usual difference.
    let apart = g.candidates.iter().find(|c| c.symbol == twin).map_or(OFF_LINE, |c| (c.bottom - best.bottom).abs());
    let Some(rest) = settled_frame(glyphs, frame, Some(i)) else { return true };
    let foot = (g.rect.max.y - rest.baseline) / rest.height;
    (foot - best.bottom).abs() > (1.0 - TIMES_CLEARANCE) * apart
}

/// A bracket without its partner is most likely a misread 1 or half-written maths.
fn brackets_balance(text: &str) -> bool {
    let depth = text.chars().try_fold(0_i32, |depth, c| match c {
        '(' => Some(depth + 1),
        ')' => (depth > 0).then(|| depth - 1),
        _ => Some(depth),
    });
    depth == Some(0)
}

/// Read one line of writing, or `None` to leave it as ink.
fn read_line(pieces: &[Piece], line: &[usize], templates: &[Template], ink_scale: f32) -> Option<Tidied> {
    let bounds = layout::rect_of(pieces, line);
    let height = bounds.height().max(MIN_HEIGHT * ink_scale);
    let groups = layout::characters(pieces, line, height);
    if groups.len() > MAX_RUN {
        return None;
    }
    let mut glyphs: Vec<Glyph> = Vec::with_capacity(groups.len());
    for group in &groups {
        let g = glyph(pieces, group, templates, height);
        // One character nothing like the profile settles it: skip the rest of the work.
        if g.candidates.first().is_none_or(|c| c.cost >= BAD_COST) {
            return None;
        }
        glyphs.push(g);
    }
    apply_context(&mut glyphs, height);
    let mut all = readings(&glyphs, ink_scale);
    // Also try the size most characters agree on, steadier than any one character's.
    let first = all.iter().min_by(|a, b| a.total.total_cmp(&b.total))?;
    if let Some(frame) = settled_frame(&glyphs, first.frame, None) {
        all.push(read_with(&glyphs, frame));
    }
    let chosen = all.iter().min_by(|a, b| a.total.total_cmp(&b.total))?;
    let frame = chosen.frame;
    if let ([only], [symbol]) = (glyphs.as_slice(), chosen.symbols.as_slice())
        && (only.plain_line || DRAWN_ALONE.contains(*symbol))
    {
        return None;
    }
    if has_script_step(&glyphs, frame) {
        return None;
    }
    let mut text = String::new();
    let mut confidence = 1.0_f32;
    for (start, end) in words(&glyphs, frame.height) {
        if !text.is_empty() {
            text.push(' ');
        }
        let in_word = chosen.symbols.get(start..end).is_some_and(|w| w.iter().filter(|c| c.is_alphabetic()).count() >= 2);
        for i in start..end {
            let g = glyphs.get(i)?;
            if has_extra_ink(g, frame) || out_of_place(g, frame) || disputed(chosen, &all, i, in_word) || times_in_doubt(&glyphs, frame, i) {
                return None;
            }
            confidence = confidence.min(confidence_of(g, frame));
            text.push(*chosen.symbols.get(i)?);
        }
    }
    let floor = if glyphs.len() == 1 { LONE_FLOOR } else { CONFIDENCE_FLOOR };
    if confidence < floor || !brackets_balance(&text) {
        return None;
    }
    let mut stroke_indices: Vec<usize> = line.iter().filter_map(|&i| pieces.get(i)).map(|p| p.index).collect();
    stroke_indices.sort_unstable();
    Some(Tidied { text, bbox: bounds, baseline: frame.baseline, height: frame.height, confidence, stroke_indices })
}

/// As the shape snapper: how much bigger the ink is than at the 810pt reference height.
fn clamp_scale(ink_scale: f32) -> f32 {
    if ink_scale.is_finite() { ink_scale.clamp(0.25, 6.0) } else { 1.0 }
}

/// Turn the writing in `strokes` into text where it can be done with confidence.
///
/// `strokes` are pen strokes (leave out highlighter) in any one coordinate space, `y` downwards.
/// `ink_scale` is Teacher Mode's ink scale for that space.
pub fn tidy(strokes: &[Vec<Pos2>], profile: &Profile, ink_scale: f32) -> Tidy {
    let ink_scale = clamp_scale(ink_scale);
    let mut result = Tidy::default();
    let templates = templates(profile);
    if !templates.is_empty() && strokes.len() <= MAX_INK_STROKES {
        let pieces: Vec<Piece> = strokes.iter().enumerate().filter_map(|(i, s)| Piece::new(i, &clean_stroke(s))).collect();
        result.lines = convert(&pieces, &templates, ink_scale);
    }
    let mut used = vec![false; strokes.len()];
    for &i in result.lines.iter().flat_map(|l| &l.stroke_indices) {
        if let Some(u) = used.get_mut(i) {
            *u = true;
        }
    }
    result.left_as_ink = used.iter().enumerate().filter(|(_, u)| !**u).map(|(i, _)| i).collect();
    result
}

fn convert(pieces: &[Piece], templates: &[Template], ink_scale: f32) -> Vec<Tidied> {
    let height = layout::writing_height(pieces, ink_scale);
    let stacked = layout::stacked_strokes(pieces, height);
    let lines = layout::lines(pieces, height);
    let boxes: Vec<Rect> = lines.iter().map(|l| layout::rect_of(pieces, l)).collect();
    // A small run raised or lowered beside another, and that other, both stay as ink.
    let scripted = |i: usize| {
        let Some(&mine) = boxes.get(i) else { return true };
        boxes.iter().enumerate().any(|(j, &other)| {
            j != i && ([(mine, other), (other, mine)].iter().any(|&(a, b)| layout::is_script_of(a, b) || layout::is_raised_within(a, b)))
        })
    };
    let mut out: Vec<Tidied> = lines
        .iter()
        .enumerate()
        .filter(|(i, line)| !scripted(*i) && !line.iter().filter_map(|&p| pieces.get(p)).any(|p| stacked.contains(&p.index)))
        .filter_map(|(_, line)| read_line(pieces, line, templates, ink_scale))
        .collect();
    out.sort_by(|a, b| a.baseline.total_cmp(&b.baseline).then(a.bbox.min.x.total_cmp(&b.bbox.min.x)));
    out
}

/// How often one trained symbol was taken for another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Confusion {
    pub written: char,
    pub read_as: char,
    pub count: usize,
}

/// How well a profile tells its own symbols apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accuracy {
    /// Samples tested (those of symbols with at least two).
    pub tested: usize,
    pub correct: usize,
    /// Most frequent first.
    pub confusions: Vec<Confusion>,
}

impl Accuracy {
    /// From 0 to 1; `None` if nothing could be tested.
    pub fn fraction(&self) -> Option<f32> {
        (self.tested > 0).then(|| self.correct as f32 / self.tested as f32)
    }
}

/// Pairs that the words around them or their size settle, so they are not worth reporting.
fn settled_by_context(a: char, b: char) -> bool {
    ["0oO", "1lI", "5sS", "2zZ"].iter().any(|set| set.contains(a) && set.contains(b) && a.is_ascii_digit() != b.is_ascii_digit())
}

/// The symbol nearest to sample `skip`, judged without it.
fn nearest(templates: &[Template], skip: usize) -> Option<char> {
    let mine = templates.get(skip)?;
    let mut best: Option<(f32, char)> = None;
    for (i, t) in templates.iter().enumerate() {
        if i == skip {
            continue;
        }
        let place = PLACE_WEIGHT * (((mine.top - t.top).abs() - PLACE_SLACK).max(0.0) + ((mine.bottom - t.bottom).abs() - PLACE_SLACK).max(0.0));
        let cheap = place + mine.cloud.outline_cost(&t.cloud);
        if best.is_some_and(|(cost, _)| cheap >= cost) {
            continue;
        }
        let cost = cheap + mine.cloud.shape_cost(&t.cloud);
        if best.is_none_or(|(c, _)| cost < c) {
            best = Some((cost, t.symbol));
        }
    }
    best.map(|(_, c)| c)
}

/// Test each sample against all the others, keeping the `top` commonest mix-ups. This compares
/// every pair of samples, so run it when training changes, not every frame.
pub fn leave_one_out(profile: &Profile, top: usize) -> Accuracy {
    let templates = templates(profile);
    let mut result = Accuracy::default();
    let mut mixed: BTreeMap<(char, char), usize> = BTreeMap::new();
    for (i, t) in templates.iter().enumerate() {
        if profile.samples(t.symbol).len() < 2 {
            continue;
        }
        let Some(read) = nearest(&templates, i) else { continue };
        result.tested += 1;
        if read == t.symbol || settled_by_context(t.symbol, read) {
            result.correct += 1;
        } else {
            *mixed.entry((t.symbol, read)).or_default() += 1;
        }
    }
    result.confusions = mixed.into_iter().map(|((written, read_as), count)| Confusion { written, read_as, count }).collect();
    result.confusions.sort_by_key(|c| std::cmp::Reverse(c.count));
    result.confusions.truncate(top);
    result
}
