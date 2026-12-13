//! Insert › Exam Questions: browse the Y11 revision hub's exam questions by strand and skill (or
//! search them: "simultaneous equations"), narrow by tier, calculator and marks, and insert the one
//! chosen, or a random one of those matching.
//!
//! The questions are baked into a school's private build (see `deckcraft_engine::hub_bank`); a
//! build without them (every public one) says so. Only the one question's picture goes into a deck,
//! on the slide it was inserted on.

use std::collections::HashMap;

use deckcraft_engine::exam_library::{self, Item, Query};
use deckcraft_engine::hub_bank::HubBank;
use egui::{Align, Layout, Ui, vec2};
use serde_json::json;

use super::Dialog;
use crate::SlideApp;
use crate::maths::question_source::NO_EXAM_QUESTIONS;
use crate::theme::{self, Tokens};

/// Most questions listed at once; narrowing the search shows the rest.
const SHOWN: usize = 300;
/// Pictures kept ready; the list is rebuilt from the file again when this is passed.
const MAX_THUMBS: usize = 150;
/// Error text (the same red the other dialogs use).
const DANGER: egui::Color32 = egui::Color32::from_rgb(0xB0, 0x30, 0x30);
const ROW_H: f32 = 124.0;
const THUMB_W: f32 = 300.0;
const THUMB_H: f32 = 108.0;

/// What the dialog remembers while DeckCraft is open: the last search and its results, and the
/// small pictures drawn in the list.
#[derive(Default)]
pub struct LibState {
    pub(crate) query: Query,
    shown_query: Option<(Query, usize)>,
    results: Vec<usize>,
    total: usize,
    thumbs: HashMap<String, Option<egui::TextureHandle>>,
    status: String,
    first: bool,
    opened: bool,
}

impl LibState {
    fn refresh_results(&mut self, items: &[Item]) {
        let key = (self.query.clone(), items.len());
        if self.shown_query.as_ref() == Some(&key) {
            return;
        }
        let all = exam_library::search(items, &self.query, usize::MAX);
        self.total = all.len();
        self.results = all.into_iter().take(SHOWN).collect();
        self.shown_query = Some(key);
    }

    /// The small picture of a question, read the first time it is needed.
    fn thumb(&mut self, ctx: &egui::Context, hub: &HubBank, item: &Item) -> Option<egui::TextureHandle> {
        if let Some(t) = self.thumbs.get(&item.id) {
            return t.clone();
        }
        if self.thumbs.len() >= MAX_THUMBS {
            self.thumbs.clear();
        }
        let read = hub.pictures.get(&item.crop_name());
        if read.as_ref().is_err_and(|e| e == deckcraft_engine::web_files::LOADING) {
            // In the browser the picture is on its way; ask again when it has arrived.
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            return None;
        }
        let tex = read.ok().and_then(|bytes| deckcraft_render::decode_image(&bytes)).map(|img| {
            let (w, h) = (img.width() as usize, img.height() as usize);
            let small = shrink(img.as_raw(), w, h, (THUMB_W * 2.0) as usize);
            crate::textures::upload(ctx, format!("exam-lib-{}", item.id), small)
        });
        self.thumbs.insert(item.id.clone(), tex.clone());
        tex
    }
}

/// `rgba` (straight alpha, `w` by `h`) averaged down so that it is at most `max_w` wide.
fn shrink(rgba: &[u8], w: usize, h: usize, max_w: usize) -> egui::ColorImage {
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return egui::ColorImage::new([1, 1], vec![egui::Color32::WHITE]);
    }
    let k = w.div_ceil(max_w.max(1)).max(1);
    let (nw, nh) = (w / k, h / k);
    let (nw, nh) = (nw.max(1), nh.max(1));
    let mut px = Vec::with_capacity(nw * nh);
    for y in 0..nh {
        for x in 0..nw {
            let mut acc = [0u32; 3];
            let mut n = 0u32;
            for dy in 0..k {
                for dx in 0..k {
                    let (sx, sy) = (x * k + dx, y * k + dy);
                    if sx < w && sy < h {
                        let i = (sy * w + sx) * 4;
                        // Over white: the question pictures are black on white.
                        let a = u32::from(rgba[i + 3]);
                        for (c, slot) in acc.iter_mut().enumerate() {
                            *slot += (u32::from(rgba[i + c]) * a + 255 * (255 - a)) / 255;
                        }
                        n += 1;
                    }
                }
            }
            let n = n.max(1);
            px.push(egui::Color32::from_rgb((acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8));
        }
    }
    egui::ColorImage::new([nw, nh], px)
}

/// A line of small chips: `Any` plus the choices, one selected.
fn chips<T: PartialEq + Clone>(ui: &mut Ui, label: &str, current: &mut Option<T>, choices: &[(T, &str)]) {
    ui.label(label);
    if ui.selectable_label(current.is_none(), "Any").clicked() {
        *current = None;
    }
    for (v, name) in choices {
        if ui.selectable_label(current.as_ref() == Some(v), *name).clicked() {
            *current = Some(v.clone());
        }
    }
}

/// A combo box of `Any …` and `choices`; true when the choice changed.
fn combo(ui: &mut Ui, id: &str, any: &str, current: &mut Option<String>, choices: &[String], width: f32) -> bool {
    let mut changed = false;
    let text = current.clone().unwrap_or_else(|| any.to_string());
    let r = egui::ComboBox::from_id_salt(id).selected_text(text).width(width).show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), any).clicked() {
            *current = None;
            changed = true;
        }
        for c in choices {
            if ui.selectable_label(current.as_deref() == Some(c.as_str()), c).clicked() {
                *current = Some(c.clone());
                changed = true;
            }
        }
    });
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, any.trim_start_matches("Any ")));
    changed
}

pub(super) fn dialog(app: &mut SlideApp, ui: &mut Ui, _d: &mut Dialog) -> bool {
    let t = Tokens::get(ui.ctx());
    let Some(hub) = app.hub_exam() else {
        ui.add_space(10.0);
        ui.label(NO_EXAM_QUESTIONS);
        return close_row(ui);
    };
    ui.set_min_width(940.0);
    ui.set_min_height(580.0);
    let mut state = std::mem::take(&mut app.maths.exam_lib);
    if !state.opened {
        state.opened = true;
        state.first = true;
    }
    ui.add(egui::Label::new(egui::RichText::new(app.question_source_line()).color(t.text_dim)).truncate());
    ui.separator();

    // Search and filters.
    let search = ui.add(
        egui::TextEdit::singleline(&mut state.query.text)
            .hint_text("Search, e.g. simultaneous equations")
            .desired_width(f32::INFINITY)
            .font(theme::font(15.0)),
    );
    if state.first {
        search.request_focus();
        state.first = false;
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let strands = exam_library::strands(&hub.exam);
        if combo(ui, "exam-lib-strand", "Any strand", &mut state.query.strand, &strands, 240.0) {
            state.query.skill = None;
        }
        let skills = exam_library::skills(&hub.exam, state.query.strand.as_deref());
        combo(ui, "exam-lib-skill", "Any skill", &mut state.query.skill, &skills, 340.0);
    });
    ui.horizontal_wrapped(|ui| {
        chips(ui, "Tier:", &mut state.query.tier, &[("Foundation".to_string(), "Foundation"), ("Higher".to_string(), "Higher")]);
        ui.add_space(12.0);
        chips(ui, "Paper:", &mut state.query.calculator, &[(true, "Calculator"), (false, "Non-calculator")]);
    });
    ui.horizontal_wrapped(|ui| {
        let mut lo = state.query.min_marks.unwrap_or(0);
        let mut hi = state.query.max_marks.unwrap_or(0);
        ui.label("Marks from");
        let a = ui.add(egui::DragValue::new(&mut lo).range(0..=20).speed(0.2));
        a.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Fewest marks"));
        ui.label("to");
        let b = ui
            .add(egui::DragValue::new(&mut hi).range(0..=20).speed(0.2).custom_formatter(|v, _| if v < 1.0 { "any".into() } else { format!("{v}") }));
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::SpinButton, true, "Most marks"));
        state.query.min_marks = (lo > 0).then_some(lo);
        state.query.max_marks = (hi > 0).then_some(hi);
        ui.add_space(12.0);
        ui.checkbox(&mut state.query.past_papers_only, "Past papers only");
        if ui.small_button("Clear").clicked() {
            state.query = Query::default();
            search.request_focus();
        }
    });
    state.refresh_results(&hub.exam);
    let shown = state.results.len();
    ui.add_space(2.0);
    ui.label(
        egui::RichText::new(if state.total > shown {
            format!("{} questions (showing the first {shown}; narrow the search to see the rest)", state.total)
        } else {
            format!("{} question{}", state.total, if state.total == 1 { "" } else { "s" })
        })
        .color(t.text_dim),
    );
    let random = ui.add_enabled(
        state.total > 0,
        egui::Button::new(egui::RichText::new("Insert a random match").color(t.accent_text)).fill(t.accent).min_size(vec2(180.0, 30.0)),
    );
    ui.separator();

    // The list.
    let mut insert: Option<String> = None;
    if random.on_hover_text("One of the questions that match, on a new slide").clicked() {
        // From every match, not only the ones listed.
        let all = exam_library::search(&hub.exam, &state.query, usize::MAX);
        let at = usize::try_from(super::get_ready_seed() % (all.len().max(1) as u64)).unwrap_or(0);
        insert = all.get(at).and_then(|&i| hub.exam.get(i)).map(|item| item.id.clone());
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(380.0).show_rows(ui, ROW_H, shown, |ui, range| {
        for row in range {
            let Some(item) = hub.exam.get(state.results[row]).cloned() else { continue };
            ui.horizontal(|ui| {
                ui.set_height(ROW_H - 8.0);
                let (rect, _) = ui.allocate_exact_size(vec2(THUMB_W, THUMB_H), egui::Sense::hover());
                ui.painter().rect_filled(rect, 4.0, egui::Color32::WHITE);
                match state.thumb(ui.ctx(), &hub, &item) {
                    Some(tex) => {
                        let size = tex.size_vec2();
                        let k = (THUMB_W / size.x).min(THUMB_H / size.y).min(1.0);
                        let img = egui::Rect::from_min_size(rect.min, size * k);
                        ui.painter().image(tex.id(), img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                    }
                    None => {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Loading the picture…", theme::font(12.0), t.text_faint);
                    }
                }
                ui.painter().rect_stroke(rect, 4.0, egui::Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
                ui.vertical(|ui| {
                    let title = if item.topic.is_empty() { item.strand.clone() } else { item.topic.clone() };
                    ui.label(egui::RichText::new(title).font(theme::bold(14.0)));
                    if !item.topic.is_empty() && !item.strand.is_empty() {
                        ui.label(egui::RichText::new(&item.strand).size(12.0).color(t.text_dim));
                    }
                    let calc = match item.calculator {
                        Some(true) => "Calculator",
                        Some(false) => "Non-calculator",
                        None => "",
                    };
                    let facts: Vec<String> =
                        [item.tier.clone(), format!("{} mark{}", item.marks, if item.marks == 1 { "" } else { "s" }), calc.to_string()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect();
                    ui.label(egui::RichText::new(facts.join("  ·  ")).color(t.text_dim));
                    let has_pic = state.thumbs.get(&item.id).is_some_and(Option::is_some);
                    let b = ui.add_enabled(has_pic, egui::Button::new("Insert on a new slide"));
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, has_pic, format!("Insert {}", item.id)));
                    if b.clicked() {
                        insert = Some(item.id.clone());
                    }
                });
            });
            ui.separator();
        }
    });
    if let Some(id) = insert {
        state.status = match app.run("slide.hubExamQuestion", json!({"id": id})) {
            Ok(_) => "Inserted. The answers appear on a click in Slide Show and are in the speaker notes.".to_string(),
            Err(e) => format!("Not inserted: {e}"),
        };
    }
    if !state.status.is_empty() {
        let bad = state.status.starts_with("Not inserted");
        ui.colored_label(if bad { DANGER } else { t.text_dim }, state.status.clone());
    }
    app.maths.exam_lib = state;
    close_row(ui)
}

fn close_row(ui: &mut Ui) -> bool {
    let mut close = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        close = ui.button("Close").clicked();
    });
    close
}
