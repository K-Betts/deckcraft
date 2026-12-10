//! Practice Questions: a slide of questions (or one worked example) on a skill, which can be made
//! again with new numbers, or given more questions, while presenting.

use egui::{Ui, vec2};
use serde_json::{Value, json};

use super::Dialog;
use super::get_ready::{fresh_seed, question_bank};
use crate::SlideApp;
use crate::theme::Tokens;

/// How many questions a new practice slide can start with.
const COUNTS: [usize; 5] = [4, 6, 8, 12, 16];
const LEVELS: [(u8, &str); 5] = [(0, "Any"), (1, "Support"), (2, "Core"), (3, "Stretch"), (4, "Exam style")];

pub(super) fn practice_dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    ui.set_min_width(560.0);
    let t = Tokens::get(ui.ctx());
    let bank = question_bank(app).ok();
    let listing = bank.as_ref().map(|b| b.instantiate(0));
    let example = d.get("mode", "practice") == "example";
    ui.horizontal(|ui| {
        if ui.selectable_label(!example, "Practice questions").clicked() {
            d.fields.insert("mode".into(), "practice".into());
        }
        if ui.selectable_label(example, "One example").clicked() {
            d.fields.insert("mode".into(), "example".into());
        }
    });
    ui.label(egui::RichText::new(app.question_source_line()).size(11.5).color(t.text_dim));
    ui.add_space(6.0);

    let skills = listing.as_ref().map(|b| b.skills()).unwrap_or_default();
    let key = d.get("skill", "");
    let chosen = skills.iter().find(|s| s.key == key);
    let mut pick_skill = false;
    ui.horizontal(|ui| {
        ui.add_sized(vec2(60.0, 28.0), egui::Label::new("Skill:"));
        let label = match chosen {
            Some(sk) => format!("{}  ·  {}", sk.name, if sk.year.is_empty() { sk.topic.clone() } else { sk.year.clone() }),
            None => "Choose a skill…".to_string(),
        };
        let button = egui::Button::new(egui::RichText::new(label).size(13.0)).min_size(vec2(340.0, 28.0)).truncate();
        if ui.add(button).on_hover_text("Search the skills and choose the one to practise").clicked() {
            pick_skill = true;
        }
    });
    if pick_skill {
        let keep: serde_json::Map<String, Value> = d.fields.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
        *d = Dialog::new("chooseSkill");
        d.params = json!({"slot": 0, "return": "practice", "keep": keep});
        return false;
    }
    let level: u8 = d.get("level", "0").parse().unwrap_or(0);
    ui.horizontal(|ui| {
        ui.add_sized(vec2(60.0, 28.0), egui::Label::new("Level:"));
        for (v, name) in LEVELS {
            if ui.selectable_label(level == v, name).clicked() {
                d.fields.insert("level".into(), v.to_string());
            }
        }
    });
    let count: usize = d.get("count", "6").parse().unwrap_or(6);
    if !example {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(60.0, 28.0), egui::Label::new("How many:"));
            for n in COUNTS {
                if ui.selectable_label(count == n, n.to_string()).clicked() {
                    d.fields.insert("count".into(), n.to_string());
                }
            }
        });
    }
    ui.label(
        egui::RichText::new(
            "Each question has its answer, hidden until a click in Slide Show, and the answers are in the speaker notes. \
             While presenting, New questions gives new numbers and +5 questions adds more of the same kinds.",
        )
        .size(11.0)
        .color(t.text_dim),
    );

    let mut go = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        go = ui
            .add_enabled(
                chosen.is_some(),
                egui::Button::new(egui::RichText::new("Insert").color(t.accent_text)).fill(t.accent).min_size(vec2(96.0, 32.0)),
            )
            .clicked();
        if ui.add(egui::Button::new("Cancel").min_size(vec2(80.0, 32.0))).clicked() {
            d.fields.insert("cancel".into(), "1".into());
        }
    });
    if go && let Some(sk) = chosen {
        let mut params = json!({"mode": if example { "example" } else { "practice" }, "skill": sk.key, "seed": fresh_seed()});
        if !example {
            params["count"] = json!(count);
        }
        if level > 0 {
            params["difficulty"] = json!(level);
        }
        if !app.ui.maths.my_questions.is_empty() || !app.ui.maths.my_templates.is_empty() || !app.ui.maths.removed_questions.is_empty() {
            match &bank {
                Some(b) => params["bankJson"] = json!(b.to_json()),
                None => {
                    d.fields.insert("error".into(), "the question bank could not be read".into());
                    return false;
                }
            }
        }
        match app.run("slide.practice", params) {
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
