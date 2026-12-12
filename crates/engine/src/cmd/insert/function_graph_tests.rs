//! Insert ▸ Maths ▸ Graph: the curve is where the function is, it breaks at asymptotes, it saves
//! to PowerPoint as ordinary shapes, and DeckCraft can open it again and redraw it.

use deckcraft_model::{Geom, Shape, ShapeKind};
use serde_json::{Value, json};

use super::GRAPH_TAG;
use crate::Session;
use crate::plot::parse;

fn graph(s: &mut Session, p: Value) -> Shape {
    let r = s.execute("insert.functionGraph", &p).expect("graph");
    let id = r["id"].as_u64().expect("id") as u32;
    s.doc().expect("doc").shape(deckcraft_model::ShapeId(id)).expect("shape").clone()
}

fn children(g: &Shape) -> &[Shape] {
    match &g.kind {
        ShapeKind::Group { children, .. } => children,
        _ => panic!("not a group"),
    }
}

fn child<'a>(g: &'a Shape, name: &str) -> &'a Shape {
    children(g)
        .iter()
        .find(|c| c.name.starts_with(name))
        .unwrap_or_else(|| panic!("no {name}: {:?}", children(g).iter().map(|c| &c.name).collect::<Vec<_>>()))
}

/// The sub-paths of a freeform in slide points (shape-local path space mapped onto its box).
fn subpaths(sh: &Shape) -> Vec<Vec<[f64; 2]>> {
    let Geom::Custom { paths } = &sh.geom else { panic!("{} is not a freeform", sh.name) };
    let x = sh.xfrm.expect("box");
    let mut out: Vec<Vec<[f64; 2]>> = vec![];
    for p in paths {
        let (kx, ky) = (x.w / p.w, x.h / p.h);
        let toks: Vec<&str> = p.d.split_whitespace().collect();
        let mut i = 0;
        while i < toks.len() {
            let c = toks[i];
            let (a, b): (f64, f64) = (toks[i + 1].parse().expect("x"), toks[i + 2].parse().expect("y"));
            let q = [x.x + a * kx, x.y + b * ky];
            match c {
                "M" => out.push(vec![q]),
                "L" => out.last_mut().expect("moveTo first").push(q),
                _ => panic!("unexpected `{c}` in {}", p.d),
            }
            i += 3;
        }
    }
    out
}

/// Slide points back to maths units, from where the grid's border is.
fn to_maths(g: &Shape, w: [f64; 4]) -> impl Fn([f64; 2]) -> [f64; 2] {
    let b = child(g, "Grid").xfrm.expect("grid box");
    move |q| [w[0] + (q[0] - b.x) / b.w * (w[1] - w[0]), w[3] - (q[1] - b.y) / b.h * (w[3] - w[2])]
}

fn assert_on_curve(src: &str, g: &Shape, w: [f64; 4]) -> Vec<Vec<[f64; 2]>> {
    let f = parse(src).expect("parse");
    let back = to_maths(g, w);
    let pieces: Vec<Vec<[f64; 2]>> = subpaths(child(g, "Curve")).into_iter().map(|p| p.into_iter().map(&back).collect()).collect();
    // Path points are rounded to 0.01 pt in the file; on a ~300 pt grid that is well under 0.5% of the window.
    let tol = (w[3] - w[2]) * 0.005;
    let mut checked = 0;
    for p in &pieces {
        for q in p {
            let edge = (q[1] - w[2]).abs() < tol || (q[1] - w[3]).abs() < tol;
            assert!(edge || (f.eval(q[0]) - q[1]).abs() < tol, "{src}: ({}, {}) but f = {}", q[0], q[1], f.eval(q[0]));
            checked += 1;
        }
    }
    assert!(checked >= 2, "{src}: nothing plotted");
    pieces
}

#[test]
fn graph_of_a_quadratic_is_a_tagged_group_with_grid_axes_numbers_and_an_accurate_curve() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "y = x^2 - 3x + 2"}));
    assert!(g.tags.iter().any(|(k, _)| k == GRAPH_TAG), "the group remembers the function");
    assert_eq!(s.doc().expect("doc").selection.shapes, vec![g.id], "the new graph is selected");
    for name in ["Grid", "x axis", "y axis", "x label", "y label", "Curve", "Function"] {
        child(&g, name);
    }
    // −5..5 in ones: every number from −5 to 5 is written, 0 once.
    let numbers: Vec<String> = children(&g)
        .iter()
        .filter(|c| c.name.starts_with("x = ") || c.name.starts_with("y = "))
        .filter_map(|c| c.text.as_ref().map(|t| t.paragraphs[0].text()))
        .collect();
    assert_eq!(numbers.iter().filter(|t| *t == "0").count(), 1, "{numbers:?}");
    assert!(numbers.contains(&"\u{2212}5".to_string()) && numbers.contains(&"5".to_string()), "{numbers:?}");
    assert_eq!(numbers.len(), 11 + 10, "{numbers:?}");
    // The axes carry arrowheads; the curve is an unfilled freeform.
    assert!(child(&g, "x axis").line.as_ref().and_then(|l| l.tail.as_ref()).is_some());
    let pieces = assert_on_curve("x^2 - 3x + 2", &g, [-5.0, 5.0, -5.0, 5.0]);
    assert_eq!(pieces.len(), 1);
    // Roots (1, 0), (2, 0) and the vertex (1.5, −0.25) are on the plotted line.
    let p = &pieces[0];
    let at = |x: f64| {
        let i = p.windows(2).position(|w| w[0][0] <= x && x <= w[1][0]).expect("in range");
        let (a, b) = (p[i], p[i + 1]);
        a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
    };
    for (x, y) in [(1.0, 0.0), (2.0, 0.0), (1.5, -0.25), (0.0, 2.0), (-1.0, 6.0_f64.min(5.0))] {
        if y < 5.0 {
            assert!((at(x) - y).abs() < 0.03, "at x = {x}: {} not {y}", at(x));
        }
    }
}

#[test]
fn reciprocal_and_tan_graphs_break_at_their_asymptotes_instead_of_drawing_down_them() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "y = 1/x", "xMin": -4, "xMax": 4, "yMin": -4, "yMax": 4}));
    let pieces = assert_on_curve("1/x", &g, [-4.0, 4.0, -4.0, 4.0]);
    assert_eq!(pieces.len(), 2);
    for p in &pieces {
        assert!(p.iter().all(|q| q[0] < 0.0) || p.iter().all(|q| q[0] > 0.0), "a piece crosses the asymptote x = 0");
    }
    let g = graph(&mut s, json!({"function": "y = tan(x)", "xMin": 0, "xMax": 360, "yMin": -3, "yMax": 3}));
    let pieces = assert_on_curve("tan(x)", &g, [0.0, 360.0, -3.0, 3.0]);
    assert_eq!(pieces.len(), 3, "0–90, 90–270, 270–360");
    for p in &pieces {
        for a in [90.0, 270.0] {
            assert!(p.iter().all(|q| q[0] < a) || p.iter().all(|q| q[0] > a), "a piece crosses x = {a}");
        }
    }
}

#[test]
fn trig_graphs_default_to_degrees_and_every_gcse_family_plots() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "sin x"}));
    let v: Value = s.execute("functionGraph.source", &json!({})).expect("source");
    assert_eq!((v["xMin"].as_f64(), v["xMax"].as_f64(), v["xStep"].as_f64()), (Some(0.0), Some(360.0), Some(30.0)), "{v}");
    assert_eq!(v["yStep"].as_f64(), Some(0.5));
    let pieces = assert_on_curve("sin x", &g, [0.0, 360.0, -2.0, 2.0]);
    assert_eq!(pieces.len(), 1);
    for (src, w) in [
        ("y = 2x + 1", [-5.0, 5.0, -5.0, 5.0]),
        ("y = x^3 - 4x", [-3.0, 3.0, -10.0, 10.0]),
        ("y = 2^x", [-3.0, 4.0, 0.0, 16.0]),
        ("y = cos(x)", [-180.0, 180.0, -1.5, 1.5]),
        ("y = -3/x", [-6.0, 6.0, -6.0, 6.0]),
    ] {
        let g = graph(&mut s, json!({"function": src, "xMin": w[0], "xMax": w[1], "yMin": w[2], "yMax": w[3]}));
        assert_on_curve(src, &g, w);
    }
}

#[test]
fn graph_saves_to_pptx_as_ordinary_shapes_and_comes_back_editable() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "y = 3/(x - 1)", "xMin": -4, "xMax": 6, "yMin": -6, "yMax": 6}));
    let bytes = deckcraft_pptx::export(&s.doc().expect("doc").doc).expect("export");
    let doc = deckcraft_pptx::import(&bytes).expect("import");
    let back = doc.slides.iter().flat_map(|sl| sl.shapes.iter()).find(|sh| sh.name == g.name).expect("graph survives");
    assert!(back.tags.iter().any(|(k, v)| k == GRAPH_TAG && v.contains("3/(x - 1)")), "the tag survives: {:?}", back.tags);
    assert_eq!(children(back).len(), children(&g).len());
    let pieces = assert_on_curve("3/(x - 1)", back, [-4.0, 6.0, -6.0, 6.0]);
    assert_eq!(pieces.len(), 2, "the break survives the file");
    for p in &pieces {
        assert!(p.iter().all(|q| q[0] < 1.0) || p.iter().all(|q| q[0] > 1.0));
    }
    // The function label is a real equation.
    let label = child(back, "Function");
    assert!(label.text.as_ref().is_some_and(|t| t.paragraphs[0].runs.iter().any(|r| matches!(r.kind, deckcraft_model::text::RunKind::Math { .. }))));
}

#[test]
fn update_redraws_the_selected_graph_in_place_and_does_not_creep() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "y = x^2", "rect": [100, 50, 400, 400]}));
    let before = s.doc().expect("doc").doc.slides[0].shapes.len();
    let src = s.execute("functionGraph.source", &json!({})).expect("source");
    assert_eq!(src["function"], "y = x^2");
    assert_eq!(src["id"].as_u64(), Some(u64::from(g.id.0)));
    let mut last = g.xfrm;
    for f in ["y = x^2 - 4", "y = 2x - 1", "y = x^2 - 4"] {
        let h = graph(&mut s, json!({"function": f, "replace": true}));
        assert_eq!(h.id, g.id, "same object");
        assert_eq!(s.doc().expect("doc").doc.slides[0].shapes.len(), before, "replaced, not added");
        if f == "y = x^2 - 4" {
            let (a, b) = (h.xfrm.expect("box"), g.xfrm.expect("box"));
            assert!((a.x - b.x).abs() < 1e-6 && (a.w - b.w).abs() < 1e-6 && (a.h - b.h).abs() < 1e-6, "{a:?} vs {b:?}");
        }
        last = h.xfrm;
    }
    assert!(last.is_some());
    assert_eq!(s.execute("functionGraph.source", &json!({})).expect("source")["function"], "y = x^2 - 4");
    // Undo puts the previous graph back.
    s.execute("edit.undo", &json!({})).expect("undo");
    assert_eq!(s.execute("functionGraph.source", &json!({})).expect("source")["function"], "y = 2x - 1");
}

#[test]
fn a_graph_moved_and_stretched_is_redrawn_where_it_now_is() {
    let mut s = Session::with_new();
    let g = graph(&mut s, json!({"function": "y = x", "rect": [100, 50, 400, 400]}));
    let x = g.xfrm.expect("box");
    s.execute("shape.move", &json!({"ids": [g.id.0], "dx": 50, "dy": 10})).expect("move");
    s.execute("shape.resize", &json!({"ids": [g.id.0], "w": x.w * 1.5})).expect("resize");
    let moved = s.doc().expect("doc").shape(g.id).expect("graph").xfrm.expect("box");
    let h = graph(&mut s, json!({"function": "y = -x", "replace": true}));
    let after = h.xfrm.expect("box");
    assert!((after.x - moved.x).abs() < 1.0 && (after.w - moved.w).abs() < 1.0, "{after:?} vs {moved:?}");
}

#[test]
fn mistakes_are_refused_with_a_reason_and_nothing_is_drawn() {
    let mut s = Session::with_new();
    let n = s.doc().expect("doc").doc.slides[0].shapes.len();
    for p in [
        json!({"function": "y = 2a + 1"}),
        json!({"function": ""}),
        json!({"function": "y = (x + 1"}),
        json!({"function": "y = x", "xMin": 5, "xMax": -5}),
        json!({"function": "y = x", "replace": true}),
    ] {
        let e = s.execute("insert.functionGraph", &p).expect_err("refused");
        assert!(!e.to_string().is_empty());
    }
    assert_eq!(s.doc().expect("doc").doc.slides[0].shapes.len(), n);
    assert_eq!(s.execute("functionGraph.source", &json!({})).expect("source"), Value::Null);
}
