//! The Mac-style ribbon's finishing touches the framework's ribbon look has no setting for yet, as the design system
//! (`docs/design/design-system.md`, "Tabs" and "Ribbon") draws them: the shown tab as a white raised pill in place of
//! the sliding underline, and the group row as a floating card (a hairline and a soft shadow) without rules between
//! its groups.
//!
//! Both are painted from the theme's own tokens around the framework's ribbon (`craft::menu::Ribbon`), so every theme
//! and both modes apply. When craft-libs gains a pill tab look and a rule-free card for `RibbonLook`, this module
//! should give way to those settings.

use craft::menu::RibbonOutput;
use craft::ui::runtime::env::Env;
use egui::{Color32, CornerRadius, LayerId, Order, Rect, Shape, Stroke, StrokeKind, Ui, layers::ShapeIdx};

/// The underline's height the ribbon look asks the strip for (`RibbonLook::tabs`); the pill covers that band.
pub(super) const UNDERLINE: u8 = 1;

fn color(c: craft::theme::Rgba) -> Color32 {
    let [r, g, b, a] = c.0;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Slots under the ribbon, reserved before it shows: the card's shadow and hairline, and the shown tab's pill.
pub(super) struct Slots {
    card: ShapeIdx,
    pill: ShapeIdx,
}

/// Reserves the [`Slots`] before the ribbon paints, so what goes in them lies under its parts.
pub(super) fn reserve(ui: &Ui) -> Slots {
    Slots { card: ui.painter().add(Shape::Noop), pill: ui.painter().add(Shape::Noop) }
}

/// The card's shadow: the design system's "raised" elevation, as the old ribbon card cast it.
const CARD_SHADOW: (i8, u8) = (4, 18);
/// The shown tab's pill shadow: a lighter lift.
const PILL_SHADOW: (i8, u8) = (1, 6);

fn shadow(rect: Rect, radius: CornerRadius, (y, blur): (i8, u8), color: Color32) -> Shape {
    egui::epaint::Shadow { offset: [0, y], blur, spread: 0, color }.as_shape(rect, radius).into()
}

/// The card the framework paints for a ribbon whose strip is `row` and whose room is `room`: a regular pad in from the
/// room's sides and foot and a tight gap under the strip (`craft::menu::Ribbon`'s card region).
pub(super) fn card_rect(row: Rect, room: Rect, pad: f32, gap: f32) -> Rect {
    Rect::from_min_max(egui::pos2(room.left() + pad, row.bottom() + gap), egui::pos2(room.right() - pad, room.bottom() - pad))
}

/// The pill behind a tab whose box is `tab` in a strip whose row is `row`: the tab's width, standing clear of the
/// row's foot (where the strip's underline runs) and as far from its top.
pub(super) fn pill_rect(tab: Rect, row: Rect) -> Rect {
    let inset = f32::from(UNDERLINE) + 1.0;
    Rect::from_x_y_ranges(tab.x_range(), (row.top() + inset)..=(row.bottom() - inset))
}

/// Paints the shown tab's pill into `slot` and covers what the Mac-style look leaves out: the strip's underline and the
/// rules between the card's groups.
///
/// `room` is the ribbon's whole rect this pass and `open` whether its group row shows (not minimised).
pub(super) fn finish<T: PartialEq>(ui: &Ui, slots: Slots, output: &RibbonOutput<T>, shown: &T, room: Rect, open: bool) {
    let tokens = Env::of(ui).tokens.clone();
    let surface = &tokens.color.surface;
    let Some(row) = output.tabs else { return };
    let shade = color(surface.shadow);
    if open {
        let card = card_rect(row, room, tokens.space.pad.regular, tokens.space.gap.tight);
        let radius = CornerRadius::same(tokens.shape.radius.surface.round().clamp(0.0, 255.0) as u8);
        let edge = egui::epaint::RectShape::stroke(card, radius, Stroke::new(1.0, color(tokens.color.line.divider)), StrokeKind::Outside);
        ui.painter().set(slots.card, Shape::Vec(vec![shadow(card, radius, CARD_SHADOW, shade), edge.into()]));
    }
    // The window's surface, which the strip and the gap around the card show.
    let chrome = color(surface.chrome);
    let card = color(surface.raised);
    let controls = output.controls.as_deref();
    let node = output.tab_ids.iter().find(|(key, _)| key == shown).map(|(_, id)| *id);
    let tab = node.and_then(|node| controls?.elements.iter().find(|e| e.node() == node)).map(|e| e.rect);
    if let Some(tab) = tab.filter(|tab| row.intersects(*tab)) {
        let pill = pill_rect(tab, row);
        // A full pill: round ends, no edge, lifted by its shadow.
        let radius = CornerRadius::same((pill.height() / 2.0).round().clamp(0.0, 255.0) as u8);
        let face = egui::epaint::RectShape::filled(pill, radius, card);
        ui.painter().set(slots.pill, Shape::Vec(vec![shadow(pill, radius, PILL_SHADOW, shade), face.into()]));
    }
    // The ribbon paints its parts at the end of the pass, so the covers go on a layer just above the window's
    // background layer (under floating windows, menus and tooltips), clipped to the ribbon's room.
    let painter =
        ui.ctx().layer_painter(LayerId::new(Order::Background, ui.scope_id().with("deckcraft.ribbon.mac-look"))).with_clip_rect(ui.clip_rect());
    // The strip slides its underline along the row's foot; the pill marks the shown tab instead.
    let band = Rect::from_x_y_ranges(row.x_range(), (row.bottom() - f32::from(UNDERLINE))..=row.bottom());
    painter.rect_filled(band, CornerRadius::ZERO, chrome);
    // The rules after each group: the card's spacing separates the groups.
    let Some(controls) = controls else { return };
    for rule in controls.elements.iter().filter(|e| e.component == "Divider" && e.rect.height() > e.rect.width() && !row.intersects(e.rect)) {
        painter.rect_filled(rule.rect.expand2(egui::vec2(0.5, 0.0)), CornerRadius::ZERO, card);
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2};

    use super::{card_rect, pill_rect};

    /// The card's shadow and hairline go round the card the framework paints: a pad in from the room's sides and foot,
    /// a gap under the strip.
    #[test]
    fn the_card_stands_inside_the_room_under_the_strip() {
        let row = Rect::from_min_max(pos2(0.0, 40.0), pos2(900.0, 70.0));
        let room = Rect::from_min_max(pos2(0.0, 40.0), pos2(900.0, 180.0));
        let card = card_rect(row, room, 12.0, 4.0);
        assert_eq!(card, Rect::from_min_max(pos2(12.0, 74.0), pos2(888.0, 168.0)));
    }

    /// The pill keeps the tab's width and stays inside the strip, clear of the band where the underline ran.
    #[test]
    fn the_pill_stays_inside_the_strip_and_clear_of_its_foot() {
        let row = Rect::from_min_max(pos2(0.0, 40.0), pos2(900.0, 76.0));
        let tab = Rect::from_min_max(pos2(60.0, 40.0), pos2(120.0, 76.0));
        let pill = pill_rect(tab, row);
        assert!(row.contains_rect(pill));
        assert_eq!(pill.x_range(), tab.x_range());
        assert!(pill.bottom() < row.bottom() - f32::from(super::UNDERLINE));
        assert!(pill.height() > row.height() / 2.0, "the pill still reads as the tab's surface");
    }
}
