//! Size, position and accessible descriptions of the selected shapes.

use craft::behavior::Mixed;
use craft::i18n::Word;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::form::Field;
use craft::ui::pickers::Select;
use craft::ui::runtime::env::{LengthUnits, UnitKind};
use craft::ui::sections::Section;
use craft::ui::text::{AltText, AltTextField, NumberField, StepArrows};
use deckcraft_geom::Unit;
use egui::Ui;
use serde_json::json;

use crate::SlideApp;
use crate::panels::run;

/// Shows size, rotation, scale, position and alt text in the user's measurement units.
pub(super) fn tab(app: &mut SlideApp, ui: &mut Ui, sh: &deckcraft_model::Shape, uid: u64) {
    let Some(state) = app.session.active() else { return };
    let selected = state.selected_shapes();
    let single = selected.len() == 1;
    let x = deckcraft_engine::cmd::xfrm_of(&state.doc, &state.selection, sh);
    // Agreement is independent: [a, b] and [true, true] must keep the shared decorative flag.
    let text = if selected.iter().all(|shape| shape.descr == sh.descr) { Mixed::Same(sh.descr.clone()) } else { Mixed::Mixed };
    let decorative = if selected.iter().all(|shape| shape.decorative == sh.decorative) { Mixed::Same(sh.decorative) } else { Mixed::Mixed };
    let alt = AltText::parts(text, decorative);
    let lengths = lengths(app);
    let (base_w, base_h) = *app.format_pane.scale_base.entry((uid, sh.id.0)).or_insert((x.w, x.h));
    let locked = lock_aspect(app, sh, uid);

    Section::fixed(Word::plain(tl!("Size"))).id_salt((uid, sh.id.0, "size")).show(ui, |ui, _| {
        for (label, value, key) in [("Height", x.h, "h"), ("Width", x.w, "w")] {
            if let Some(value) = number(ui, label, value, Some(lengths), UnitKind::Points, true) {
                let mut params = json!({key: value});
                if locked {
                    params["lockAspect"] = json!(true);
                }
                run(app, "shape.resize", params);
            }
        }
        if let Some(value) = number(ui, "Rotation", x.rot, None, UnitKind::Degrees, true) {
            run(app, "shape.rotate", json!({"deg": value}));
        }
        for (label, value, base, key) in [("Scale Height", x.h, base_h, "h"), ("Scale Width", x.w, base_w, "w")] {
            let percent = if base > 0.0 { value / base * 100.0 } else { 100.0 };
            if let Some(value) = number(ui, label, percent, None, UnitKind::Percent, single) {
                let mut params = json!({key: base * value / 100.0});
                if locked {
                    params["lockAspect"] = json!(true);
                }
                run(app, "shape.sizePosition", params);
            }
        }
        if let Some(value) = Checkbox::new(Bind::given(locked)).label(Word::plain(tl!("Lock aspect ratio"))).show(ui).events.committed() {
            app.format_pane.lock_aspect.insert((uid, sh.id.0), *value);
        }
    });
    Section::fixed(Word::plain(tl!("Position"))).id_salt((uid, sh.id.0, "position")).show(ui, |ui, _| {
        // PowerPoint's order: Horizontal position, From, Vertical position, From.
        let (centre_x, centre_y) = app.format_pane.centre_origin;
        let rows = [("Horizontal position", x.x, x.w, centre_x, "x", "from-x"), ("Vertical position", x.y, x.h, centre_y, "y", "from-y")];
        for (axis, (label, start, extent, centred, key, salt)) in rows.into_iter().enumerate() {
            let offset = if single && centred { extent / 2.0 } else { 0.0 };
            if let Some(value) = number(ui, label, start + offset, Some(lengths), UnitKind::Points, true) {
                run(app, "shape.move", json!({key: value - offset}));
            }
            if let Some(value) = from_field(ui, salt, single && centred, single) {
                if axis == 0 {
                    app.format_pane.centre_origin.0 = value;
                } else {
                    app.format_pane.centre_origin.1 = value;
                }
            }
        }
    });
    if super::text_box::has_text_box(sh) {
        super::text_box::section(app, ui, sh, "size");
    }
    Section::fixed(Word::plain(tl!("Alt Text"))).id_salt((uid, sh.id.0, "altText")).show(ui, |ui, _| {
        if let Some(value) = AltTextField::new(Word::plain(tl!("Alt text")), Bind::given(alt.clone())).show(ui).events.committed() {
            let mut params = json!({});
            if let Mixed::Same(text) = &value.text {
                params["text"] = json!(text);
            }
            if let Mixed::Same(decorative) = value.decorative {
                params["decorative"] = json!(decorative);
            }
            // PLAN: plan error: dialogs-w12 must preserve omitted shape.altText parts; shell-w9 owns the mixed-selection regression.
            run(app, "shape.altText", params);
        }
    });
}

/// Lock aspect ratio for this shape: what the user ticked, else PowerPoint's default (ticked for
/// a picture, clear for other shapes).
pub(super) fn lock_aspect(app: &SlideApp, sh: &deckcraft_model::Shape, uid: u64) -> bool {
    app.format_pane.lock_aspect.get(&(uid, sh.id.0)).copied().unwrap_or(matches!(sh.kind, deckcraft_model::ShapeKind::Picture { .. }))
}

/// Lengths in the pane: stored in points, shown in the user's measurement unit.
pub(super) fn lengths(app: &SlideApp) -> LengthUnits {
    let shown = match app.session.prefs.units {
        Unit::Inches => UnitKind::Inches,
        Unit::Centimeters => UnitKind::Centimetres,
        Unit::Points => UnitKind::Points,
        Unit::Pixels => UnitKind::Pixels,
    };
    LengthUnits::new(UnitKind::Points, shown, 96.0)
}

/// A From list (Top Left Corner or Center) under one position row.
fn from_field(ui: &mut Ui, salt: &'static str, centred: bool, enabled: bool) -> Option<bool> {
    let entries = [Entry::new(false, Word::plain(tl!("Top Left Corner"))), Entry::new(true, Word::plain(tl!("Center")))];
    let mut origin = Field::new(Word::plain(tl!("From")))
        .enabled(enabled)
        .id_salt(salt)
        .show(ui, |ui, _| Select::new(Word::plain("From"), Bind::given(centred), &entries).id_salt(salt).show(ui));
    origin.settle(|_, out| out.events.committed().copied()).flatten()
}

pub(super) fn number(ui: &mut Ui, label: &'static str, value: f64, lengths: Option<LengthUnits>, unit: UnitKind, enabled: bool) -> Option<f64> {
    let mut output = Field::new(Word::plain(label)).enabled(enabled).show(ui, |ui, _| {
        let binding = Bind::given(Some(value));
        let field = match lengths {
            Some(lengths) => NumberField::length(Word::plain(label), binding, lengths),
            None => NumberField::new(Word::plain(label), binding).unit_kind(unit),
        };
        field.step_arrows(StepArrows::Trailing).show(ui)
    });
    output.settle(|_, out| out.events.committed().copied().flatten()).flatten()
}
