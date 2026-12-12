#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use deckcraft_model::{Geom, Shape, ShapeKind};
use serde_json::{Value, json};

use super::*;
use crate::Session;

fn nl(p: Value) -> NumberLine {
    NumberLine::from_params(&p).unwrap()
}

fn grid(p: Value) -> Grid {
    Grid::from_params(&p).unwrap()
}

/// The texts of the parts with this name, left to right / top to bottom as drawn.
fn texts(parts: &[Part], want: &str) -> Vec<String> {
    parts.iter().filter_map(|p| if let Part::Text { text, name, .. } = p { (*name == want).then(|| text.clone()) } else { None }).collect()
}

fn tick_xs(parts: &[Part]) -> Vec<f64> {
    parts.iter().filter_map(|p| if let Part::Line { a, name: "Tick", .. } = p { Some(a[0]) } else { None }).collect()
}

fn top_level(s: &Session) -> Vec<Shape> {
    let st = s.doc().unwrap();
    st.doc.slides[st.selection.slide].shapes.clone()
}

fn session() -> Session {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "blank"})).ok();
    s
}

#[test]
fn ticks_are_exact_for_decimal_steps() {
    let line = nl(json!({"min": 0, "max": 1, "step": 0.1}));
    let t = line.ticks();
    assert_eq!(t.len(), 11);
    assert_eq!(t[3], 0.3);
    assert_eq!(t[7], 0.7);
    assert_eq!(t[10], 1.0);
    let parts = number_line_parts(&line, [0.0, 0.0, 700.0, 140.0]);
    assert_eq!(texts(&parts, "Tick label"), ["0", "0.1", "0.2", "0.3", "0.4", "0.5", "0.6", "0.7", "0.8", "0.9", "1"]);
}

#[test]
fn ticks_are_evenly_spaced_with_min_and_max_at_the_ends() {
    let line = nl(json!({"min": -5, "max": 5, "step": 1}));
    let rect = [100.0, 200.0, 720.0, 140.0];
    let parts = number_line_parts(&line, rect);
    let xs = tick_xs(&parts);
    assert_eq!(xs.len(), 11);
    let gap = xs[1] - xs[0];
    assert!(gap > 0.0);
    for w in xs.windows(2) {
        assert!((w[1] - w[0] - gap).abs() < 1e-9, "uneven ticks {xs:?}");
    }
    let (l, r, _, _) = number_line_frame(&line, rect);
    assert!((xs[0] - l).abs() < 1e-9 && (xs[10] - r).abs() < 1e-9);
    // Zero is exactly halfway, and every tick is where `number_line_x` puts its value.
    assert!((xs[5] - (l + r) / 2.0).abs() < 1e-9);
    for (x, v) in xs.iter().zip(line.ticks()) {
        assert!((x - number_line_x(&line, l, r, v)).abs() < 1e-9);
    }
    // Everything stays inside the box it was given.
    for p in &parts {
        if let Part::Line { a, b, .. } = p {
            for q in [a, b] {
                assert!(q[0] >= rect[0] - 1e-6 && q[0] <= rect[0] + rect[2] + 1e-6, "{q:?} outside {rect:?}");
            }
        }
    }
}

#[test]
fn label_every_counts_in_multiples_from_zero() {
    let labels = |p: Value| texts(&number_line_parts(&nl(p), [0.0, 0.0, 720.0, 140.0]), "Tick label");
    assert_eq!(labels(json!({"min": -5, "max": 5, "labelEvery": 2})), ["\u{2212}4", "\u{2212}2", "0", "2", "4"]);
    assert_eq!(labels(json!({"min": 0, "max": 20, "labelEvery": 5})), ["0", "5", "10", "15", "20"]);
    assert_eq!(labels(json!({"min": 0, "max": 1, "step": 0.1, "labelEvery": 5})), ["0", "0.5", "1"]);
    assert_eq!(labels(json!({"min": 3, "max": 13, "labelEvery": 5})), ["5", "10"]);
    // Off the step grid: every other tick from the first.
    assert_eq!(labels(json!({"min": 0.5, "max": 5.5, "labelEvery": 2})), ["0.5", "2.5", "4.5"]);
    assert!(labels(json!({"labels": false})).is_empty());
    // Unlabelled ticks are shorter than labelled ones.
    let parts = number_line_parts(&nl(json!({"min": 0, "max": 4, "labelEvery": 2})), [0.0, 0.0, 720.0, 140.0]);
    let heights: Vec<f64> =
        parts.iter().filter_map(|p| if let Part::Line { a, b, name: "Tick", .. } = p { Some(b[1] - a[1]) } else { None }).collect();
    assert!(heights[0] > heights[1] && (heights[0] - heights[2]).abs() < 1e-9);
}

#[test]
fn a_step_that_does_not_divide_the_range_stops_before_max() {
    assert_eq!(nl(json!({"min": 0, "max": 1, "step": 0.3})).ticks(), [0.0, 0.3, 0.6, 0.9]);
    assert_eq!(nl(json!({"min": -1, "max": 1, "step": 0.25})).ticks().len(), 9);
    assert_eq!(nl(json!({"min": 0, "max": 100, "step": 10})).ticks().len(), 11);
}

#[test]
fn bad_number_line_settings_are_refused() {
    for (p, says) in [
        (json!({"min": 5, "max": 5}), "more than `min`"),
        (json!({"step": 0}), "more than 0"),
        (json!({"min": 0, "max": 1, "step": 2}), "bigger than"),
        (json!({"min": 0, "max": 1000, "step": 1}), "at most 200"),
        (json!({"labelEvery": 0}), "labelEvery"),
        (json!({"labelEvery": 1.5}), "labelEvery"),
        (json!({"arrows": "up"}), "arrows"),
        (json!({"points": [7]}), "off the line"),
        (json!({"jumps": [{"from": 0, "to": 9}]}), "off the line"),
        (json!({"jumps": [{"from": 2, "to": 2}]}), "somewhere"),
    ] {
        let e = NumberLine::from_params(&p).unwrap_err().to_string();
        assert!(e.contains(says), "{p}: {e}");
    }
}

#[test]
fn numbers_are_written_as_a_teacher_would() {
    assert_eq!(fmt(-0.0, 0), "0");
    assert_eq!(fmt(-2.5, 1), "\u{2212}2.5");
    assert_eq!(fmt(0.1 + 0.2, 2), "0.3");
    assert_eq!(fmt(3.0, 2), "3");
    assert_eq!(fmt(-1e-12, 3), "0");
    assert_eq!(decimals(0.25), 2);
    assert_eq!(decimals(-4.0), 0);
    assert_eq!(decimals(0.1 + 0.2), 1);
    assert_eq!(line_equation(2.0, 1.0), "y = 2x + 1");
    assert_eq!(line_equation(-1.0, 0.0), "y = \u{2212}x");
    assert_eq!(line_equation(1.0, -3.0), "y = x \u{2212} 3");
    assert_eq!(line_equation(0.5, -2.5), "y = 0.5x \u{2212} 2.5");
    assert_eq!(line_equation(0.0, -4.0), "y = \u{2212}4");
}

#[test]
fn a_straight_line_is_clipped_to_the_grid() {
    let c = |m, c| clip_line(m, c, -5.0, 5.0, -5.0, 5.0);
    assert_eq!(c(2.0, 1.0), Some(([-3.0, -5.0], [2.0, 5.0])));
    assert_eq!(c(0.5, 0.0), Some(([-5.0, -2.5], [5.0, 2.5])));
    assert_eq!(c(-1.0, 0.0), Some(([-5.0, 5.0], [5.0, -5.0])));
    assert_eq!(c(0.0, 3.0), Some(([-5.0, 3.0], [5.0, 3.0])));
    assert_eq!(c(0.0, 7.0), None);
    assert_eq!(c(1.0, 20.0), None);
    // Through a corner only: no line to draw.
    assert_eq!(c(1.0, 10.0), None);
}

#[test]
fn grid_cells_are_square_and_axes_cross_at_the_origin() {
    let g = grid(json!({"xMin": -2, "xMax": 8, "yMin": -3, "yMax": 3}));
    let rect = [50.0, 40.0, 800.0, 460.0];
    let parts = grid_parts(&g, rect);
    let (left, top, unit, _) = grid_frame(&g, rect);
    let vertical: Vec<f64> =
        parts.iter().filter_map(|p| if let Part::Line { a, b, name: "Gridline", .. } = p { (a[0] == b[0]).then_some(a[0]) } else { None }).collect();
    let horizontal: Vec<f64> =
        parts.iter().filter_map(|p| if let Part::Line { a, b, name: "Gridline", .. } = p { (a[1] == b[1]).then_some(a[1]) } else { None }).collect();
    assert_eq!((vertical.len(), horizontal.len()), (11, 7));
    for w in vertical.windows(2) {
        assert!((w[1] - w[0] - unit).abs() < 1e-9);
    }
    for w in horizontal.windows(2) {
        assert!(((w[0] - w[1]) - unit).abs() < 1e-9, "rows (drawn bottom up) must be as tall as columns are wide");
    }
    let axis =
        |n: &str| parts.iter().find_map(|p| if let Part::Line { a, b, name, .. } = p { (*name == n).then_some((*a, *b)) } else { None }).unwrap();
    let (x_axis, y_axis) = (axis("x-axis"), axis("y-axis"));
    assert!((y_axis.0[0] - (left + 2.0 * unit)).abs() < 1e-9, "y-axis at x = 0");
    assert!((x_axis.0[1] - (top + 3.0 * unit)).abs() < 1e-9, "x-axis at y = 0");
    // Inside the box.
    assert!(left >= rect[0] && left + 10.0 * unit <= rect[0] + rect[2] + 1e-6);
    assert!(top >= rect[1] && top + 6.0 * unit <= rect[1] + rect[3] + 1e-6);
    // Values on both axes, 0 once at the origin.
    assert_eq!(texts(&parts, "x value"), ["\u{2212}2", "\u{2212}1", "1", "2", "3", "4", "5", "6", "7", "8"]);
    assert_eq!(texts(&parts, "y value"), ["\u{2212}3", "\u{2212}2", "\u{2212}1", "1", "2", "3"]);
    assert_eq!(texts(&parts, "Origin"), ["0"]);
}

#[test]
fn grid_labels_every_n_and_axes_on_the_edge_when_zero_is_off_the_grid() {
    let g = grid(json!({"xMin": 0, "xMax": 10, "yMin": 0, "yMax": 20, "yStep": 2, "labelEvery": 2}));
    let parts = grid_parts(&g, [0.0, 0.0, 600.0, 600.0]);
    assert_eq!(texts(&parts, "x value"), ["2", "4", "6", "8", "10"]);
    assert_eq!(texts(&parts, "y value"), ["4", "8", "12", "16", "20"]);
    let g = grid(json!({"xMin": 2, "xMax": 6, "yMin": 1, "yMax": 5}));
    let rect = [0.0, 0.0, 500.0, 500.0];
    let parts = grid_parts(&g, rect);
    let (left, top, unit, _) = grid_frame(&g, rect);
    let y_axis = parts.iter().find_map(|p| if let Part::Line { a, name: "y-axis", .. } = p { Some(*a) } else { None }).unwrap();
    let x_axis = parts.iter().find_map(|p| if let Part::Line { a, name: "x-axis", .. } = p { Some(*a) } else { None }).unwrap();
    assert!((y_axis[0] - left).abs() < 1e-9 && (x_axis[1] - (top + 4.0 * unit)).abs() < 1e-9);
    assert!(texts(&parts, "Origin").is_empty());
    assert_eq!(texts(&parts, "x value"), ["2", "3", "4", "5", "6"]);
}

#[test]
fn the_plotted_line_and_points_land_on_their_coordinates() {
    let g = grid(json!({"points": [{"x": 2, "y": 3, "label": "A"}, [-4, -1, "B"]], "line": {"m": 2, "c": 1}}));
    let rect = [0.0, 0.0, 500.0, 500.0];
    let parts = grid_parts(&g, rect);
    let (left, top, unit, _) = grid_frame(&g, rect);
    let at = |x: f64, y: f64| [left + (x + 5.0) * unit, top + (5.0 - y) * unit];
    let dots: Vec<[f64; 2]> = parts.iter().filter_map(|p| if let Part::Dot { c, .. } = p { Some(*c) } else { None }).collect();
    assert_eq!(dots, [at(2.0, 3.0), at(-4.0, -1.0)]);
    let graph = parts.iter().find_map(|p| if let Part::Line { a, b, name: "Graph", .. } = p { Some((*a, *b)) } else { None }).unwrap();
    assert_eq!(graph, (at(-3.0, -5.0), at(2.0, 5.0)));
    assert_eq!(texts(&parts, "Equation"), ["y = 2x + 1"]);
    assert_eq!(texts(&parts, "Point label"), ["A", "B"]);
    let e = Grid::from_params(&json!({"points": [{"x": 6, "y": 0}]})).unwrap_err().to_string();
    assert!(e.contains("off the grid"), "{e}");
    let e = Grid::from_params(&json!({"xStep": 0.001})).unwrap_err().to_string();
    assert!(e.contains("at most 200"), "{e}");
}

#[test]
fn insert_number_line_adds_one_tagged_group_and_one_undo_removes_it() {
    let mut s = session();
    let before = top_level(&s).len();
    let r = s
        .execute(
            "insert.numberLine",
            &json!({"min": 0, "max": 10, "points": [{"at": 3, "label": "A"}], "jumps": [{"from": 3, "to": 7, "label": "+4"}]}),
        )
        .unwrap();
    let id = r["id"].as_u64().unwrap();
    let shapes = top_level(&s);
    assert_eq!(shapes.len(), before + 1);
    let g = shapes.last().unwrap();
    assert_eq!(u64::from(g.id.0), id);
    assert!(g.name.starts_with("Number Line"));
    assert!(g.descr.contains("from 0 to 10"), "{}", g.descr);
    let ShapeKind::Group { children, .. } = &g.kind else { panic!("not a group") };
    assert!(children.iter().any(|c| matches!(c.geom, Geom::Custom { .. })), "the jump is a curve");
    assert!(children.iter().filter(|c| c.name == "Tick").count() == 11);
    assert_eq!(s.doc().unwrap().selection.shapes, [g.id]);
    let p = s.execute("mathsDiagram.params", &json!({})).unwrap();
    assert_eq!(p["kind"], "numberLine");
    assert_eq!(p["params"]["max"], 10.0);
    assert_eq!(p["params"]["jumps"][0]["label"], "+4");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(top_level(&s).len(), before);
}

#[test]
fn redrawing_keeps_the_place_settings_and_a_move() {
    let mut s = session();
    let id = s.execute("insert.numberLine", &json!({"min": -5, "max": 5})).unwrap()["id"].as_u64().unwrap();
    s.execute("shape.insert", &json!({"preset": "rect", "rect": [10, 10, 50, 50]})).unwrap();
    // The teacher drags the number line 40 pt right and 30 pt down.
    let old = s.doc().unwrap().shape(ShapeId(id as u32)).unwrap().xfrm.unwrap();
    s.edit(|doc, sel| {
        let list = crate::shapes_mut(doc, sel).unwrap();
        let g = list.iter_mut().find(|x| u64::from(x.id.0) == id).unwrap();
        let x = g.xfrm.as_mut().unwrap();
        x.x += 40.0;
        x.y += 30.0;
        Ok(())
    })
    .unwrap();
    let new = s.execute("insert.numberLine", &json!({"id": id, "labelEvery": 5})).unwrap()["id"].as_u64().unwrap();
    let shapes = top_level(&s);
    let i = shapes.iter().position(|x| u64::from(x.id.0) == new).unwrap();
    assert_eq!(i, shapes.len() - 2, "stays under the rectangle drawn after it");
    assert_eq!(new, id, "the same object, redrawn");
    assert_eq!(shapes.iter().filter(|x| diagram_params(x).is_some()).count(), 1, "the old drawing is gone");
    let (_, params) = diagram_params(&shapes[i]).unwrap();
    assert_eq!((params["min"].as_f64(), params["labelEvery"].as_u64()), (Some(-5.0), Some(5)));
    let now = shapes[i].xfrm.unwrap();
    assert!((now.x - (old.x + 40.0)).abs() < 0.5 && (now.y - (old.y + 30.0)).abs() < 0.5, "{old:?} → {now:?}");
    assert!(s.execute("insert.coordinateGrid", &json!({"id": new})).unwrap_err().to_string().contains("not a coordinate grid"));
}

#[test]
fn a_grid_saves_to_pptx_as_plain_shapes_and_can_be_redrawn_after_reopening() {
    let mut s = session();
    let id = s
        .execute(
            "insert.coordinateGrid",
            &json!({"xMin": -4, "xMax": 4, "yMin": -3, "yMax": 3, "points": [{"x": 1, "y": 2, "label": "P"}], "line": {"m": -1, "c": 1}}),
        )
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    let bytes = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
    let back = deckcraft_pptx::import(&bytes).unwrap();
    let slide = s.doc().unwrap().selection.slide;
    let g = back.slides[slide].shapes.iter().find(|x| x.name.starts_with("Coordinate Grid")).expect("the grid comes back");
    let ShapeKind::Group { children, .. } = &g.kind else { panic!("not a group") };
    // Only lines, ellipses and text boxes: nothing PowerPoint can't draw.
    for c in children {
        let ok = matches!(c.geom.preset_name(), Some("line" | "ellipse")) || c.text_box;
        assert!(ok, "{}: {:?}", c.name, c.geom);
    }
    assert!(children.iter().any(|c| c.text.as_ref().is_some_and(|t| t.paragraphs[0].text() == "y = \u{2212}x + 1")));
    let (kind, params) = diagram_params(g).expect("settings survive the save");
    assert_eq!(kind, "coordinateGrid");
    assert_eq!(params["line"]["m"], -1.0);
    assert!(g.descr.contains("Coordinate grid"), "alt text: {}", g.descr);
    // Reopened, it redraws with a new setting and keeps the rest.
    let gid = g.id;
    s.active_mut().unwrap().doc = Arc::new(back);
    let new = s.execute("insert.coordinateGrid", &json!({"id": gid.0, "gridlines": false})).unwrap();
    let p = s.execute("mathsDiagram.params", &json!({"id": new["id"]})).unwrap();
    assert_eq!((p["params"]["gridlines"].as_bool(), p["params"]["points"][0]["label"].as_str()), (Some(false), Some("P")));
    let _ = id;
}

#[test]
fn an_upper_cased_tag_from_powerpoint_still_reads() {
    let mut s = session();
    s.execute("insert.numberLine", &json!({})).unwrap();
    let mut g = top_level(&s).last().unwrap().clone();
    g.tags = g.tags.into_iter().map(|(k, v)| (k.to_uppercase(), v)).collect();
    assert_eq!(diagram_params(&g).unwrap().0, "numberLine");
    g.tags.clear();
    assert!(diagram_params(&g).is_none());
}

#[test]
fn dialog_lists_read_and_write_back() {
    assert_eq!(parse_number(" \u{2212}3 "), Some(-3.0));
    assert_eq!(parse_number("-3/2"), Some(-1.5));
    assert_eq!(parse_number("1/0"), None);
    assert_eq!(parse_number("x"), None);
    let marks = parse_marks("3, 7.5 B, -2 C").unwrap();
    assert_eq!(marks, [json!({"at": 3.0, "label": ""}), json!({"at": 7.5, "label": "B"}), json!({"at": -2.0, "label": "C"})]);
    assert_eq!(marks_text(&json!({"points": marks})), "3, 7.5 B, -2 C");
    assert!(parse_marks("A 3").is_err());
    let jumps = parse_jumps("3 to 8 +5, 8 to 14").unwrap();
    assert_eq!(jumps, [json!({"from": 3.0, "to": 8.0, "label": "+5"}), json!({"from": 8.0, "to": 14.0, "label": ""})]);
    assert_eq!(jumps_text(&json!({"jumps": jumps})), "3 to 8 +5, 8 to 14");
    assert!(parse_jumps("3 8").is_err());
    let pts = parse_grid_points("(2, 3) A; (\u{2212}4, -1) B (0,0)").unwrap();
    assert_eq!(
        pts,
        [json!({"x": 2.0, "y": 3.0, "label": "A"}), json!({"x": -4.0, "y": -1.0, "label": "B"}), json!({"x": 0.0, "y": 0.0, "label": ""})]
    );
    assert_eq!(grid_points_text(&json!({"points": pts})), "(2, 3) A; (-4, -1) B; (0, 0)");
    assert!(parse_grid_points("2, 3").is_err());
    assert!(parse_grid_points("").unwrap().is_empty());
}

#[test]
fn a_vanishingly_small_step_is_refused_not_a_crash() {
    for p in [json!({"xMin": -5, "xMax": 5, "xStep": 1e-20}), json!({"yMin": -5, "yMax": 5, "yStep": 1e-300})] {
        assert!(Grid::from_params(&p).is_err(), "{p}");
    }
    assert!(NumberLine::from_params(&json!({"min": -5, "max": 5, "step": 1e-30})).is_err());
}

#[test]
fn updating_a_diagram_keeps_its_id_so_animations_stay_attached() {
    let mut s = session();
    for (cmd, change) in [("insert.numberLine", json!({"max": 8})), ("insert.coordinateGrid", json!({"xMax": 8}))] {
        let id = s.execute(cmd, &json!({})).unwrap()["id"].as_u64().unwrap();
        let mut p = change.clone();
        p["id"] = json!(id);
        let again = s.execute(cmd, &p).unwrap()["id"].as_u64().unwrap();
        assert_eq!(again, id, "{cmd}");
    }
}
