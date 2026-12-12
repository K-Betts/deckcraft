//! Number lines and coordinate grids as slide objects (Insert ▸ Maths).
//!
//! Each is one ordinary group of lines, ellipses and text boxes, so it saves to PowerPoint like
//! anything else and opens there as shapes a teacher can click into. The settings it was drawn
//! from ride along in a shape tag (`p:custDataLst`, which PowerPoint keeps when it saves), so
//! DeckCraft can redraw it with new settings: run the same command with the group's `id`.
//!
//! - `insert.numberLine`: range, step, a label every n ticks, arrows, points and jumps.
//! - `insert.coordinateGrid`: x and y ranges, gridlines, axis labels, points and a line y = mx + c.
//! - `mathsDiagram.params`: what a selected number line or grid was drawn from (for its dialog).
//!
//! The layout is worked out first as plain [`Part`]s ([`number_line_parts`], [`grid_parts`]) so
//! the tick arithmetic can be tested without a slide.

use deckcraft_geom::Xfrm;
use deckcraft_model::style::{ColorRef, Fill, Line, LineEnd};
use deckcraft_model::text::{Align, Anchor, AutoFit, Paragraph, Run, RunProps, TextBody};
use deckcraft_model::{CustomPath, Geom, Shape, ShapeId, ShapeKind};
use serde_json::{Map, Value, json};

use super::{CommandSpec, bad, cmd, has_selection, has_slide, id_param, rect_param};
use crate::{Result, Session};

/// The shape tag holding a diagram's settings (JSON with a `kind`).
pub const DIAGRAM_TAG: &str = "deckcraft.mathsDiagram";
pub const NUMBER_LINE: &str = "numberLine";
pub const COORDINATE_GRID: &str = "coordinateGrid";
/// The most ticks a number line or gridlines one grid axis may have.
pub const MAX_TICKS: usize = 200;

const INK: &str = "#1F2937";
const GRID: &str = "#C7CCD4";
const POINT: &str = "#2F6FDB";
const JUMP: &str = "#E07A1F";
const PLOT: &str = "#D0453A";
/// Values closer than this count as equal (ticks, ranges).
const EPS: f64 = 1e-9;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "insert.numberLine",
            "Number Line…",
            ["Insert", "Maths"],
            None,
            "{min?: number (default -5), max?: number (default 5), step?: number > 0 (default 1), labelEvery?: 1.. (default 1), labels?: bool (default true), arrows?: both|right|none (default both), points?: [number | {at, label?}], jumps?: [{from, to, label?}], rect?: [x,y,w,h], id?: an existing number line to redraw (its other settings stay)} → {id}",
            has_slide,
            insert_number_line
        ),
        cmd!(
            "insert.coordinateGrid",
            "Coordinate Grid…",
            ["Insert", "Maths"],
            None,
            "{xMin?, xMax?, yMin?, yMax?: numbers (default -5 to 5), xStep?, yStep?: gridline spacing > 0 (default 1), labelEvery?: 1.. (default 1), gridlines?: bool (default true), axisLabels?: bool (default true), points?: [{x, y, label?}], line?: {m, c} for y = mx + c | null, lineLabel?: bool (default true), rect?: [x,y,w,h], id?: an existing grid to redraw (its other settings stay)} → {id}",
            has_slide,
            insert_grid
        ),
        cmd!(
            query "mathsDiagram.params",
            "Number Line or Grid Settings",
            [],
            None,
            "{id?: a number line or coordinate grid (default: the selection)} → {id, kind: numberLine|coordinateGrid, params}",
            has_selection,
            diagram_params_cmd
        ),
    ]
}

// ── settings ────────────────────────────────────────────────────────────────────────────────

/// Which ends of a number line carry an arrowhead.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrows {
    Both,
    Right,
    None,
}

impl Arrows {
    fn name(self) -> &'static str {
        match self {
            Arrows::Both => "both",
            Arrows::Right => "right",
            Arrows::None => "none",
        }
    }
}

/// A marked value (number line) with an optional letter or word above it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: f64,
    pub label: String,
}

/// A curved hop along a number line from one value to another.
#[derive(Clone, Debug, PartialEq)]
pub struct Jump {
    pub from: f64,
    pub to: f64,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NumberLine {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub label_every: usize,
    pub labels: bool,
    pub arrows: Arrows,
    pub points: Vec<Mark>,
    pub jumps: Vec<Jump>,
}

/// A plotted point on a grid.
#[derive(Clone, Debug, PartialEq)]
pub struct GridPoint {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
    pub x_step: f64,
    pub y_step: f64,
    pub label_every: usize,
    pub gridlines: bool,
    pub axis_labels: bool,
    pub points: Vec<GridPoint>,
    /// y = mx + c as (m, c).
    pub line: Option<(f64, f64)>,
    pub line_label: bool,
}

fn num(p: &Value, key: &str, default: f64, cmd: &str) -> Result<f64> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| bad(cmd, format!("`{key}` must be a number"))),
    }
}

fn flag(p: &Value, key: &str, default: bool) -> bool {
    p.get(key).and_then(Value::as_bool).unwrap_or(default)
}

fn every(p: &Value, cmd: &str) -> Result<usize> {
    match p.get("labelEvery") {
        None | Some(Value::Null) => Ok(1),
        Some(v) => v
            .as_f64()
            .filter(|n| n.fract() == 0.0 && (1.0..=MAX_TICKS as f64).contains(n))
            .map(|n| n as usize)
            .ok_or_else(|| bad(cmd, "`labelEvery` must be a whole number from 1")),
    }
}

fn text_of(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// How many steps of `step` fit from `lo` to `hi` (a hair under a whole number counts as whole).
fn steps_in(lo: f64, hi: f64, step: f64) -> usize {
    ((hi - lo) / step + 1e-7).floor().max(0.0) as usize
}

impl NumberLine {
    pub fn from_params(p: &Value) -> Result<Self> {
        const CMD: &str = "insert.numberLine";
        let (min, max, step) = (num(p, "min", -5.0, CMD)?, num(p, "max", 5.0, CMD)?, num(p, "step", 1.0, CMD)?);
        if max <= min {
            return Err(bad(CMD, "`max` must be more than `min`"));
        }
        if step <= 0.0 {
            return Err(bad(CMD, "`step` must be more than 0"));
        }
        let n = steps_in(min, max, step);
        if n == 0 {
            return Err(bad(CMD, "`step` is bigger than the whole line"));
        }
        if n > MAX_TICKS {
            return Err(bad(CMD, format!("that makes {} ticks; at most {MAX_TICKS} fit (use a bigger step)", n.saturating_add(1))));
        }
        let arrows = match p.get("arrows").and_then(Value::as_str).unwrap_or("both") {
            "both" => Arrows::Both,
            "right" => Arrows::Right,
            "none" => Arrows::None,
            other => return Err(bad(CMD, format!("`arrows` must be both, right or none, not `{other}`"))),
        };
        let inside = |v: f64, what: &str| -> Result<f64> {
            if v < min - EPS || v > max + EPS {
                Err(bad(CMD, format!("{what} {} is off the line ({} to {})", plain(v), plain(min), plain(max))))
            } else {
                Ok(v)
            }
        };
        let mut points = vec![];
        for v in p.get("points").and_then(Value::as_array).into_iter().flatten() {
            let (at, label) = match v {
                Value::Number(n) => (n.as_f64().unwrap_or(0.0), String::new()),
                o => (num(o, "at", f64::NAN, CMD)?, text_of(o.get("label"))),
            };
            if !at.is_finite() {
                return Err(bad(CMD, "each point needs `at`, a number"));
            }
            points.push(Mark { at: inside(at, "point")?, label });
        }
        let mut jumps = vec![];
        for j in p.get("jumps").and_then(Value::as_array).into_iter().flatten() {
            let (from, to) = (num(j, "from", f64::NAN, CMD)?, num(j, "to", f64::NAN, CMD)?);
            if !from.is_finite() || !to.is_finite() {
                return Err(bad(CMD, "each jump needs `from` and `to`, numbers"));
            }
            if (from - to).abs() < EPS {
                return Err(bad(CMD, "a jump must go somewhere (`from` and `to` are the same)"));
            }
            jumps.push(Jump { from: inside(from, "jump start")?, to: inside(to, "jump end")?, label: text_of(j.get("label")) });
        }
        Ok(NumberLine { min, max, step, label_every: every(p, CMD)?, labels: flag(p, "labels", true), arrows, points, jumps })
    }

    pub fn to_params(&self) -> Value {
        json!({
            "min": self.min, "max": self.max, "step": self.step, "labelEvery": self.label_every,
            "labels": self.labels, "arrows": self.arrows.name(),
            "points": self.points.iter().map(|m| json!({"at": m.at, "label": m.label})).collect::<Vec<_>>(),
            "jumps": self.jumps.iter().map(|j| json!({"from": j.from, "to": j.to, "label": j.label})).collect::<Vec<_>>(),
        })
    }

    /// The tick values, left to right: `min`, `min + step`, … up to `max` (computed from the tick
    /// number, not by adding, so 0.1 steps don't drift).
    pub fn ticks(&self) -> Vec<f64> {
        (0..=steps_in(self.min, self.max, self.step)).map(|i| clean(self.min + self.step * i as f64)).collect()
    }

    /// Whether tick `i` carries its number.
    pub fn labelled(&self, i: usize) -> bool {
        self.labels && on_every(self.min / self.step, i, self.label_every)
    }

    fn describe(&self) -> String {
        let dp = decimals(self.min).max(decimals(self.step));
        let mut s = format!("Number line from {} to {} in steps of {}", fmt(self.min, dp), fmt(self.max, dp), fmt(self.step, decimals(self.step)));
        if !self.points.is_empty() {
            let at: Vec<String> = self.points.iter().map(|m| fmt(m.at, decimals(m.at))).collect();
            s += &format!(", marked at {}", at.join(", "));
        }
        if !self.jumps.is_empty() {
            let hops: Vec<String> =
                self.jumps.iter().map(|j| format!("{} to {}", fmt(j.from, decimals(j.from)), fmt(j.to, decimals(j.to)))).collect();
            s += &format!(", jumps {}", hops.join(", "));
        }
        s + "."
    }
}

/// Whether tick `i` of a run starting at `first` steps from zero is one labelled every `every`.
/// When the run starts on a whole number of steps from zero, the labelled ticks are the multiples
/// of `every` steps (so -5 to 5 labelled every 2 shows -4, -2, 0, 2, 4); otherwise every
/// `every`th tick counting from the first.
fn on_every(first: f64, i: usize, every: usize) -> bool {
    let every = every.max(1);
    if (first - first.round()).abs() < 1e-6 && first.abs() < 1e12 {
        (first.round() as i64 + i as i64).rem_euclid(every as i64) == 0
    } else {
        i.is_multiple_of(every)
    }
}

impl Grid {
    pub fn from_params(p: &Value) -> Result<Self> {
        const CMD: &str = "insert.coordinateGrid";
        let g = |k: &str, d: f64| num(p, k, d, CMD);
        let (x_min, x_max, y_min, y_max) = (g("xMin", -5.0)?, g("xMax", 5.0)?, g("yMin", -5.0)?, g("yMax", 5.0)?);
        let (x_step, y_step) = (g("xStep", 1.0)?, g("yStep", 1.0)?);
        for (lo, hi, axis) in [(x_min, x_max, "x"), (y_min, y_max, "y")] {
            if hi <= lo {
                return Err(bad(CMD, format!("`{axis}Max` must be more than `{axis}Min`")));
            }
        }
        for (step, lo, hi, axis) in [(x_step, x_min, x_max, "x"), (y_step, y_min, y_max, "y")] {
            if step <= 0.0 {
                return Err(bad(CMD, format!("`{axis}Step` must be more than 0")));
            }
            let n = grid_values(lo, hi, step).len();
            if n == 0 {
                return Err(bad(CMD, format!("`{axis}Step` is bigger than the {axis} range")));
            }
            if n > MAX_TICKS {
                return Err(bad(CMD, format!("that makes {n} {axis} gridlines; at most {MAX_TICKS} fit (use a bigger step)")));
            }
        }
        let mut points = vec![];
        for v in p.get("points").and_then(Value::as_array).into_iter().flatten() {
            let (x, y, label) = match v {
                Value::Array(a) => {
                    (a.first().and_then(Value::as_f64).unwrap_or(f64::NAN), a.get(1).and_then(Value::as_f64).unwrap_or(f64::NAN), text_of(a.get(2)))
                }
                o => (num(o, "x", f64::NAN, CMD)?, num(o, "y", f64::NAN, CMD)?, text_of(o.get("label"))),
            };
            if !x.is_finite() || !y.is_finite() {
                return Err(bad(CMD, "each point needs `x` and `y`, numbers"));
            }
            if x < x_min - EPS || x > x_max + EPS || y < y_min - EPS || y > y_max + EPS {
                return Err(bad(CMD, format!("the point ({}, {}) is off the grid", plain(x), plain(y))));
            }
            points.push(GridPoint { x, y, label });
        }
        let line = match p.get("line") {
            None | Some(Value::Null) => None,
            Some(l) => Some((num(l, "m", 1.0, CMD)?, num(l, "c", 0.0, CMD)?)),
        };
        Ok(Grid {
            x_min,
            x_max,
            y_min,
            y_max,
            x_step,
            y_step,
            label_every: every(p, CMD)?,
            gridlines: flag(p, "gridlines", true),
            axis_labels: flag(p, "axisLabels", true),
            points,
            line,
            line_label: flag(p, "lineLabel", true),
        })
    }

    pub fn to_params(&self) -> Value {
        json!({
            "xMin": self.x_min, "xMax": self.x_max, "yMin": self.y_min, "yMax": self.y_max,
            "xStep": self.x_step, "yStep": self.y_step, "labelEvery": self.label_every,
            "gridlines": self.gridlines, "axisLabels": self.axis_labels,
            "points": self.points.iter().map(|q| json!({"x": q.x, "y": q.y, "label": q.label})).collect::<Vec<_>>(),
            "line": self.line.map(|(m, c)| json!({"m": m, "c": c})),
            "lineLabel": self.line_label,
        })
    }

    fn describe(&self) -> String {
        let (dx, dy) = (decimals(self.x_min).max(decimals(self.x_step)), decimals(self.y_min).max(decimals(self.y_step)));
        let mut s = format!(
            "Coordinate grid, x from {} to {}, y from {} to {}",
            fmt(self.x_min, dx),
            fmt(self.x_max, dx),
            fmt(self.y_min, dy),
            fmt(self.y_max, dy)
        );
        if !self.points.is_empty() {
            let pts: Vec<String> =
                self.points.iter().map(|q| format!("{}({}, {})", q.label, fmt(q.x, decimals(q.x)), fmt(q.y, decimals(q.y)))).collect();
            s += &format!(", points {}", pts.join(", "));
        }
        if let Some((m, c)) = self.line {
            s += &format!(", the line {}", line_equation(m, c));
        }
        s + "."
    }
}

/// The multiples of `step` from `lo` to `hi`, as clean decimals.
pub fn grid_values(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let first = (lo / step - 1e-7).ceil() as i64;
    let last = (hi / step + 1e-7).floor() as i64;
    if last < first || last.saturating_sub(first) > (MAX_TICKS as i64) * 4 {
        // Too many: the caller reports it (a count above the limit).
        return if last < first { vec![] } else { vec![0.0; MAX_TICKS + 1] };
    }
    (first..=last).map(|k| clean(k as f64 * step)).collect()
}

/// The part of y = mx + c inside the box, as its two ends, or `None` when it misses the box.
pub fn clip_line(m: f64, c: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> Option<([f64; 2], [f64; 2])> {
    let (mut a, mut b) = (x0, x1);
    if m.abs() < EPS {
        if c < y0 - EPS || c > y1 + EPS {
            return None;
        }
    } else {
        let (u, v) = ((y0 - c) / m, (y1 - c) / m);
        a = a.max(u.min(v));
        b = b.min(u.max(v));
        if a > b + EPS {
            return None;
        }
    }
    let y = |x: f64| (m * x + c).clamp(y0, y1);
    let (a, b) = (clean(a), clean(b));
    if (b - a).abs() < EPS {
        return None;
    }
    Some(([a, y(a)], [b, y(b)]))
}

/// `y = 2x + 1`, `y = −x`, `y = 0.5x − 3`, `y = 4`.
pub fn line_equation(m: f64, c: f64) -> String {
    let (m, c) = (clean(m), clean(c));
    let mut s = String::from("y = ");
    if m.abs() > EPS {
        s += &match m {
            _ if (m - 1.0).abs() < EPS => "x".to_string(),
            _ if (m + 1.0).abs() < EPS => "\u{2212}x".to_string(),
            _ => format!("{}x", fmt(m, decimals(m))),
        };
        if c.abs() > EPS {
            s += if c > 0.0 { " + " } else { " \u{2212} " };
            s += &fmt(c.abs(), decimals(c));
        }
    } else {
        s += &fmt(c, decimals(c));
    }
    s
}

/// Rounds away floating-point noise (0.30000000000000004 → 0.3).
fn clean(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

/// How many decimal places `v` needs (at most 6).
pub fn decimals(v: f64) -> usize {
    (0..=6)
        .find(|&d| {
            let s = 10f64.powi(d as i32) * v;
            (s - s.round()).abs() < 1e-6 * s.abs().max(1.0)
        })
        .unwrap_or(6)
}

/// `v` with up to `dp` decimals, trailing zeros dropped, and a true minus sign.
pub fn fmt(v: f64, dp: usize) -> String {
    let s = format!("{:.*}", dp, clean(v));
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    match s.strip_prefix('-') {
        Some("0") => "0".to_string(),
        Some(rest) => format!("\u{2212}{rest}"),
        None => s,
    }
}

/// A number for an error message (ASCII minus).
fn plain(v: f64) -> String {
    fmt(v, decimals(v)).replace('\u{2212}', "-")
}

// ── typed lists (the Number Line and Coordinate Grid dialogs) ──────────────────────────────

/// A number as a teacher types it: `-3`, `−3`, `2.5`, `1/4`, `-3/2`.
pub fn parse_number(text: &str) -> Option<f64> {
    let t = text.trim().replace(['\u{2212}', '\u{2013}'], "-").replace(' ', "");
    let v = match t.split_once('/') {
        Some((a, b)) => a.parse::<f64>().ok()? / b.parse::<f64>().ok().filter(|d| *d != 0.0)?,
        None => t.parse::<f64>().ok()?,
    };
    v.is_finite().then_some(v)
}

/// A number for a dialog field (ASCII minus, no float noise).
pub fn number_text(v: f64) -> String {
    plain(v)
}

/// The first word of `item` as a number and the rest as its label.
fn value_and_label(item: &str) -> Option<(f64, String)> {
    let item = item.trim();
    let (head, rest) = item.split_once(char::is_whitespace).unwrap_or((item, ""));
    Some((parse_number(head)?, rest.trim().to_string()))
}

/// `3, 7.5 B, -2 C`: points on a number line, each a value and an optional label.
pub fn parse_marks(text: &str) -> std::result::Result<Vec<Value>, String> {
    let mut out = vec![];
    for item in text.split([',', ';']).map(str::trim).filter(|i| !i.is_empty()) {
        let (at, label) = value_and_label(item).ok_or_else(|| format!("“{item}” is not a number (then an optional label)"))?;
        out.push(json!({"at": at, "label": label}));
    }
    Ok(out)
}

pub fn marks_text(params: &Value) -> String {
    let items = params.get("points").and_then(Value::as_array).into_iter().flatten();
    let one = |m: &Value| {
        let at = m.get("at").and_then(Value::as_f64).map(plain).unwrap_or_default();
        let label = text_of(m.get("label"));
        if label.is_empty() { at } else { format!("{at} {label}") }
    };
    items.map(one).collect::<Vec<_>>().join(", ")
}

/// `3 to 8 +5, 8 to 14`: jumps, each `from to to` and an optional label.
pub fn parse_jumps(text: &str) -> std::result::Result<Vec<Value>, String> {
    let mut out = vec![];
    for item in text.split([',', ';']).map(str::trim).filter(|i| !i.is_empty()) {
        let wrong = || format!("“{item}” should look like “3 to 8” (then an optional label)");
        let (from, rest) = item.split_once(" to ").ok_or_else(wrong)?;
        let (to, label) = value_and_label(rest).ok_or_else(wrong)?;
        out.push(json!({"from": parse_number(from).ok_or_else(wrong)?, "to": to, "label": label}));
    }
    Ok(out)
}

pub fn jumps_text(params: &Value) -> String {
    let items = params.get("jumps").and_then(Value::as_array).into_iter().flatten();
    let one = |j: &Value| {
        let n = |k: &str| j.get(k).and_then(Value::as_f64).map(plain).unwrap_or_default();
        let label = text_of(j.get("label"));
        let s = format!("{} to {}", n("from"), n("to"));
        if label.is_empty() { s } else { format!("{s} {label}") }
    };
    items.map(one).collect::<Vec<_>>().join(", ")
}

/// `(2, 3) A; (-4, -1) B`: points on a grid, each `(x, y)` and an optional label.
pub fn parse_grid_points(text: &str) -> std::result::Result<Vec<Value>, String> {
    let mut out = vec![];
    let mut rest = text.trim();
    while !rest.is_empty() {
        let wrong = || format!("“{}” should look like “(2, 3) A”", rest.trim());
        let open = rest.strip_prefix('(').ok_or_else(wrong)?;
        let (inside, after) = open.split_once(')').ok_or_else(wrong)?;
        let (x, y) = inside.split_once(',').ok_or_else(wrong)?;
        let (x, y) = (parse_number(x).ok_or_else(wrong)?, parse_number(y).ok_or_else(wrong)?);
        let (label, next) = after.split_once('(').map_or((after, ""), |(l, n)| (l, &after[after.len() - n.len() - 1..]));
        out.push(json!({"x": x, "y": y, "label": label.trim().trim_matches([',', ';']).trim()}));
        rest = next.trim();
    }
    Ok(out)
}

pub fn grid_points_text(params: &Value) -> String {
    let items = params.get("points").and_then(Value::as_array).into_iter().flatten();
    let one = |q: &Value| {
        let n = |k: &str| q.get(k).and_then(Value::as_f64).map(plain).unwrap_or_default();
        let label = text_of(q.get("label"));
        let s = format!("({}, {})", n("x"), n("y"));
        if label.is_empty() { s } else { format!("{s} {label}") }
    };
    items.map(one).collect::<Vec<_>>().join("; ")
}

// ── layout ──────────────────────────────────────────────────────────────────────────────────

type P = [f64; 2];

/// One piece of a diagram, in slide points.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// A straight line; `head` / `tail` put an arrowhead at `a` / `b`.
    Line {
        a: P,
        b: P,
        color: &'static str,
        width: f64,
        head: bool,
        tail: bool,
        name: &'static str,
    },
    Dot {
        c: P,
        r: f64,
        color: &'static str,
        name: &'static str,
    },
    /// Text centred on `c` (`align` Right: its right edge at `c[0]`).
    Text {
        c: P,
        text: String,
        size: f64,
        italic: bool,
        color: &'static str,
        align: Align,
        name: &'static str,
    },
    /// A hop above a line from `a` to `b` (same height), `height` tall, arrowhead at `b`.
    Arc {
        a: P,
        b: P,
        height: f64,
        color: &'static str,
        width: f64,
        name: &'static str,
    },
}

/// Where a value sits along a number line drawn from `l` to `r`.
pub fn number_line_x(nl: &NumberLine, l: f64, r: f64, v: f64) -> f64 {
    l + (r - l) * (v - nl.min) / (nl.max - nl.min)
}

/// The number line's two ends (`min` and `max`) inside `rect`, and its label size.
pub fn number_line_frame(nl: &NumberLine, rect: [f64; 4]) -> (f64, f64, f64, f64) {
    let [x, y, w, h] = rect;
    let ticks = nl.ticks();
    let dp = decimals(nl.min).max(decimals(nl.step));
    let chars = ticks.iter().map(|v| fmt(*v, dp).chars().count()).max().unwrap_or(1) as f64;
    // A first guess at the gap between labelled ticks fixes the text size, which fixes the margins.
    let labelled_gap = w * 0.8 * nl.step * nl.label_every as f64 / (nl.max - nl.min);
    let size = (h * 0.17).min(labelled_gap / (0.6 * chars + 0.6)).clamp(9.0, 28.0);
    let arrow = size * 1.3;
    let pad = (chars * size * 0.32).max(size * 0.5);
    let l = x + pad + if nl.arrows == Arrows::Both { arrow } else { 0.0 };
    let r = x + w - pad - if nl.arrows != Arrows::None { arrow } else { 0.0 };
    let has_above = !nl.jumps.is_empty() || nl.points.iter().any(|m| !m.label.is_empty());
    let yy = y + h * if has_above { 0.58 } else { 0.42 };
    (l, r.max(l + 1.0), yy, size)
}

pub fn number_line_parts(nl: &NumberLine, rect: [f64; 4]) -> Vec<Part> {
    let h = rect[3];
    let (l, r, yy, size) = number_line_frame(nl, rect);
    let at = |v: f64| number_line_x(nl, l, r, v);
    let arrow = size * 1.3;
    let ends = (l - if nl.arrows == Arrows::Both { arrow } else { 0.0 }, if nl.arrows == Arrows::None { r } else { r + arrow });
    let width = (size / 9.0).clamp(1.5, 3.0);
    let mut parts = vec![Part::Line {
        a: [ends.0, yy],
        b: [ends.1, yy],
        color: INK,
        width,
        head: nl.arrows == Arrows::Both,
        tail: nl.arrows != Arrows::None,
        name: "Line",
    }];
    let (big, small) = (size * 0.5, size * 0.3);
    let dp = decimals(nl.min).max(decimals(nl.step));
    for (i, v) in nl.ticks().into_iter().enumerate() {
        let major = nl.labelled(i) || nl.label_every == 1;
        let t = if major { big } else { small };
        parts.push(Part::Line { a: [at(v), yy - t], b: [at(v), yy + t], color: INK, width: width * 0.8, head: false, tail: false, name: "Tick" });
        if nl.labelled(i) {
            parts.push(Part::Text {
                c: [at(v), yy + big + size * 0.85],
                text: fmt(v, dp),
                size,
                italic: false,
                color: INK,
                align: Align::Center,
                name: "Tick label",
            });
        }
    }
    for j in &nl.jumps {
        let (a, b) = (at(j.from), at(j.to));
        let height = ((b - a).abs() * 0.4).min(h * 0.3).max(size * 0.6);
        let top = yy - big * 0.4;
        parts.push(Part::Arc { a: [a, top], b: [b, top], height, color: JUMP, width: width * 1.1, name: "Jump" });
        if !j.label.is_empty() {
            parts.push(Part::Text {
                c: [(a + b) / 2.0, top - height - size * 0.7],
                text: j.label.clone(),
                size: size * 0.9,
                italic: false,
                color: JUMP,
                align: Align::Center,
                name: "Jump label",
            });
        }
    }
    for m in &nl.points {
        parts.push(Part::Dot { c: [at(m.at), yy], r: size * 0.32, color: POINT, name: "Point" });
        if !m.label.is_empty() {
            parts.push(Part::Text {
                c: [at(m.at), yy - big - size * 0.8],
                text: m.label.clone(),
                size,
                italic: false,
                color: POINT,
                align: Align::Center,
                name: "Point label",
            });
        }
    }
    parts
}

/// A grid's square unit and where it sits in `rect`: (left, top, unit, label size), so a value
/// x is at `left + (x - xMin) × unit` and y at `top + (yMax - y) × unit`.
pub fn grid_frame(g: &Grid, rect: [f64; 4]) -> (f64, f64, f64, f64) {
    let [x, y, w, h] = rect;
    let (xr, yr) = (g.x_max - g.x_min, g.y_max - g.y_min);
    let chars = |lo: f64, hi: f64, step: f64| {
        let dp = decimals(lo).max(decimals(step));
        grid_values(lo, hi, step).iter().map(|v| fmt(*v, dp).chars().count()).max().unwrap_or(1) as f64
    };
    let ych = chars(g.y_min, g.y_max, g.y_step);
    let mut size = 14.0;
    let mut unit = 1.0;
    // The margins hold the labels, so their size depends on the unit and the unit on them: twice
    // round settles it.
    for _ in 0..2 {
        let (ml, mr, mt, mb) = (size * (0.6 * ych + 0.9), size * 1.6, size * 1.8, size * 1.6);
        unit = ((w - ml - mr) / xr).min((h - mt - mb) / yr).max(0.01);
        let gap = unit * g.x_step.min(g.y_step) * g.label_every as f64;
        size = (gap * 0.45).clamp(8.0, 18.0);
    }
    let (ml, mr, mt, mb) = (size * (0.6 * ych + 0.9), size * 1.6, size * 1.8, size * 1.6);
    let left = x + ml + ((w - ml - mr) - unit * xr).max(0.0) / 2.0;
    let top = y + mt + ((h - mt - mb) - unit * yr).max(0.0) / 2.0;
    (left, top, unit, size)
}

pub fn grid_parts(g: &Grid, rect: [f64; 4]) -> Vec<Part> {
    let (left, top, unit, size) = grid_frame(g, rect);
    let px = |v: f64| left + (v - g.x_min) * unit;
    let py = |v: f64| top + (g.y_max - v) * unit;
    let (xs, ys) = (grid_values(g.x_min, g.x_max, g.x_step), grid_values(g.y_min, g.y_max, g.y_step));
    let mut parts = vec![];
    if g.gridlines {
        let w = (size / 22.0).clamp(0.5, 1.0);
        for &v in &xs {
            parts.push(Part::Line {
                a: [px(v), py(g.y_max)],
                b: [px(v), py(g.y_min)],
                color: GRID,
                width: w,
                head: false,
                tail: false,
                name: "Gridline",
            });
        }
        for &v in &ys {
            parts.push(Part::Line {
                a: [px(g.x_min), py(v)],
                b: [px(g.x_max), py(v)],
                color: GRID,
                width: w,
                head: false,
                tail: false,
                name: "Gridline",
            });
        }
    }
    // The axes cross at the origin, or sit on the grid's edge when 0 is out of range.
    let (x0, y0) = (0f64.clamp(g.x_min, g.x_max), 0f64.clamp(g.y_min, g.y_max));
    let (ax, ay) = (px(x0), py(y0));
    let ext = size * 1.0;
    let width = (size / 9.0).clamp(1.25, 2.25);
    parts.push(Part::Line { a: [px(g.x_min), ay], b: [px(g.x_max) + ext, ay], color: INK, width, head: false, tail: true, name: "x-axis" });
    parts.push(Part::Line { a: [ax, py(g.y_min)], b: [ax, py(g.y_max) - ext], color: INK, width, head: false, tail: true, name: "y-axis" });
    if g.axis_labels {
        let s = size * 1.15;
        parts.push(Part::Text {
            c: [px(g.x_max) + ext + s * 0.55, ay],
            text: "x".into(),
            size: s,
            italic: true,
            color: INK,
            align: Align::Center,
            name: "x label",
        });
        parts.push(Part::Text {
            c: [ax, py(g.y_max) - ext - s * 0.6],
            text: "y".into(),
            size: s,
            italic: true,
            color: INK,
            align: Align::Center,
            name: "y label",
        });
    }
    let tick = size * 0.25;
    let origin = x0 == 0.0 && y0 == 0.0;
    let dx = decimals(g.x_min).max(decimals(g.x_step));
    let dy = decimals(g.y_min).max(decimals(g.y_step));
    for (k, &v) in xs.iter().enumerate() {
        if !g.gridlines {
            parts.push(Part::Line {
                a: [px(v), ay - tick],
                b: [px(v), ay + tick],
                color: INK,
                width: width * 0.8,
                head: false,
                tail: false,
                name: "Tick",
            });
        }
        if on_every(xs[0] / g.x_step, k, g.label_every) && !(v == x0 && origin) {
            let c = [px(v), ay + tick + size * 0.7];
            parts.push(Part::Text { c, text: fmt(v, dx), size, italic: false, color: INK, align: Align::Center, name: "x value" });
        }
    }
    for (k, &v) in ys.iter().enumerate() {
        if !g.gridlines {
            parts.push(Part::Line {
                a: [ax - tick, py(v)],
                b: [ax + tick, py(v)],
                color: INK,
                width: width * 0.8,
                head: false,
                tail: false,
                name: "Tick",
            });
        }
        if on_every(ys[0] / g.y_step, k, g.label_every) && !(v == y0 && origin) {
            let c = [ax - tick - size * 0.3, py(v)];
            parts.push(Part::Text { c, text: fmt(v, dy), size, italic: false, color: INK, align: Align::Right, name: "y value" });
        }
    }
    // The origin's 0, unless the nearest values already crowd the corner (big labels, small cells).
    let zero_left = ax - tick - size * 0.25 - text_width("0", size);
    let crowded = xs.iter().enumerate().any(|(k, &v)| {
        v < 0.0 && on_every(xs[0] / g.x_step, k, g.label_every) && px(v) + text_width(&fmt(v, dx), size) / 2.0 + size * 0.6 > zero_left
    }) || ys
        .iter()
        .enumerate()
        .any(|(k, &v)| v < 0.0 && on_every(ys[0] / g.y_step, k, g.label_every) && py(v) - size * 0.6 < ay + tick + size * 1.3);
    if origin && !crowded {
        parts.push(Part::Text {
            c: [ax - tick - size * 0.25, ay + tick + size * 0.7],
            text: "0".into(),
            size,
            italic: false,
            color: INK,
            align: Align::Right,
            name: "Origin",
        });
    }
    if let Some((m, c)) = g.line
        && let Some((a, b)) = clip_line(m, c, g.x_min, g.x_max, g.y_min, g.y_max)
    {
        parts.push(Part::Line {
            a: [px(a[0]), py(a[1])],
            b: [px(b[0]), py(b[1])],
            color: PLOT,
            width: width * 1.25,
            head: false,
            tail: false,
            name: "Graph",
        });
        if g.line_label {
            let text = line_equation(m, c);
            let half = [text_width(&text, size) / 2.0, size * 0.7];
            let (pa, pb) = ([px(a[0]), py(a[1])], [px(b[0]), py(b[1])]);
            let pts: Vec<P> = g.points.iter().map(|q| [px(q.x), py(q.y)]).collect();
            let bounds = [px(g.x_min), py(g.y_max), px(g.x_max), py(g.y_min)];
            let c = equation_spot(pa, pb, half, bounds, [ax, ay], &pts);
            parts.push(Part::Text { c, text, size, italic: true, color: PLOT, align: Align::Center, name: "Equation" });
        }
    }
    for q in &g.points {
        let c = [px(q.x), py(q.y)];
        parts.push(Part::Dot { c, r: size * 0.28, color: POINT, name: "Point" });
        if !q.label.is_empty() {
            // Up and right of the point, or the first other corner clear of the axes and labels.
            let ls = size * 1.05;
            let half = [text_width(&q.label, ls) / 2.0, ls * 0.6];
            let taken = label_boxes(&parts);
            let spot = [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
                .iter()
                .map(|(sx, sy)| [c[0] + sx * (half[0] + size * 0.3), c[1] + sy * (half[1] + size * 0.15)])
                .find(|p| {
                    (p[0] - ax).abs() > half[0] + 1.0
                        && (p[1] - ay).abs() > half[1] + 1.0
                        && !taken.iter().any(|(q, h)| (q[0] - p[0]).abs() < h[0] + half[0] && (q[1] - p[1]).abs() < h[1] + half[1])
                })
                .unwrap_or([c[0] + half[0] + size * 0.3, c[1] - half[1] - size * 0.15]);
            parts.push(Part::Text {
                c: spot,
                text: q.label.clone(),
                size: size * 1.05,
                italic: false,
                color: POINT,
                align: Align::Center,
                name: "Point label",
            });
        }
    }
    parts
}

/// The boxes (centre, half size) of the text already placed in `parts`.
fn label_boxes(parts: &[Part]) -> Vec<(P, [f64; 2])> {
    parts
        .iter()
        .filter_map(|p| match p {
            Part::Text { c, text, size, align, .. } => {
                let half = [text_width(text, *size) / 2.0, size * 0.6];
                Some(([if *align == Align::Right { c[0] - half[0] } else { c[0] }, c[1]], half))
            }
            _ => None,
        })
        .collect()
}

/// About how wide `text` is at `size` (the app's sans-serif fonts; digits are about half an em).
fn text_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.55 + size * 0.2
}

/// Where a line's equation goes: beside the line near its top end, on whichever side is clear of
/// the axes (crossing at `axes`) and the points, inside the grid (`bounds`: left, top, right,
/// bottom). `half` is half the label's width and height.
fn equation_spot(a: P, b: P, half: [f64; 2], bounds: [f64; 4], axes: P, points: &[P]) -> P {
    let (lo, hi) = if a[1] <= b[1] { (b, a) } else { (a, b) };
    let d = [hi[0] - lo[0], hi[1] - lo[1]];
    let len = d[0].hypot(d[1]).max(1e-9);
    let n = [-d[1] / len, d[0] / len];
    let inside = |c: P| {
        [
            c[0].clamp(bounds[0] + half[0], (bounds[2] - half[0]).max(bounds[0] + half[0])),
            c[1].clamp(bounds[1] + half[1], (bounds[3] - half[1]).max(bounds[1] + half[1])),
        ]
    };
    let mut fallback = None;
    for t in [0.85, 0.7, 0.55, 0.4, 0.25] {
        let on = [lo[0] + d[0] * t, lo[1] + d[1] * t];
        for side in [1.0, -1.0] {
            let nn = [n[0] * side, n[1] * side];
            // Far enough along the normal that the label's box clears the line.
            let off = nn[0].abs() * half[0] + nn[1].abs() * half[1] + 4.0;
            let c = [on[0] + nn[0] * off, on[1] + nn[1] * off];
            let kept = inside(c);
            fallback.get_or_insert(kept);
            if (kept[0] - c[0]).abs() > 1e-6 || (kept[1] - c[1]).abs() > 1e-6 {
                continue;
            }
            let on_axis = (c[0] - axes[0]).abs() < half[0] + 2.0 || (c[1] - axes[1]).abs() < half[1] + 2.0;
            let on_point = points.iter().any(|p| (p[0] - c[0]).abs() < half[0] + 8.0 && (p[1] - c[1]).abs() < half[1] + 8.0);
            if !on_axis && !on_point {
                return c;
            }
        }
    }
    fallback.unwrap_or(hi)
}

// ── shapes ──────────────────────────────────────────────────────────────────────────────────

fn color(hex: &str) -> ColorRef {
    ColorRef::rgb(deckcraft_color::Rgba::from_hex(hex).unwrap_or_default())
}

fn arrowhead() -> Option<LineEnd> {
    Some(LineEnd { kind: "triangle".into(), w: "med".into(), len: "med".into() })
}

/// The shape for one part (its id is set when it goes in).
fn shape_of_part(part: &Part) -> Shape {
    match part {
        Part::Line { a, b, color: c, width, head, tail, name } => Shape {
            name: (*name).into(),
            xfrm: Some(Xfrm {
                x: a[0].min(b[0]),
                y: a[1].min(b[1]),
                w: (a[0] - b[0]).abs(),
                h: (a[1] - b[1]).abs(),
                flip_h: b[0] < a[0],
                flip_v: b[1] < a[1],
                ..Default::default()
            }),
            geom: Geom::preset("line"),
            fill: Some(Fill::None),
            line: Some(Line {
                head: if *head { arrowhead() } else { None },
                tail: if *tail { arrowhead() } else { None },
                ..Line::solid(color(c), *width)
            }),
            ..Default::default()
        },
        Part::Dot { c, r, color: col, name } => Shape {
            name: (*name).into(),
            xfrm: Some(Xfrm::new(c[0] - r, c[1] - r, r * 2.0, r * 2.0)),
            geom: Geom::preset("ellipse"),
            fill: Some(Fill::solid(color(col))),
            line: Some(Line::none()),
            ..Default::default()
        },
        Part::Text { c, text, size, italic, color: col, align, name } => {
            // Axis values sit on a white patch just their size, so gridlines don't run through them.
            let patch = matches!(*name, "x value" | "y value" | "Origin");
            let w = if patch { text_width(text, *size) } else { text.chars().count() as f64 * size * 0.62 + size * 0.6 };
            let h = size * if patch { 1.15 } else { 1.4 };
            let x = if *align == Align::Right { c[0] - w } else { c[0] - w / 2.0 };
            let props = RunProps { size: Some(*size), italic: Some(*italic), fill: Some(Fill::solid(color(col))), ..Default::default() };
            let mut body = TextBody::from_text("");
            body.paragraphs = vec![Paragraph { runs: vec![Run::with(text.clone(), props)], ..Default::default() }];
            body.paragraphs[0].props.align = Some(*align);
            let b = &mut body.body;
            (b.inset_l, b.inset_t, b.inset_r, b.inset_b) = (Some(0.0), Some(0.0), Some(0.0), Some(0.0));
            b.anchor = Some(Anchor::Middle);
            b.wrap = Some(false);
            b.autofit = Some(AutoFit::None);
            Shape {
                name: (*name).into(),
                xfrm: Some(Xfrm::new(x, c[1] - h / 2.0, w, h)),
                text_box: true,
                fill: Some(if patch { Fill::solid(color("#FFFFFF")) } else { Fill::None }),
                line: Some(Line::none()),
                text: Some(body),
                ..Default::default()
            }
        }
        Part::Arc { a, b, height, color: c, width, name } => {
            let w = (b[0] - a[0]).abs();
            // Half an ellipse from the bottom-left corner over to the bottom-right (cubic
            // Béziers, κ ≈ 0.5523), drawn right to left by flipping when the hop goes left.
            let k = 0.5523;
            let (hw, h) = (w / 2.0, *height);
            let d = format!("M 0 {h} C 0 {} {} 0 {hw} 0 C {} 0 {w} {} {w} {h}", h * (1.0 - k), hw * (1.0 - k), hw + hw * k, h * (1.0 - k),);
            Shape {
                name: (*name).into(),
                xfrm: Some(Xfrm { x: a[0].min(b[0]), y: a[1] - h, w, h, flip_h: b[0] < a[0], ..Default::default() }),
                geom: Geom::Custom { paths: vec![CustomPath { w, h, d, fill: deckcraft_geom::preset::FillMode::None, stroke: true }] },
                fill: Some(Fill::None),
                line: Some(Line {
                    tail: Some(LineEnd { kind: "triangle".into(), w: "lg".into(), len: "lg".into() }),
                    ..Line::solid(color(c), *width)
                }),
                ..Default::default()
            }
        }
    }
}

/// The settings a number line or grid was drawn from: its kind and parameters.
pub fn diagram_params(shape: &Shape) -> Option<(String, Value)> {
    if !matches!(shape.kind, ShapeKind::Group { .. }) {
        return None;
    }
    // PowerPoint may upper-case tag names when it saves them.
    let (_, raw) = shape.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(DIAGRAM_TAG))?;
    let mut v: Value = serde_json::from_str(raw).ok()?;
    let kind = v.get("kind").and_then(Value::as_str).filter(|k| [NUMBER_LINE, COORDINATE_GRID].contains(k))?.to_string();
    let params = v.get_mut("params").map(Value::take).filter(Value::is_object)?;
    Some((kind, params))
}

/// The box the diagram was laid out in and the group's box then, from its tag.
fn stored_boxes(shape: &Shape) -> Option<([f64; 4], [f64; 4])> {
    let (_, raw) = shape.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(DIAGRAM_TAG))?;
    let v: Value = serde_json::from_str(raw).ok()?;
    let four = |k: &str| -> Option<[f64; 4]> {
        let a: Vec<f64> = v.get(k)?.as_array()?.iter().filter_map(Value::as_f64).collect();
        <[f64; 4]>::try_from(a).ok().filter(|b| b[2] > 0.0 && b[3] > 0.0)
    };
    Some((four("rect")?, four("box")?))
}

/// The diagram being redrawn: where it is in the shape list, its box and settings.
struct Old {
    id: ShapeId,
    params: Value,
    /// Where to lay the new one out (the old layout box, moved and scaled as the group was).
    rect: [f64; 4],
    rot: f64,
}

fn find_old(s: &Session, p: &Value, cmd: &str, kind: &str) -> Result<Option<Old>> {
    let Some(id) = id_param(p, "id", cmd)? else { return Ok(None) };
    let st = s.doc()?;
    let shape = super::current_shapes(&st.doc, &st.selection)
        .and_then(|list| list.iter().find(|x| x.id == id))
        .ok_or_else(|| bad(cmd, format!("no shape {id} on this slide")))?;
    let (k, params) = diagram_params(shape).ok_or_else(|| bad(cmd, "that shape is not a number line or coordinate grid"))?;
    if k != kind {
        return Err(bad(
            cmd,
            if kind == NUMBER_LINE { "that is a coordinate grid, not a number line" } else { "that is a number line, not a coordinate grid" },
        ));
    }
    let now = shape.xfrm.unwrap_or_default();
    let rect = match stored_boxes(shape) {
        Some((r, b)) => {
            let (sx, sy) = (now.w / b[2], now.h / b[3]);
            [now.x + (r[0] - b[0]) * sx, now.y + (r[1] - b[1]) * sy, r[2] * sx, r[3] * sy]
        }
        None => [now.x, now.y, now.w, now.h],
    };
    Ok(Some(Old { id, params, rect, rot: now.rot }))
}

/// The stored settings with `p`'s own keys laid over them.
fn merged(old: Option<&Old>, p: &Value) -> Value {
    let mut m: Map<String, Value> = old.and_then(|o| o.params.as_object().cloned()).unwrap_or_default();
    for (k, v) in p.as_object().into_iter().flatten() {
        if k != "id" && k != "rect" {
            m.insert(k.clone(), v.clone());
        }
    }
    Value::Object(m)
}

/// Puts `parts` on the slide as one group (in `old`'s place when redrawing) and selects it.
/// A diagram ready to go on the slide.
struct Drawing<'a> {
    kind: &'static str,
    title: &'static str,
    /// Alt text.
    descr: String,
    params: Value,
    /// The box it was laid out in.
    rect: [f64; 4],
    parts: &'a [Part],
}

fn place(s: &mut Session, cmd: &'static str, d: Drawing<'_>, old: Option<&Old>) -> Result<Value> {
    let Drawing { kind, title, descr, params, rect, parts } = d;
    let mut children: Vec<Shape> = parts.iter().map(shape_of_part).collect();
    let xs: Vec<Xfrm> = children.iter().filter_map(|c| c.xfrm).collect();
    let b = super::arrange::union_bounds(&xs).ok_or_else(|| bad(cmd, "nothing to draw"))?;
    let gx = Xfrm { rot: old.map_or(0.0, |o| o.rot), ..Xfrm::new(b.x0, b.y0, b.width(), b.height()) };
    let tag = json!({"kind": kind, "params": params, "rect": rect, "box": [gx.x, gx.y, gx.w, gx.h]});
    let old_id = old.map(|o| o.id);
    let title = title.to_string();
    s.edit(move |doc, sel| {
        for c in &mut children {
            c.id = ShapeId(doc.alloc_id().ok_or_else(|| bad(cmd, super::NO_ID_SPACE))?);
        }
        // A redraw keeps the group's id: animations and links on the slide point at it.
        let id = match old_id {
            Some(o) => o,
            None => ShapeId(doc.alloc_id().ok_or_else(|| bad(cmd, super::NO_ID_SPACE))?),
        };
        let name = match old_id {
            Some(_) => title.clone(),
            None => {
                let (taken, count) = super::current_names(doc, sel);
                super::insert::first_free_name(&title, &taken, count)
            }
        };
        let group = Shape {
            id,
            name,
            xfrm: Some(gx),
            kind: ShapeKind::Group { children, child: Xfrm { rot: 0.0, ..gx } },
            descr,
            tags: vec![(DIAGRAM_TAG.to_string(), tag.to_string())],
            ..Default::default()
        };
        let list = crate::shapes_mut(doc, sel).ok_or_else(|| bad(cmd, "no slide"))?;
        match old_id.and_then(|o| list.iter().position(|x| x.id == o)) {
            Some(i) => {
                // Keep the redrawn diagram's name (a teacher may have renamed it) and its place
                // in the stacking order.
                let name = list[i].name.clone();
                list[i] = Shape { name, ..group };
            }
            None => list.push(group),
        }
        sel.shapes = vec![id];
        sel.text = None;
        Ok(json!({"id": id}))
    })
}

fn insert_number_line(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "insert.numberLine";
    let old = find_old(s, p, CMD, NUMBER_LINE)?;
    let nl = NumberLine::from_params(&merged(old.as_ref(), p))?;
    let rect = match (rect_param(p, "rect"), &old) {
        (Some(r), _) => [r.x, r.y, r.w, r.h],
        (None, Some(o)) => o.rect,
        (None, None) => centred(s, 720.0, 140.0),
    };
    if rect[2] < 40.0 || rect[3] < 20.0 {
        return Err(bad(CMD, "the box is too small for a number line"));
    }
    let parts = number_line_parts(&nl, rect);
    let d = Drawing { kind: NUMBER_LINE, title: "Number Line", descr: nl.describe(), params: nl.to_params(), rect, parts: &parts };
    place(s, CMD, d, old.as_ref())
}

fn insert_grid(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "insert.coordinateGrid";
    let old = find_old(s, p, CMD, COORDINATE_GRID)?;
    let g = Grid::from_params(&merged(old.as_ref(), p))?;
    let rect = match (rect_param(p, "rect"), &old) {
        (Some(r), _) => [r.x, r.y, r.w, r.h],
        (None, Some(o)) => o.rect,
        (None, None) => {
            let size = s.active().map(|d| d.doc.slide_size).unwrap_or(deckcraft_model::defaults::WIDE);
            let side = (size.height * 0.85).min(size.width * 0.85);
            let aspect = ((g.x_max - g.x_min) / (g.y_max - g.y_min)).clamp(0.4, 2.5);
            let (w, h) = if aspect >= 1.0 { (side * aspect, side) } else { (side, side / aspect) };
            let k = (size.width * 0.9 / w).min(size.height * 0.9 / h).min(1.0);
            centred(s, w * k, h * k)
        }
    };
    if rect[2] < 40.0 || rect[3] < 40.0 {
        return Err(bad(CMD, "the box is too small for a grid"));
    }
    let parts = grid_parts(&g, rect);
    let d = Drawing { kind: COORDINATE_GRID, title: "Coordinate Grid", descr: g.describe(), params: g.to_params(), rect, parts: &parts };
    place(s, CMD, d, old.as_ref())
}

fn centred(s: &Session, w: f64, h: f64) -> [f64; 4] {
    let size = s.active().map(|d| d.doc.slide_size).unwrap_or(deckcraft_model::defaults::WIDE);
    [(size.width - w) / 2.0, (size.height - h) / 2.0, w, h]
}

fn diagram_params_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "mathsDiagram.params";
    let st = s.doc()?;
    let id = match id_param(p, "id", CMD)? {
        Some(id) => id,
        None => match st.selection.shapes[..] {
            [id] => id,
            _ => return Err(bad(CMD, "select one number line or coordinate grid")),
        },
    };
    let shape = st.shape(id).ok_or_else(|| bad(CMD, format!("no shape {id}")))?;
    let (kind, params) = diagram_params(shape).ok_or_else(|| bad(CMD, "that shape is not a number line or coordinate grid"))?;
    Ok(json!({"id": id, "kind": kind, "params": params}))
}

#[cfg(test)]
#[path = "maths_diagram_tests.rs"]
mod tests;
