//! Practice slides in the slide show: a small bar with **New questions** (new numbers for the
//! same question types) and **+5 questions** (more of them on the same slide), so a teacher can
//! give the class more practice without leaving the show. The slide is remade by the engine's
//! `slide.practice` command; the show then re-enters it with its answers hidden again.

use deckcraft_engine::cmd::practice::{MAX_QUESTIONS, State};
use deckcraft_model::Presentation;
use egui::{Align2, Id, Order, Pos2, Rect, Ui, vec2};
use serde_json::{Value, json};

use super::{Show, SlideApp};
use crate::maths::teacher_overlay::TOUCH_TARGET;

/// How many questions **+5 questions** adds.
pub(super) const MORE: usize = 5;

/// Whether the pointer is on the bar drawn last frame (so the show does not also take the click).
pub(super) fn wants_pointer(show: &Show, pointer: Option<Pos2>) -> bool {
    matches!((show.practice_bar, pointer), (Some(r), Some(p)) if r.contains(p))
}

/// What the bar asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ask {
    New,
    More,
}

/// The engine parameters for `ask` on slide `index`, with a new `seed`.
pub(super) fn params(ask: Ask, index: usize, seed: u64) -> Value {
    match ask {
        Ask::New => json!({"index": index, "reroll": true, "seed": seed}),
        Ask::More => json!({"index": index, "more": MORE, "seed": seed}),
    }
}

/// Draw the bar on a practice slide while the pointer is awake, and carry out what it asks.
pub(super) fn bar(app: &mut SlideApp, show: &mut Show, ui: &mut Ui, slide: Rect, now: f64, doc: &Presentation) {
    show.practice_bar = None;
    if show.grid || show.ended || show.blank.is_some() || show.zoomed || !show.pointer_awake(now) {
        return;
    }
    let index = show.state.slide;
    if doc.slides.get(index).is_some_and(|sl| deckcraft_engine::cmd::question_set::SetState::of(sl).is_some()) {
        set_button(app, show, ui, slide, now, index);
        return;
    }
    let Some(state) = doc.slides.get(index).and_then(|sl| State::of(sl)) else { return };
    let full = state.questions.len() >= MAX_QUESTIONS || state.is_example();
    let mut asked = None;
    let area = egui::Area::new(Id::unique("practice_bar"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(egui::pos2(slide.min.x + 12.0, slide.max.y - 12.0))
        .show(ui.ctx(), |ui| {
            egui::Frame::new().fill(egui::Color32::from_rgba_premultiplied(18, 20, 25, 225)).corner_radius(22.0).inner_margin(6.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let size = vec2(0.0, TOUCH_TARGET);
                    let label = if state.is_example() { "New example" } else { "New questions" };
                    if ui
                        .add(egui::Button::new(egui::RichText::new(label).size(17.0)).min_size(size))
                        .on_hover_text("New numbers, same kinds of question")
                        .clicked()
                    {
                        asked = Some(Ask::New);
                    }
                    if !state.is_example() {
                        let more =
                            ui.add_enabled(!full, egui::Button::new(egui::RichText::new(format!("+{MORE} questions")).size(17.0)).min_size(size));
                        if more.on_hover_text("More questions of the same kinds on this slide").on_disabled_hover_text("This slide is full").clicked()
                        {
                            asked = Some(Ask::More);
                        }
                    }
                });
            });
        });
    show.practice_bar = Some(area.response.rect);
    let Some(ask) = asked else { return };
    let mut p = params(ask, index, fresh_seed());
    if !app.ui.maths.my_questions.is_empty() || !app.ui.maths.my_templates.is_empty() || !app.ui.maths.removed_questions.is_empty() {
        let bank = app.session.question_bank().map(|starter| {
            deckcraft_engine::questions::Bank::merged(
                starter,
                &app.ui.maths.removed_questions,
                &app.ui.maths.my_questions,
                &app.ui.maths.my_templates,
            )
        });
        if let Ok(bank) = bank {
            p["bankJson"] = json!(bank.to_json());
        }
    }
    if app.run("slide.practice", p).is_ok() {
        refresh(app, show, index, now);
    }
}

/// On a question set: **Reroll** at the top right gives new questions and answers, and the
/// slide starts again with the answers hidden.
fn set_button(app: &mut SlideApp, show: &mut Show, ui: &mut Ui, slide: Rect, now: f64, index: usize) {
    use crate::maths::reroll_overlay;
    let at = reroll_overlay::place(slide, 1.0);
    let mut clicked = false;
    egui::Area::new(Id::unique("question_set_reroll_show")).order(Order::Foreground).fixed_pos(at.min).show(ui.ctx(), |ui| {
        let at = Rect::from_min_size(ui.max_rect().min, at.size());
        ui.allocate_rect(at, egui::Sense::hover());
        clicked = reroll_overlay::pill(ui, at, egui::Color32::WHITE, egui::Color32::from_rgba_premultiplied(18, 20, 25, 225)).clicked();
    });
    show.practice_bar = Some(at.expand(4.0));
    if clicked && reroll_overlay::reroll(app, index) {
        refresh(app, show, index, now);
    }
}

/// The slide at `index` was remade: show it again from its first step.
pub(super) fn refresh(app: &SlideApp, show: &mut Show, index: usize, now: f64) {
    let Some(doc) = app.session.active().map(|d| d.doc.clone()) else { return };
    show.timeline = None;
    show.links = None;
    let a = show.state.goto(&doc, index);
    let _ = show.apply(a, &doc, now);
}

fn fresh_seed() -> u64 {
    web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use egui_kittest::kittest::Queryable;

    use super::*;

    fn questions(h: &egui_kittest::Harness<'static, SlideApp>, i: usize) -> Vec<String> {
        let doc = h.state().session.active().unwrap().doc.clone();
        State::of(&doc.slides[i]).expect("practice slide").questions.into_iter().map(|q| q.text).collect()
    }

    /// While presenting a practice slide, New questions remakes it with new numbers and
    /// +5 questions adds five more; the show stays on that slide and the deck keeps its length.
    #[test]
    fn the_bar_makes_new_and_more_questions_while_presenting() {
        let mut session = deckcraft_engine::Session::with_new();
        let r = session.execute("slide.practice", &json!({"types": ["y8au1-s01-l1", "y8au1-s01-l2"], "count": 4, "seed": 1, "at": 0})).unwrap();
        let i = r["index"].as_u64().unwrap() as usize;
        let mut h = crate::test_harness::harness_set_up(
            session,
            crate::Services::default(),
            egui_kittest::Harness::builder().with_size(vec2(1000.0, 700.0)).with_step_dt(0.25),
            |_| {},
        );
        h.ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
        h.run_steps(3);
        h.state_mut().start_show(i, false);
        h.run_steps(2);
        let slides = h.state().session.active().unwrap().doc.slides.len();
        let before = questions(&h, i);

        h.hover_at(egui::pos2(500.0, 350.0));
        h.run_steps(2);
        h.get_by_label("New questions").click();
        h.run_steps(3);
        let after = questions(&h, i);
        assert_eq!(after.len(), 4);
        assert_ne!(after, before, "new numbers");
        assert_eq!(h.state().session.active().unwrap().doc.slides.len(), slides, "remade in place");
        assert!(h.state().show.is_some(), "still presenting");
        assert_eq!(h.state().show.as_ref().unwrap().state.slide, i, "on the same slide");

        h.hover_at(egui::pos2(520.0, 360.0));
        h.run_steps(2);
        h.get_by_label("+5 questions").click();
        h.run_steps(3);
        let grown = questions(&h, i);
        assert_eq!(grown.len(), 9);
        assert_eq!(&grown[..4], &after[..], "the questions on the board stay");
        assert!(h.state().show.is_some(), "still presenting");
    }

    #[test]
    fn the_bar_asks_the_engine_for_a_reroll_or_five_more() {
        assert_eq!(params(Ask::New, 3, 9), json!({"index": 3, "reroll": true, "seed": 9}));
        assert_eq!(params(Ask::More, 3, 9), json!({"index": 3, "more": 5, "seed": 9}));
    }
}
