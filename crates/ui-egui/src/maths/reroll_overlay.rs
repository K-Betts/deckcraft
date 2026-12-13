//! The **Reroll** button on a question set or worked example slide: new questions and answers for
//! the same skill, count and level, in one click, while editing and while presenting. DeckCraft draws it over
//! the slide; it is not a shape, so it is never printed, saved or exported.

use deckcraft_engine::cmd::practice::State;
use deckcraft_engine::cmd::question_set::SetState;
use egui::{Align2, Color32, Rect, Response, Sense, Stroke, Ui, vec2};
use serde_json::json;

use crate::SlideApp;

/// What the button says, and its name for screen readers and tests.
pub(crate) const LABEL: &str = "Reroll";

/// A rounded pill with a circular arrow and **Reroll**. `ink` and `fill` suit what it sits on.
pub(crate) fn pill(ui: &mut Ui, at: Rect, ink: Color32, fill: Color32) -> Response {
    let response = ui.interact(at, ui.scope_id().with("question_set_reroll"), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, LABEL));
    let response = response.on_hover_text("New questions and answers, same skill").on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter_at(at.expand(2.0));
    let lift = if response.hovered() { 1.0 } else { 0.0 };
    p.rect_filled(at.translate(vec2(0.0, 1.5)), at.height() / 2.0, Color32::from_black_alpha(40));
    p.rect_filled(at.translate(vec2(0.0, -lift)), at.height() / 2.0, fill);
    if response.has_focus() {
        p.rect_stroke(at, at.height() / 2.0, Stroke::new(2.0, ink), egui::StrokeKind::Outside);
    }
    let h = at.height();
    let c = egui::pos2(at.left() + h * 0.55, at.center().y - lift);
    let r = h * 0.2;
    let pt = |deg: f32| c + vec2(deg.to_radians().cos() * r, deg.to_radians().sin() * r);
    let arc: Vec<egui::Pos2> = (0..=20).map(|k| pt(-60.0 + 290.0 * k as f32 / 20.0)).collect();
    p.add(egui::Shape::line(arc, Stroke::new(h * 0.06, ink)));
    let tip = pt(-60.0);
    let along = vec2(30.0_f32.to_radians().cos(), 30.0_f32.to_radians().sin());
    let side = vec2(-along.y, along.x);
    let head = h * 0.11;
    p.add(egui::Shape::convex_polygon(vec![tip - along * head, tip + side * head, tip - side * head], ink, Stroke::NONE));
    p.text(egui::pos2(at.left() + h * 0.95, at.center().y - lift), Align2::LEFT_CENTER, LABEL, egui::FontId::proportional(h * 0.42), ink);
    response
}

/// The pill's place at the top right of a slide drawn in `slide`, scaled with the slide.
pub(crate) fn place(slide: Rect, scale: f32) -> Rect {
    let h = (slide.height() * 0.062).clamp(26.0, 44.0) * scale;
    let w = h * 3.1;
    let m = (slide.height() * 0.025).clamp(6.0, 18.0);
    Rect::from_min_size(egui::pos2(slide.right() - m - w, slide.top() + m), vec2(w, h))
}

/// The engine call a click makes: a new seed for the set at `index`.
pub(crate) fn reroll(app: &mut SlideApp, index: usize) -> bool {
    let p = json!({"index": index, "seed": crate::dialogs::maths::get_ready_seed()});
    crate::dialogs::maths::question_pane::with_bank(app, p).and_then(|p| app.run("questions.rerollAll", p)).is_ok()
}

/// The engine call for a practice or worked example slide: new numbers for the same question types.
fn reroll_practice(app: &mut SlideApp, index: usize) -> bool {
    let p = json!({"index": index, "reroll": true, "seed": crate::dialogs::maths::get_ready_seed()});
    crate::dialogs::maths::question_pane::with_bank(app, p).and_then(|p| app.run("slide.practice", p)).is_ok()
}

/// While editing: the button on the current slide when it is a question set or a practice slide.
pub(crate) fn editor(app: &mut SlideApp, ui: &mut Ui) {
    if app.show.is_some() || app.anim_preview_active() {
        return;
    }
    let Some((index, is_set, is_practice)) = app.session.active().map(|st| {
        let i = st.selection.slide;
        let slide = st.doc.slides.get(i);
        (i, slide.is_some_and(|sl| SetState::of(sl).is_some()), slide.is_some_and(|sl| State::of(sl).is_some()))
    }) else {
        return;
    };
    let Some(slide) = app.slide_rect().filter(|_| is_set || is_practice) else { return };
    let at = place(slide, 1.0);
    if !ui.clip_rect().contains_rect(at) {
        return;
    }
    let t = crate::theme::Tokens::get(ui.ctx());
    let (ink, fill) =
        if t.dark { (Color32::WHITE, Color32::from_rgb(0x2B, 0x5C, 0x8F)) } else { (Color32::WHITE, Color32::from_rgb(0x2F, 0x6F, 0xB0)) };
    if pill(ui, at, ink, fill).clicked() {
        if is_set {
            reroll(app, index);
        } else {
            reroll_practice(app, index);
        }
    }
}
