//! Number Line and Coordinate Grid: the settings of `insert.numberLine` and
//! `insert.coordinateGrid`. With one of them selected, the dialog opens on its settings and
//! redraws it in place (Update) instead of adding another.

use deckcraft_engine::cmd::maths_diagram::{self as md, COORDINATE_GRID, NUMBER_LINE};
use egui::Ui;
use serde_json::{Value, json};

use super::{Dialog, buttons_if, check, field};
use crate::SlideApp;
use crate::theme::Tokens;

/// The selected number line or grid of `kind`: its id and settings.
fn selected(app: &SlideApp, kind: &str) -> Option<(u64, Value)> {
    let st = app.session.active()?;
    let [id] = st.selection.shapes[..] else { return None };
    let (k, params) = md::diagram_params(st.shape(id)?)?;
    (k == kind).then(|| (u64::from(id.0), params))
}

/// Fill the fields from the selected diagram, once, when the dialog opens.
fn prefill(app: &SlideApp, d: &mut Dialog, kind: &str) {
    if d.fields.contains_key("opened") {
        return;
    }
    d.fields.insert("opened".into(), "1".into());
    let Some((id, p)) = selected(app, kind) else { return };
    d.fields.insert("id".into(), id.to_string());
    let num = |k: &str| p.get(k).and_then(Value::as_f64).map(md::number_text).unwrap_or_default();
    let flag = |k: &str| if p.get(k).and_then(Value::as_bool).unwrap_or(true) { "1" } else { "0" }.to_string();
    let keys: &[&str] =
        if kind == NUMBER_LINE { &["min", "max", "step", "labelEvery"] } else { &["xMin", "xMax", "yMin", "yMax", "xStep", "yStep", "labelEvery"] };
    for k in keys {
        d.fields.insert((*k).into(), num(k));
    }
    if kind == NUMBER_LINE {
        d.fields.insert("labels".into(), flag("labels"));
        d.fields.insert("arrows".into(), p.get("arrows").and_then(Value::as_str).unwrap_or("both").into());
        d.fields.insert("points".into(), md::marks_text(&p));
        d.fields.insert("jumps".into(), md::jumps_text(&p));
    } else {
        for k in ["gridlines", "axisLabels", "lineLabel"] {
            d.fields.insert(k.into(), flag(k));
        }
        d.fields.insert("points".into(), md::grid_points_text(&p));
        let line = p.get("line").filter(|l| l.is_object());
        let part = |k: &str| line.and_then(|l| l.get(k)).and_then(Value::as_f64).map(md::number_text).unwrap_or_default();
        d.fields.insert("m".into(), part("m"));
        d.fields.insert("c".into(), part("c"));
    }
}

/// The number in field `key`, named `what` in the message when it isn't one.
fn number(d: &mut Dialog, key: &str, default: &str, what: &str) -> Result<f64, String> {
    let text = d.get(key, default);
    md::parse_number(&text).ok_or_else(|| format!("{what} must be a number"))
}

fn hint(ui: &mut Ui, text: &str) {
    let t = Tokens::get(ui.ctx());
    ui.label(egui::RichText::new(text).size(11.0).color(t.text_dim));
}

/// Insert or update; shows the error and stays open when the settings are refused.
fn finish(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog, cmd: &str, params: Result<Value, String>) -> bool {
    let editing = d.fields.get("id").is_some_and(|v| !v.is_empty());
    let (ok, cancel) = buttons_if(ui, if editing { "Update" } else { "Insert" }, true);
    if ok {
        let run = params.and_then(|mut p| {
            if let Some(id) = d.fields.get("id").and_then(|v| v.parse::<u64>().ok()) {
                p["id"] = json!(id);
            }
            app.run(cmd, p)
        });
        match run {
            Ok(_) => return true,
            Err(e) => {
                d.fields.insert("error".into(), e);
            }
        }
    }
    if let Some(e) = d.fields.get("error").filter(|e| !e.is_empty()) {
        ui.colored_label(egui::Color32::from_rgb(200, 60, 60), e);
    }
    cancel
}

pub(super) fn number_line_dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    prefill(app, d, NUMBER_LINE);
    ui.set_min_width(420.0);
    field(ui, d, "From:", "min", "-5");
    field(ui, d, "To:", "max", "5");
    field(ui, d, "Step:", "step", "1");
    field(ui, d, "Number every:", "labelEvery", "1");
    hint(ui, "Every tick has its number with 1; 2 numbers every other tick, counting from 0.");
    let labels = check(ui, d, "Show the numbers", "labels", true);
    ui.horizontal(|ui| {
        ui.label("Arrows:");
        let current = d.get("arrows", "both");
        for (v, label) in [("both", "Both ends"), ("right", "Right end"), ("none", "None")] {
            if ui.selectable_label(current == v, label).clicked() {
                d.fields.insert("arrows".into(), v.into());
            }
        }
    });
    field(ui, d, "Points:", "points", "");
    hint(ui, "Values to mark, each with an optional label: 3 A, 7.5 B");
    field(ui, d, "Jumps:", "jumps", "");
    hint(ui, "Hops along the line, each with an optional label: 3 to 8 +5, 8 to 14");
    let params = (|| -> Result<Value, String> {
        let every = number(d, "labelEvery", "1", "Number every")?;
        Ok(json!({
            "min": number(d, "min", "-5", "From")?,
            "max": number(d, "max", "5", "To")?,
            "step": number(d, "step", "1", "Step")?,
            "labelEvery": every,
            "labels": labels,
            "arrows": d.get("arrows", "both"),
            "points": md::parse_marks(&d.get("points", ""))?,
            "jumps": md::parse_jumps(&d.get("jumps", ""))?,
        }))
    })();
    finish(app, ui, d, "insert.numberLine", params)
}

pub(super) fn grid_dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    prefill(app, d, COORDINATE_GRID);
    ui.set_min_width(420.0);
    field(ui, d, "x from:", "xMin", "-5");
    field(ui, d, "x to:", "xMax", "5");
    field(ui, d, "y from:", "yMin", "-5");
    field(ui, d, "y to:", "yMax", "5");
    field(ui, d, "x step:", "xStep", "1");
    field(ui, d, "y step:", "yStep", "1");
    field(ui, d, "Number every:", "labelEvery", "1");
    let gridlines = check(ui, d, "Gridlines", "gridlines", true);
    let axis_labels = check(ui, d, "Label the axes x and y", "axisLabels", true);
    field(ui, d, "Points:", "points", "");
    hint(ui, "Each as (x, y) with an optional label: (2, 3) A; (-4, -1) B");
    ui.label("Line y = mx + c:");
    field(ui, d, "Gradient m:", "m", "");
    field(ui, d, "Intercept c:", "c", "");
    let line_label = check(ui, d, "Write the equation beside the line", "lineLabel", true);
    hint(ui, "Leave m and c empty for no line.");
    let params = (|| -> Result<Value, String> {
        let (m, c) = (d.get("m", ""), d.get("c", ""));
        let line = if m.trim().is_empty() && c.trim().is_empty() {
            Value::Null
        } else {
            let m = if m.trim().is_empty() { 0.0 } else { md::parse_number(&m).ok_or("Gradient m must be a number")? };
            let c = if c.trim().is_empty() { 0.0 } else { md::parse_number(&c).ok_or("Intercept c must be a number")? };
            json!({"m": m, "c": c})
        };
        Ok(json!({
            "xMin": number(d, "xMin", "-5", "x from")?,
            "xMax": number(d, "xMax", "5", "x to")?,
            "yMin": number(d, "yMin", "-5", "y from")?,
            "yMax": number(d, "yMax", "5", "y to")?,
            "xStep": number(d, "xStep", "1", "x step")?,
            "yStep": number(d, "yStep", "1", "y step")?,
            "labelEvery": number(d, "labelEvery", "1", "Number every")?,
            "gridlines": gridlines,
            "axisLabels": axis_labels,
            "points": md::parse_grid_points(&d.get("points", ""))?,
            "line": line,
            "lineLabel": line_label,
        }))
    })();
    finish(app, ui, d, "insert.coordinateGrid", params)
}
