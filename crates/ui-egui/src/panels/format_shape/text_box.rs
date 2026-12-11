//! The Text Box section, shown on both Text Options and Size & Properties as in PowerPoint for
//! Mac: Vertical alignment, the three autofit choices, the four margins in the user's units,
//! Wrap text in shape and Columns. Rows show the body as drawn (inherited values included).

use craft::i18n::Word;
use craft::ui::buttons::Button;
use craft::ui::contract::{FieldLayout, Props as _, Show as _, ShowContainer as _};
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::runtime::env::UnitKind;
use craft::ui::sections::Section;
use deckcraft_model::text::{Anchor, AutoFit, BodyProps};
use deckcraft_model::{Shape, ShapeKind};
use egui::Ui;
use serde_json::json;

use super::{checkbox, radios, select, size};
use crate::SlideApp;
use crate::panels::run;

/// PowerPoint for Mac's Vertical alignment list, in its order: the value is (anchor, centred).
pub(super) const VERTICAL_ALIGNMENTS: [(&str, &str, &str, bool); 6] = [
    ("Top", "top", "top", false),
    ("Middle", "middle", "middle", false),
    ("Bottom", "bottom", "bottom", false),
    ("Top Centered", "topCentered", "top", true),
    ("Middle Centered", "middleCentered", "middle", true),
    ("Bottom Centered", "bottomCentered", "bottom", true),
];

/// The Vertical alignment entry that shows a body's anchor and `anchorCtr`.
pub(super) fn vertical_alignment_of(body: &BodyProps) -> &'static str {
    let anchor = match body.anchor.unwrap_or(Anchor::Top) {
        Anchor::Top | Anchor::Justified | Anchor::Distributed => "top",
        Anchor::Middle => "middle",
        Anchor::Bottom => "bottom",
    };
    let centred = body.anchor_ctr.unwrap_or(false);
    VERTICAL_ALIGNMENTS.iter().find(|(_, _, a, c)| *a == anchor && *c == centred).map_or("top", |(_, key, _, _)| key)
}

/// Whether PowerPoint shows a Text Box section for this kind of object.
pub(super) fn has_text_box(sh: &Shape) -> bool {
    matches!(sh.kind, ShapeKind::Shape)
}

/// The drawn body of the shape, as the pane shows it.
fn drawn_body(app: &SlideApp, sh: &Shape) -> BodyProps {
    match app.session.active() {
        Some(state) => deckcraft_engine::cmd::text::resolved_body(state, sh),
        None => sh.text.as_ref().map(|text| text.body.clone()).unwrap_or_default(),
    }
}

pub(super) fn section(app: &mut SlideApp, ui: &mut Ui, sh: &Shape, salt: &'static str) {
    let body = drawn_body(app, sh);
    let lengths = size::lengths(app);
    Section::fixed(Word::plain(tl!("Text Box"))).id_salt((salt, "text-box")).show(ui, |ui, _| {
        let items: Vec<(&'static str, &str)> = VERTICAL_ALIGNMENTS.iter().map(|(name, key, _, _)| (*name, *key)).collect();
        let picked = select(ui, "Vertical alignment", vertical_alignment_of(&body), &items);
        if let Some((_, _, anchor, centred)) = picked.and_then(|picked| VERTICAL_ALIGNMENTS.iter().find(|(_, key, _, _)| *key == picked)) {
            run(app, "format.anchor", json!({"anchor": anchor, "centered": centred}));
        }
        let autofit = match body.autofit {
            Some(AutoFit::Shrink { .. }) => "shrink",
            Some(AutoFit::Shape) => "resize",
            _ => "none",
        };
        if let Some(mode) = radios(
            ui,
            "Autofit",
            autofit,
            &[("Do not Autofit", "none"), ("Shrink text on overflow", "shrink"), ("Resize shape to fit text", "resize")],
        ) {
            run(app, "format.autofit", json!({"mode": mode}));
        }
        for (label, key, value) in [
            ("Left margin", "left", body.inset_l.unwrap_or(7.2)),
            ("Right margin", "right", body.inset_r.unwrap_or(7.2)),
            ("Top margin", "top", body.inset_t.unwrap_or(3.6)),
            ("Bottom margin", "bottom", body.inset_b.unwrap_or(3.6)),
        ] {
            if let Some(value) = size::number(ui, label, value, Some(lengths), UnitKind::Points, true) {
                run(app, "format.margins", json!({key: value.max(0.0)}));
            }
        }
        if let Some(wrap) = checkbox(ui, tl!("Wrap text in shape"), body.wrap.unwrap_or(true)) {
            run(app, "format.wrap", json!({"on": wrap}));
        }
        columns(app, ui);
    });
}

fn columns(app: &mut SlideApp, ui: &mut Ui) {
    let mut columns = Field::new(Word::plain(tl!("Columns"))).layout(FieldLayout::Beside).show(ui, |ui, _| {
        let mut row = Row::new().wrap(true).show(ui, |ui, _| {
            let mut picked = None;
            for count in 1..=3 {
                if Button::new(count.to_string()).show(ui).clicked() {
                    picked = Some(count);
                }
            }
            (picked, Button::new(Word::plain(tl!("Columns…"))).show(ui).clicked())
        });
        row.settle(|_, output| *output)
    });
    if let Some((count, dialog)) = columns.settle(|_, output| *output).flatten() {
        if let Some(count) = count {
            run(app, "format.columns", json!({"count": count, "spacing": 18}));
        }
        if dialog {
            app.open_dialog("columns", json!({}));
        }
    }
}
