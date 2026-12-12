//! The Graph dialog (Insert ▸ Maths ▸ Graph): type `y = f(x)`, choose the axes, see the curve as
//! you type, and Insert (or Update the selected graph). The drawing is `insert.functionGraph`.

use egui::{Color32, Pos2, Sense, Stroke, Ui, vec2};
use serde_json::{Value, json};

use super::{Dialog, buttons_if};
use crate::SlideApp;
use crate::theme::{self, Tokens};

pub(crate) const ID: &str = "functionGraph";

const EXAMPLES: [(&str, &str); 6] = [
    ("Straight line", "y = 2x + 1"),
    ("Quadratic", "y = x^2 - 3x + 2"),
    ("Cubic", "y = x^3 - 4x"),
    ("Reciprocal", "y = 1/x"),
    ("Exponential", "y = 2^x"),
    ("Sine", "y = sin(x)"),
];

/// The four window fields, in maths units, when they all read as numbers.
fn window(d: &mut Dialog) -> Option<deckcraft_engine::plot::Window> {
    let n = |d: &mut Dialog, k: &str| d.get(k, "").trim().replace('\u{2212}', "-").parse::<f64>().ok();
    let w = deckcraft_engine::plot::Window { x_min: n(d, "xMin")?, x_max: n(d, "xMax")?, y_min: n(d, "yMin")?, y_max: n(d, "yMax")? };
    w.is_valid().then_some(w)
}

fn uses_trig(text: &str) -> bool {
    let t = text.to_lowercase();
    ["sin", "cos", "tan"].iter().any(|f| t.contains(f))
}

fn set_window(d: &mut Dialog, w: [f64; 4]) {
    for (k, v) in ["xMin", "xMax", "yMin", "yMax"].iter().zip(w) {
        d.fields.insert((*k).into(), format!("{v}"));
    }
}

pub(super) fn dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    use deckcraft_engine::plot;
    let t = Tokens::get(ui.ctx());
    ui.set_min_width(460.0);
    if !d.fields.contains_key("started") {
        d.fields.insert("started".into(), "1".into());
        set_window(d, [-5.0, 5.0, -5.0, 5.0]);
        // A graph is selected: open on it, and Update redraws it in place.
        if let Ok(v) = app.session.execute("functionGraph.source", &json!({}))
            && let Some(f) = v.get("function").and_then(Value::as_str)
        {
            d.fields.insert("function".into(), f.to_string());
            let g = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            set_window(d, [g("xMin"), g("xMax"), g("yMin"), g("yMax")]);
            d.fields.insert("editing".into(), "1".into());
            d.fields.insert("trig".into(), if uses_trig(f) { "1" } else { "0" }.into());
        }
    }
    let editing = d.fields.contains_key("editing");

    // Typing.
    let mut text = d.get("function", "");
    let id = egui::Id::unique("function-graph-text");
    ui.horizontal(|ui| {
        let l = ui.add_sized(vec2(70.0, 24.0), egui::Label::new(egui::RichText::new("Function").font(theme::bold(13.0))));
        let field = ui
            .add(egui::TextEdit::singleline(&mut text).id(id).hint_text("e.g. y = x^2 - 3x + 2").desired_width(f32::INFINITY).font(theme::font(17.0)))
            .labelled_by(l.id);
        if !d.fields.contains_key("focused") {
            field.request_focus();
            d.fields.insert("focused".into(), "1".into());
        }
    });
    // Moving to or from a trig function swaps the window for the usual one, once.
    let trig_now = uses_trig(&text);
    if (d.get("trig", "0") == "1") != trig_now {
        set_window(d, if trig_now { [0.0, 360.0, -2.0, 2.0] } else { [-5.0, 5.0, -5.0, 5.0] });
        d.fields.insert("trig".into(), if trig_now { "1" } else { "0" }.into());
    }

    // The window.
    ui.add_space(6.0);
    for (axis, lo, hi) in [("x from", "xMin", "xMax"), ("y from", "yMin", "yMax")] {
        ui.horizontal(|ui| {
            let l = ui.add_sized(vec2(70.0, 20.0), egui::Label::new(axis));
            let mut a = d.get(lo, "");
            ui.add(egui::TextEdit::singleline(&mut a).desired_width(70.0)).labelled_by(l.id);
            let to = ui.label("to");
            let mut b = d.get(hi, "");
            ui.add(egui::TextEdit::singleline(&mut b).desired_width(70.0)).labelled_by(to.id);
            d.fields.insert(lo.into(), a);
            d.fields.insert(hi.into(), b);
        });
    }
    if trig_now {
        ui.label(egui::RichText::new("sin, cos and tan use degrees.").size(12.0).color(t.text_dim));
    }

    // What the graph will look like.
    ui.add_space(6.0);
    let parsed = if text.trim().is_empty() { None } else { Some(plot::parse(&text)) };
    let w = window(d);
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 220.0), Sense::hover());
    let painter = ui.painter().with_clip_rect(area);
    painter.rect(area, 8.0, t.field_bg, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let inner = area.shrink(10.0);
    let mut message = None;
    match (&parsed, w) {
        (None, _) => message = Some("Type a function of x, or try one below".to_string()),
        (Some(Err(e)), _) => message = Some(e.0.clone()),
        (_, None) => message = Some("Each axis needs its smallest value below its largest".to_string()),
        (Some(Ok(e)), Some(w)) => {
            let to = |q: [f64; 2]| {
                Pos2::new(
                    inner.left() + ((q[0] - w.x_min) / (w.x_max - w.x_min)) as f32 * inner.width(),
                    inner.top() + ((w.y_max - q[1]) / (w.y_max - w.y_min)) as f32 * inner.height(),
                )
            };
            let axis = Stroke::new(1.0, t.text_faint);
            if w.y_min <= 0.0 && 0.0 <= w.y_max {
                painter.line_segment([to([w.x_min, 0.0]), to([w.x_max, 0.0])], axis);
            }
            if w.x_min <= 0.0 && 0.0 <= w.x_max {
                painter.line_segment([to([0.0, w.y_min]), to([0.0, w.y_max])], axis);
            }
            let pieces = plot::sample(e, w);
            if pieces.is_empty() {
                message = Some("Nothing of this graph is inside these axes".to_string());
            }
            for p in pieces {
                painter.add(egui::Shape::line(p.into_iter().map(to).collect(), Stroke::new(2.0, Color32::from_rgb(0x25, 0x63, 0xEB))));
            }
        }
    }
    // What is wrong (or what to do) is said under the preview, where a screen reader finds it too.
    ui.add_space(4.0);
    match &message {
        Some(m) => ui.label(egui::RichText::new(m).size(12.5).color(t.text_dim)),
        None => ui.label(
            egui::RichText::new(if editing { "Change it, then click Update." } else { "Looks right? Click Insert to put it on the slide." })
                .size(12.5)
                .color(t.text_dim),
        ),
    };

    if text.trim().is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("Try one:").size(12.0).color(t.text_dim));
            for (name, typed) in EXAMPLES {
                if ui.small_button(name).clicked() {
                    text = typed.to_string();
                }
            }
        });
    }
    d.fields.insert("function".into(), text.clone());

    let ready = matches!(parsed, Some(Ok(_))) && w.is_some();
    let (ok, cancel) = buttons_if(ui, if editing { "Update" } else { "Insert" }, ready);
    if ok && let Some(w) = w {
        let r = app.run(
            "insert.functionGraph",
            json!({"function": text, "xMin": w.x_min, "xMax": w.x_max, "yMin": w.y_min, "yMax": w.y_max, "replace": editing}),
        );
        return r.is_ok();
    }
    cancel
}
