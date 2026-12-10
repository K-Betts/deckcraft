//! Exam Question: one of the Y11 revision hub's exam questions for a strand and skill, or a blank
//! question set out as on an exam paper, to type into.

use deckcraft_engine::exam_library::{self, Query};
use egui::{Ui, vec2};
use serde_json::json;

use super::get_ready::fresh_seed;
use super::{Dialog, field};
use crate::SlideApp;
use crate::maths::question_source::NO_EXAM_QUESTIONS;
use crate::theme::Tokens;

/// The slide names a reroll looks for (`slide.hubExamQuestion`, `slide.examQuestion`).
const HUB_SLIDE: &str = "Exam Question (revision hub)";
const BLANK_SLIDE: &str = "Exam Question";

/// A combo box of `Any …` and `choices`, setting `d.fields[key]`; true when the choice changed.
fn combo(ui: &mut Ui, d: &mut Dialog, key: &str, any: &str, choices: &[String], width: f32) -> bool {
    let current = d.get(key, "");
    let mut changed = false;
    let r =
        egui::ComboBox::from_id_salt(("exam-q", key)).selected_text(if current.is_empty() { any } else { &current }).width(width).show_ui(ui, |ui| {
            if ui.selectable_label(current.is_empty(), any).clicked() {
                d.fields.insert(key.into(), String::new());
                changed = true;
            }
            for c in choices {
                if ui.selectable_label(current == *c, c).clicked() {
                    d.fields.insert(key.into(), c.clone());
                    changed = true;
                }
            }
        });
    r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, any.trim_start_matches("Any ")));
    changed
}

/// Exam Question: the revision hub's exam questions (by strand and skill), or blank to type into.
pub(super) fn exam_question_dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    ui.set_min_width(560.0);
    let t = Tokens::get(ui.ctx());
    let hub = app.hub_exam();
    let current_slide = app.session.active().and_then(|st| st.doc.slides.get(st.selection.slide).map(|s| s.name.clone())).unwrap_or_default();
    let blank = hub.is_none() || d.get("mode", "hub") == "blank";
    ui.horizontal(|ui| {
        if ui.add_enabled_ui(hub.is_some(), |ui| ui.selectable_label(!blank, "From the revision hub")).inner.clicked() {
            d.fields.insert("mode".into(), "hub".into());
        }
        if ui.selectable_label(blank, "Blank, to type into").clicked() {
            d.fields.insert("mode".into(), "blank".into());
        }
    });
    ui.add_space(6.0);
    let mut matching = 0;
    if hub.is_none() {
        ui.label(egui::RichText::new(NO_EXAM_QUESTIONS).size(11.5).color(t.text_dim));
        ui.add_space(4.0);
    }
    if blank {
        ui.horizontal(|ui| {
            ui.label("Parts:");
            let n: usize = d.get("parts", "0").parse().unwrap_or(0);
            for (v, label) in [(0, "One part"), (2, "(a) (b)"), (3, "(a) to (c)"), (4, "(a) to (d)")] {
                if ui.selectable_label(n == v, label).clicked() {
                    d.fields.insert("parts".into(), v.to_string());
                }
            }
        });
        field(ui, d, "Question number:", "number", "1");
    } else if let Some(hub) = &hub {
        let strands = exam_library::strands(&hub.exam);
        let strand = d.get("strand", "");
        ui.horizontal(|ui| {
            ui.add_sized(vec2(60.0, 28.0), egui::Label::new("Strand:"));
            if combo(ui, d, "strand", "Any strand", &strands, 260.0) {
                d.fields.insert("skill".into(), String::new());
            }
        });
        let skills = exam_library::skills(&hub.exam, Some(strand.as_str()).filter(|s| !s.is_empty()));
        ui.horizontal(|ui| {
            ui.add_sized(vec2(60.0, 28.0), egui::Label::new("Skill:"));
            combo(ui, d, "skill", "Any skill", &skills, 360.0);
        });
        ui.horizontal(|ui| {
            ui.add_sized(vec2(60.0, 28.0), egui::Label::new("Tier:"));
            let tier = d.get("tier", "");
            for (v, label) in [("", "Any"), ("Foundation", "Foundation"), ("Higher", "Higher")] {
                if ui.selectable_label(tier == v, label).clicked() {
                    d.fields.insert("tier".into(), v.into());
                }
            }
        });
        matching = exam_library::search(&hub.exam, &query(d), usize::MAX).len();
        let note = match matching {
            0 => "No exam question for this choice.".to_string(),
            1 => "1 exam question for this choice.".to_string(),
            n => format!("{n} exam questions for this choice; each Insert picks one at random."),
        };
        ui.label(egui::RichText::new(note).size(11.5).color(t.text_dim));
    }
    ui.label(
        egui::RichText::new(if blank {
            "Set out as on an exam paper, to type into. Answer boxes sit on the answer lines, hidden until a click in Slide Show; ( ) is for the marks."
        } else {
            "The question as printed on the paper. Its answers appear on a click in Slide Show and are in the speaker notes."
        })
        .size(11.0)
        .color(t.text_dim),
    );
    let can_reroll = if blank { current_slide == BLANK_SLIDE } else { current_slide == HUB_SLIDE };
    let mut go = false;
    let mut reroll = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let enabled = blank || matching > 0;
        go = ui
            .add_enabled(enabled, egui::Button::new(egui::RichText::new("Insert").color(t.accent_text)).fill(t.accent).min_size(vec2(96.0, 32.0)))
            .clicked();
        if can_reroll {
            reroll = ui.add_enabled(enabled, egui::Button::new("Reroll this slide").min_size(vec2(140.0, 32.0))).clicked();
        }
        if ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 32.0))).clicked() {
            d.fields.insert("cancel".into(), "1".into());
        }
    });
    if go || reroll {
        let (cmd, mut params) = if blank {
            let number: u64 = d.get("number", "1").trim().parse().unwrap_or(0);
            ("slide.examQuestion", json!({"number": number, "parts": d.get("parts", "0").parse::<u64>().unwrap_or(0)}))
        } else {
            let q = query(d);
            ("slide.hubExamQuestion", json!({"strand": q.strand, "skill": q.skill, "tier": q.tier, "seed": fresh_seed()}))
        };
        if reroll {
            params["reroll"] = json!(true);
        }
        match app.run(cmd, params) {
            Ok(_) => return true,
            Err(e) => {
                d.fields.insert("error".into(), e);
            }
        }
    }
    if let Some(e) = d.fields.get("error").cloned().filter(|e| !e.is_empty()) {
        ui.colored_label(egui::Color32::from_rgb(200, 60, 60), e);
    }
    d.fields.contains_key("cancel")
}

/// The strand, skill and tier chosen in `d`.
fn query(d: &mut Dialog) -> Query {
    let mut opt = |k: &str| Some(d.get(k, "")).filter(|v| !v.is_empty());
    Query { strand: opt("strand"), skill: opt("skill"), tier: opt("tier"), ..Query::default() }
}
