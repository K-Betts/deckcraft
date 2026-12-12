//! Insert ▸ Maths ▸ Graph: the graph of `y = f(x)` on a coordinate grid, drawn from ordinary
//! shapes (a freeform grid, two arrowed axes, number labels, the curve as a freeform and the
//! function as a real equation) grouped together, so it opens in PowerPoint as shapes anyone can
//! restyle. The group remembers the function and the window in a tag, so DeckCraft can open the
//! Graph dialog on it and redraw it (`replace`).

use deckcraft_geom::Xfrm;
use deckcraft_model::style::{Fill, LineEnd};
use deckcraft_model::text::{Align, Anchor, AutoFit, Paragraph, Run, RunKind, RunProps};
use deckcraft_model::{ColorRef, Geom, Line, Shape, ShapeId, ShapeKind};

use super::{CommandSpec, NO_ID_SPACE, Result, Session, Value, bad, bool_or, cmd, has_slide, json, new_text_box, rect_param, str_param};
use crate::cmd::f64_param;
use crate::plot::{self, Expr, Window};

/// The tag on a graph's group: the function and window as JSON, read back by `functionGraph.source`.
pub const GRAPH_TAG: &str = "deckcraft.functionGraph";

const ID: &str = "insert.functionGraph";
const GRID: &str = "#D1D5DB";
const INK: &str = "#111827";
const CURVE: &str = "#2563EB";
/// The most grid lines across either way before the step grows.
const MAX_LINES: usize = 20;

pub(super) fn spec() -> CommandSpec {
    cmd!(
        "insert.functionGraph",
        "Graph of a Function",
        ["Insert", "Maths"],
        None,
        "{function: string (e.g. y = x^2 - 3x + 2 or 1/x or 2^x or sin(x); trig in degrees), xMin?: number, xMax?: number, yMin?: number, yMax?: number (default -5 to 5; for trig 0 to 360 and -2 to 2), xStep?: number, yStep?: number (grid spacing; default a round step), rect?: [x,y,w,h], label?: bool (y = … above the grid; default true), replace?: bool (redraw the selected graph)} → {id, pieces}",
        has_slide,
        function_graph
    )
}

pub(super) fn source_spec() -> CommandSpec {
    cmd!(
        query "functionGraph.source",
        "Graph Source",
        [],
        None,
        "{} → {id, function, xMin, xMax, yMin, yMax, xStep, yStep, label} of the selected graph, else null",
        has_slide,
        source
    )
}

/// Whether the function uses sin, cos or tan (so its default window is in degrees).
fn is_trig(e: &Expr) -> bool {
    match e {
        Expr::Call(plot::Func::Sin | plot::Func::Cos | plot::Func::Tan, _) => true,
        Expr::Num(_) | Expr::X => false,
        Expr::Neg(a) | Expr::Call(_, a) => is_trig(a),
        Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Mul(a, b) | Expr::Div(a, b) | Expr::Pow(a, b) => is_trig(a) || is_trig(b),
    }
}

/// Everything a graph is drawn from, as the tag keeps it.
#[derive(Clone, Debug)]
struct Spec {
    function: String,
    w: Window,
    x_step: f64,
    y_step: f64,
    label: bool,
}

impl Spec {
    fn from_params(p: &Value) -> Result<(Spec, Expr)> {
        let function = str_param(p, "function").unwrap_or("").trim().to_string();
        let e = plot::parse(&function).map_err(|e| bad(ID, e.0))?;
        let trig = is_trig(&e);
        let num = |k: &str, d: f64| f64_param(p, k).filter(|v| v.is_finite()).unwrap_or(d);
        let w = if trig {
            Window { x_min: num("xMin", 0.0), x_max: num("xMax", 360.0), y_min: num("yMin", -2.0), y_max: num("yMax", 2.0) }
        } else {
            Window { x_min: num("xMin", -5.0), x_max: num("xMax", 5.0), y_min: num("yMin", -5.0), y_max: num("yMax", 5.0) }
        };
        if !w.is_valid() {
            return Err(bad(ID, "each axis needs its smallest value below its largest"));
        }
        let step = |k: &str, span: f64| {
            // Trig graphs go up in 30° (90° on a wide window) and their y axis in halves.
            let auto = match (trig, k) {
                (true, "xStep") if span <= 540.0 => 30.0,
                (true, "xStep") if span <= 1440.0 => 90.0,
                (true, "yStep") if span <= 4.0 => 0.5,
                _ => plot::nice_step(span, MAX_LINES),
            };
            // A step that would draw hundreds of lines is replaced by a round one.
            f64_param(p, k).filter(|v| v.is_finite() && *v > 0.0 && span / *v <= 100.0).unwrap_or(auto)
        };
        let (x_step, y_step) = (step("xStep", w.x_max - w.x_min), step("yStep", w.y_max - w.y_min));
        Ok((Spec { function, w, x_step, y_step, label: bool_or(p, "label", true) }, e))
    }

    fn to_json(&self) -> Value {
        json!({
            "function": self.function,
            "xMin": self.w.x_min, "xMax": self.w.x_max, "yMin": self.w.y_min, "yMax": self.w.y_max,
            "xStep": self.x_step, "yStep": self.y_step, "label": self.label,
        })
    }
}

/// `y = …` as an equation's linear form: the typed text, with `y =` in front if it was left off.
fn equation_text(function: &str) -> String {
    if function.contains('=') { function.to_string() } else { format!("y = {function}") }
}

/// A number for an axis label: no floating-point noise, and a real minus sign.
fn tick_text(v: f64) -> String {
    let r = (v * 1e6).round() / 1e6;
    let s = if (r - r.round()).abs() < 1e-9 { format!("{}", r.round() as i64) } else { format!("{r}") };
    s.replacen('-', "\u{2212}", 1)
}

/// The multiples of `step` from `lo` to `hi`.
fn ticks(lo: f64, hi: f64, step: f64) -> Vec<f64> {
    let first = (lo / step - 1e-9).ceil() as i64;
    let last = (hi / step + 1e-9).floor() as i64;
    (first..=last).take(201).map(|k| k as f64 * step).collect()
}

fn solid(hex: &str) -> Fill {
    Fill::solid(ColorRef::rgb(deckcraft_color::Rgba::from_hex(hex).unwrap_or_default()))
}

/// Path data from pieces of points already in shape-local points.
fn path_of(pieces: &[Vec<[f64; 2]>]) -> String {
    let f = |v: f64| {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    let mut d = String::new();
    for p in pieces.iter().filter(|p| p.len() >= 2) {
        if !d.is_empty() {
            d.push(' ');
        }
        d += &format!("M {} {}", f(p[0][0]), f(p[0][1]));
        for q in &p[1..] {
            d += &format!(" L {} {}", f(q[0]), f(q[1]));
        }
    }
    d
}

/// An open freeform through `pieces` (slide points), each piece its own sub-path.
fn freeform(name: &str, pieces: &[Vec<[f64; 2]>], box_: Xfrm, color: &str, width: f64) -> Shape {
    let local: Vec<Vec<[f64; 2]>> = pieces.iter().map(|p| p.iter().map(|q| [q[0] - box_.x, q[1] - box_.y]).collect()).collect();
    Shape {
        name: name.into(),
        xfrm: Some(box_),
        geom: Geom::Custom {
            paths: vec![deckcraft_model::CustomPath {
                w: box_.w,
                h: box_.h,
                d: path_of(&local),
                fill: deckcraft_geom::preset::FillMode::None,
                stroke: true,
            }],
        },
        fill: Some(Fill::None),
        line: Some(Line { cap: Some(deckcraft_model::style::LineCap::Round), ..Line::solid(solid_color(color), width) }),
        ..Default::default()
    }
}

fn solid_color(hex: &str) -> ColorRef {
    ColorRef::rgb(deckcraft_color::Rgba::from_hex(hex).unwrap_or_default())
}

/// An axis: a straight line with an arrowhead at its far end.
fn axis(name: &str, a: [f64; 2], b: [f64; 2], width: f64) -> Shape {
    Shape {
        name: name.into(),
        xfrm: Some(Xfrm {
            x: a[0].min(b[0]),
            y: a[1].min(b[1]),
            w: (b[0] - a[0]).abs(),
            h: (b[1] - a[1]).abs(),
            flip_v: b[1] < a[1],
            ..Default::default()
        }),
        geom: Geom::preset("line"),
        line: Some(Line {
            tail: Some(LineEnd { kind: "triangle".into(), w: "med".into(), len: "med".into() }),
            ..Line::solid(solid_color(INK), width)
        }),
        ..Default::default()
    }
}

/// A small text box with one line of text, not wrapped and not resized by its text.
fn label_box(name: &str, text: &str, rect: Xfrm, size: f64, align: Align, italic: bool) -> Shape {
    let mut sh = new_text_box(rect, "");
    sh.name = name.into();
    if let Some(t) = sh.text.as_mut() {
        t.body.wrap = Some(false);
        t.body.autofit = Some(AutoFit::None);
        t.body.anchor = Some(Anchor::Middle);
        (t.body.inset_l, t.body.inset_t, t.body.inset_r, t.body.inset_b) = (Some(0.0), Some(0.0), Some(0.0), Some(0.0));
        let props = RunProps { size: Some(size), italic: italic.then_some(true), fill: Some(solid(INK)), ..Default::default() };
        let mut para = Paragraph { runs: vec![Run::with(text, props)], ..Default::default() };
        para.props.align = Some(align);
        t.paragraphs = vec![para];
    }
    sh
}

/// The shapes of the graph of `e` drawn in `rect`, and how many pieces the curve has.
fn build(spec: &Spec, e: &Expr, rect: Xfrm) -> (Vec<Shape>, usize) {
    let w = spec.w;
    let size = (rect.w.min(rect.h) / 32.0).clamp(8.0, 18.0);
    let label_h = if spec.label { size * 2.6 } else { 0.0 };
    // Room around the grid for the axis letters and the numbers at its edges.
    let pad = size * 1.6;
    // Above the grid: the y axis's arrow and its letter, then the function.
    let top = size * 3.4;
    let (px, py) = (rect.x + pad * 1.6, rect.y + label_h + top);
    let (pw, ph) = ((rect.w - pad * 3.2).max(20.0), (rect.h - label_h - top - pad * 1.2).max(20.0));
    let sx = |x: f64| px + (x - w.x_min) / (w.x_max - w.x_min) * pw;
    let sy = |y: f64| py + (w.y_max - y) / (w.y_max - w.y_min) * ph;
    let plot_box = Xfrm::new(px, py, pw, ph);
    let mut out = vec![];

    // The grid, with its border, as one freeform.
    let (xt, yt) = (ticks(w.x_min, w.x_max, spec.x_step), ticks(w.y_min, w.y_max, spec.y_step));
    let mut lines: Vec<Vec<[f64; 2]>> = vec![];
    for &x in xt.iter().chain([w.x_min, w.x_max].iter()) {
        lines.push(vec![[sx(x), py], [sx(x), py + ph]]);
    }
    for &y in yt.iter().chain([w.y_min, w.y_max].iter()) {
        lines.push(vec![[px, sy(y)], [px + pw, sy(y)]]);
    }
    out.push(freeform("Grid", &lines, plot_box, GRID, 0.75));

    // The axes cross at the origin, or run along the grid's edge when 0 is outside the window.
    let ax_y = if w.y_min <= 0.0 && 0.0 <= w.y_max { 0.0 } else { w.y_min };
    let ax_x = if w.x_min <= 0.0 && 0.0 <= w.x_max { 0.0 } else { w.x_min };
    let over = size * 0.9;
    let stroke = (size / 8.0).clamp(1.0, 2.0);
    out.push(axis("x axis", [px, sy(ax_y)], [px + pw + over, sy(ax_y)], stroke));
    out.push(axis("y axis", [sx(ax_x), py + ph], [sx(ax_x), py - over], stroke));
    out.push(label_box("x label", "x", Xfrm::new(px + pw + over + 2.0, sy(ax_y) - size, size * 1.2, size * 2.0), size * 1.15, Align::Left, true));
    out.push(label_box(
        "y label",
        "y",
        Xfrm::new(sx(ax_x) - size * 0.6, py - over - size * 2.1, size * 1.2, size * 2.0),
        size * 1.15,
        Align::Center,
        true,
    ));

    // Numbers: every grid line when there is room, else every other one.
    let every = |n: usize, room: f64, need: f64| if n > 1 && room / (n - 1) as f64 >= need { 1 } else { 2 };
    let mut x_every = every(xt.len(), pw, size * 2.6);
    // Degrees in 30s with no room for each: label the 90s (90, 180, 270, 360), as GCSE graphs do.
    if x_every > 1 && (spec.x_step - 30.0).abs() < 1e-9 {
        x_every = 3;
    }
    let y_every = every(yt.len(), ph, size * 1.4);
    let on = |v: f64, step: f64, k: usize| ((v / step).round() as i64).rem_euclid(k as i64) == 0;
    let origin_shared = ax_x == 0.0 && ax_y == 0.0;
    for &x in &xt {
        if !on(x, spec.x_step, x_every) {
            continue;
        }
        let text = tick_text(x);
        let (bw, bh) = (size * 4.0, size * 1.5);
        // At the origin the 0 sits below and to the left of the crossing, clear of both axes.
        let cx = if origin_shared && x == 0.0 { sx(x) - size * 0.6 } else { sx(x) };
        out.push(label_box(&format!("x = {text}"), &text, Xfrm::new(cx - bw / 2.0, sy(ax_y) + size * 0.25, bw, bh), size, Align::Center, false));
    }
    for &y in &yt {
        // The origin's 0 is written once, under the x axis.
        if !on(y, spec.y_step, y_every) || (origin_shared && y == 0.0) {
            continue;
        }
        let text = tick_text(y);
        let (bw, bh) = (size * 5.0, size * 1.5);
        out.push(label_box(
            &format!("y = {text}"),
            &text,
            Xfrm::new(sx(ax_x) - size * 0.4 - bw, sy(y) - bh / 2.0, bw, bh),
            size,
            Align::Right,
            false,
        ));
    }

    // The curve, in pieces where it leaves the window or meets an asymptote.
    let pieces = plot::sample(e, w);
    let slide_pieces: Vec<Vec<[f64; 2]>> = pieces.iter().map(|p| p.iter().map(|q| [sx(q[0]), sy(q[1])]).collect()).collect();
    if !slide_pieces.is_empty() {
        out.push(freeform(&format!("Curve {}", equation_text(&spec.function)), &slide_pieces, plot_box, CURVE, (size / 5.0).clamp(1.5, 3.0)));
    }

    // y = … above the grid, as a real equation.
    if spec.label {
        let typed = equation_text(&spec.function);
        let parsed = crate::equation::parse(&typed);
        let eq_size = size * 1.4;
        let mut sh = label_box("Function", "", Xfrm::new(rect.x, rect.y, rect.w, label_h), eq_size, Align::Center, false);
        if let Some(t) = sh.text.as_mut() {
            let run = Run {
                text: crate::equation::to_plain(&parsed),
                props: RunProps { font: Some("Cambria Math".into()), size: Some(eq_size), fill: Some(solid(CURVE)), ..Default::default() },
                kind: RunKind::Math { omml: crate::equation::to_omml_sized(&parsed, Some(eq_size)) },
            };
            t.paragraphs[0].runs = vec![run];
        }
        out.push(sh);
    }
    (out, pieces.len())
}

fn function_graph(s: &mut Session, p: &Value) -> Result<Value> {
    let (spec, e) = Spec::from_params(p)?;
    let replace = bool_or(p, "replace", false);
    // Redrawing keeps the graph where it is, at its current size.
    let old = if replace {
        let st = s.doc()?;
        let [id] = st.selection.shapes[..] else { return Err(bad(ID, "select the graph to change first")) };
        let sh = st.shape(id).ok_or_else(|| bad(ID, "select the graph to change first"))?;
        if !sh.tags.iter().any(|(k, _)| k == GRAPH_TAG) {
            return Err(bad(ID, "the selected object is not a graph"));
        }
        Some((id, drawn_rect(sh)))
    } else {
        None
    };
    let rect = rect_param(p, "rect").or_else(|| old.and_then(|(_, x)| x)).unwrap_or_else(|| {
        let size = s.active().map(|d| d.doc.slide_size).unwrap_or(deckcraft_model::defaults::WIDE);
        let side = (size.height * 0.8).min(size.width * 0.6);
        Xfrm::new((size.width - side) / 2.0, (size.height - side) / 2.0, side, side)
    });
    if !(rect.w > 10.0 && rect.h > 10.0) {
        return Err(bad(ID, "the graph needs more room"));
    }
    let (children, pieces) = build(&spec, &e, Xfrm::new(rect.x, rect.y, rect.w, rect.h));
    let mut tag = spec.to_json();
    tag["rect"] = json!([rect.x, rect.y, rect.w, rect.h]);
    let tag = tag.to_string();
    let name = format!("Graph {}", equation_text(&spec.function));
    let id = s.edit(|doc, sel| {
        let mut kids = children;
        for k in &mut kids {
            k.id = ShapeId(doc.alloc_id().ok_or_else(|| bad(ID, NO_ID_SPACE))?);
        }
        // The group's box is its children's: the labels stand a little outside the rect.
        let bounds = kids.iter().filter_map(|k| k.xfrm).fold(None::<(f64, f64, f64, f64)>, |acc, x| {
            let (x0, y0, x1, y1) = (x.x, x.y, x.x + x.w, x.y + x.h);
            Some(match acc {
                None => (x0, y0, x1, y1),
                Some((a, b, c, d)) => (a.min(x0), b.min(y0), c.max(x1), d.max(y1)),
            })
        });
        let (x0, y0, x1, y1) = bounds.ok_or_else(|| bad(ID, "nothing to draw"))?;
        let gx = Xfrm::new(x0, y0, x1 - x0, y1 - y0);
        let mut g = Shape {
            name: name.clone(),
            xfrm: Some(gx),
            kind: ShapeKind::Group { children: kids, child: gx },
            tags: vec![(GRAPH_TAG.into(), tag.clone())],
            ..Default::default()
        };
        let gid = match old {
            Some((old_id, _)) => {
                let list = crate::shapes_mut(doc, sel).ok_or_else(|| bad(ID, "no slide"))?;
                let at =
                    list.iter().position(|x| x.id == old_id).ok_or_else(|| bad(ID, "the graph to change is inside a group; ungroup it first"))?;
                g.id = old_id;
                list[at] = g;
                old_id
            }
            None => {
                let new_id = ShapeId(doc.alloc_id().ok_or_else(|| bad(ID, NO_ID_SPACE))?);
                g.id = new_id;
                crate::shapes_mut(doc, sel).ok_or_else(|| bad(ID, "no slide"))?.push(g);
                new_id
            }
        };
        sel.shapes = vec![gid];
        sel.text = None;
        Ok(gid)
    })?;
    Ok(json!({"id": id.0, "pieces": pieces}))
}

/// Where a graph's grid and labels were laid out, as the slide shows it now: the rect it was
/// drawn in, moved and stretched as its group has been since. Redrawing there keeps it in place
/// (the group's own box is a little larger, for labels at the edges).
fn drawn_rect(sh: &Shape) -> Option<Xfrm> {
    let g = sh.xfrm?;
    let ShapeKind::Group { child, .. } = &sh.kind else { return Some(g) };
    let tag = sh.tags.iter().find(|(k, _)| k == GRAPH_TAG)?;
    let v: Value = serde_json::from_str(&tag.1).ok()?;
    let r: Vec<f64> = v.get("rect")?.as_array()?.iter().filter_map(Value::as_f64).collect();
    let [rx, ry, rw, rh] = r[..] else { return Some(g) };
    let (kx, ky) = (if child.w > 0.0 { g.w / child.w } else { 1.0 }, if child.h > 0.0 { g.h / child.h } else { 1.0 });
    Some(Xfrm::new(g.x + (rx - child.x) * kx, g.y + (ry - child.y) * ky, rw * kx, rh * ky))
}

fn source(s: &mut Session, _p: &Value) -> Result<Value> {
    let st = s.doc()?;
    let [id] = st.selection.shapes[..] else { return Ok(Value::Null) };
    let Some(sh) = st.shape(id) else { return Ok(Value::Null) };
    let Some((_, t)) = sh.tags.iter().find(|(k, _)| k == GRAPH_TAG) else { return Ok(Value::Null) };
    let mut v: Value = serde_json::from_str(t).unwrap_or(Value::Null);
    if let Some(o) = v.as_object_mut() {
        o.remove("rect");
        o.insert("id".into(), json!(id.0));
    }
    Ok(v)
}

#[cfg(test)]
#[path = "function_graph_tests.rs"]
mod tests;
