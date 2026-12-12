//! The Questions pane (beside the slide, like the Animation Pane): make a question set on one
//! skill, and reroll it, all of it or one question at a time; on a revision hub exam question
//! slide, swap the question for another of the same skill and tier.
//!
//! Every change goes through an engine command (`questions.*`, `slide.hubExamQuestion`), so each
//! is one undo step and works without the window too. The pane keeps only what is being chosen.

use deckcraft_engine::cmd::exam_library::ExamTag;
use deckcraft_engine::cmd::question_set::{self, MAX_COUNT, MIN_COUNT, SetSkill, SetState, SlideKind};
use deckcraft_engine::exam_library::{self, Query};
use deckcraft_engine::questions::LEVEL_NAMES;
use egui::{Response, RichText, Sense, Ui, vec2};
use serde_json::{Value, json};

use super::get_ready::{fresh_seed, question_bank};
use crate::SlideApp;
use crate::maths::question_source::NO_EXAM_QUESTIONS;
use crate::theme::Tokens;

/// The pane's id for `view.pane`.
pub(crate) const PANE: &str = "questions";

/// What the teacher is choosing in the pane. Not saved.
pub(crate) struct PaneState {
    /// The skills a set can be made from, and what the list was made from (so it is rebuilt only
    /// when the teacher's own questions or the built-in bank change).
    skills: Option<(Fingerprint, Vec<SetSkill>)>,
    search: String,
    strand: String,
    /// Chosen for a new set (a skill key).
    skill: String,
    level: u8,
    count: usize,
    columns: u8,
    answers: bool,
    /// The skill list is open (on a set, to change its skill).
    picking: bool,
    /// The title being typed, for the slide it was read from.
    title: Option<(usize, String)>,
    exam_strand: String,
    exam_skill: String,
    exam_tier: String,
    error: Option<String>,
    /// The Insert Questions search: what was typed and the skills it found.
    pub(super) found: Option<(String, Vec<SetSkill>)>,
    /// The slide the pane last opened itself for.
    pub(crate) seen: Option<(u64, u64)>,
}

impl Default for PaneState {
    fn default() -> Self {
        PaneState {
            skills: None,
            search: String::new(),
            strand: String::new(),
            skill: String::new(),
            level: 2,
            count: question_set::DEFAULT_COUNT,
            columns: 0,
            answers: false,
            picking: false,
            title: None,
            exam_strand: String::new(),
            exam_skill: String::new(),
            exam_tier: String::new(),
            error: None,
            found: None,
            seen: None,
        }
    }
}

#[cfg(test)]
impl crate::maths::app::MathsApp {
    /// Chooses the skill for a new set, as a click in the skill list does.
    pub(crate) fn qpane_choose_for_tests(&mut self, key: &str) {
        self.qpane.skill = key.to_string();
        self.qpane.level = 2;
    }
}

type Fingerprint = (usize, usize, usize, usize);

fn fingerprint(app: &SlideApp) -> Fingerprint {
    let hub = app.session.hub_bank.as_ref().map(|h| std::sync::Arc::as_ptr(h) as usize).unwrap_or(0);
    (hub, app.ui.maths.my_questions.len(), app.ui.maths.my_templates.len(), app.ui.maths.removed_questions.len())
}

/// The skills a set can be made from, worked out once per bank.
pub(super) fn skills(app: &mut SlideApp) -> Vec<SetSkill> {
    let fp = fingerprint(app);
    if let Some((had, list)) = &app.maths.qpane.skills
        && *had == fp
    {
        return list.clone();
    }
    let mut list = question_bank(app).map(|b| question_set::set_skills(&b)).unwrap_or_default();
    // Skills are listed by name, not in the order year groups meet them.
    list.sort_by_cached_key(|k| k.name.to_lowercase());
    app.maths.qpane.skills = Some((fp, list.clone()));
    list
}

/// The teacher's own questions travel with a command, as the dialogs send them.
pub(crate) fn with_bank(app: &SlideApp, mut params: Value) -> Result<Value, String> {
    let m = &app.ui.maths;
    if !m.my_questions.is_empty() || !m.my_templates.is_empty() || !m.removed_questions.is_empty() {
        let bank = question_bank(app).map_err(|_| "the question bank could not be read".to_string())?;
        params["bankJson"] = json!(bank.to_json());
    }
    Ok(params)
}

/// Runs a question command, keeping its error for the pane to show.
fn run(app: &mut SlideApp, id: &str, params: Value) {
    let result = with_bank(app, params).and_then(|p| app.run(id, p));
    app.maths.qpane.error = result.err();
}

/// Whether a slide is one the pane works on (it opens itself when such a slide is chosen).
pub(crate) fn is_question_slide(slide: &deckcraft_model::Slide) -> bool {
    ExamTag::is_exam_slide(slide) || !matches!(question_set::kind_of(slide), SlideKind::None)
}

/// The Questions pane.
pub(crate) fn question_pane(app: &mut SlideApp, ui: &mut Ui) {
    let Some((index, slide)) = app.session.active().and_then(|st| st.doc.slides.get(st.selection.slide).map(|s| (st.selection.slide, s.clone())))
    else {
        ui.label("Open a presentation to add questions.");
        return;
    };
    let t = Tokens::get(ui.ctx());
    // Keep to the pane's visible width: long names truncate and rows wrap inside it.
    let width = (ui.clip_rect().right().min(ui.max_rect().right()) - ui.max_rect().left() - 12.0).max(160.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.set_max_width(width);
        ui.spacing_mut().item_spacing.y = 6.0;
        if ExamTag::is_exam_slide(&slide) {
            exam_slide(app, ui, index, ExamTag::of(&slide));
        } else {
            match question_set::kind_of(&slide) {
                SlideKind::Set(state) => set_slide(app, ui, index, &slide, state),
                SlideKind::Answers => {
                    hint(ui, &t, "This is the answers slide of the question set before it. Reroll the set there and these answers follow.");
                    if ui.button("Go to the questions").clicked() {
                        let _ = app.run("slide.go", json!({"index": index.saturating_sub(1)}));
                    }
                }
                SlideKind::Broken => {
                    hint(ui, &t, "This slide's question settings are missing, so it cannot be rerolled. Choose a skill to turn it into a new set.");
                    new_set(app, ui, Some(index));
                }
                SlideKind::None => {
                    new_set(app, ui, None);
                    ui.add_space(10.0);
                    ui.separator();
                    new_exam(app, ui);
                }
            }
        }
        if let Some(e) = app.maths.qpane.error.clone() {
            ui.add_space(4.0);
            ui.label(RichText::new(e).color(egui::Color32::from_rgb(200, 60, 60)));
        }
    });
}

fn hint(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(t.text_dim));
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(14.0).strong());
}

/// A row of choices; returns the one clicked.
fn chips<T: Copy + PartialEq>(ui: &mut Ui, current: T, options: &[(T, &str, bool)]) -> Option<T> {
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (v, label, enabled) in options {
            if ui.add_enabled(*enabled, egui::Button::selectable(current == *v, *label)).clicked() && current != *v {
                picked = Some(*v);
            }
        }
    });
    picked
}

fn level_options(sk: Option<&SetSkill>) -> Vec<(u8, &'static str, bool)> {
    (1u8..=4)
        .filter_map(|d| {
            let n = sk.map(|k| k.levels[usize::from(d) - 1]).unwrap_or(0);
            // Exam style is offered only for a skill that has it.
            (d < 4 || n > 0).then_some((d, LEVEL_NAMES[usize::from(d) - 1], n > 0))
        })
        .collect()
}

/// A stepper for the number of questions; returns the new count.
fn count_stepper(ui: &mut Ui, count: usize) -> Option<usize> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.label("Questions");
        if ui.add_enabled(count > MIN_COUNT, egui::Button::new(" − ")).on_hover_text("One fewer question").clicked() {
            out = Some(count - 1);
        }
        ui.label(RichText::new(count.to_string()).strong().monospace());
        if ui.add_enabled(count < MAX_COUNT, egui::Button::new(" + ")).on_hover_text("One more question").clicked() {
            out = Some(count + 1);
        }
    });
    out
}

fn columns_row(ui: &mut Ui, columns: u8) -> Option<u8> {
    let mut out = None;
    ui.horizontal(|ui| {
        ui.label("Columns");
        out = chips(ui, columns, &[(0, "Auto", true), (1, "1", true), (2, "2", true), (3, "3", true)]);
    });
    out
}

/// The skill list: a strand, a search, and the matching skills. Returns the key clicked.
fn skill_picker(app: &mut SlideApp, ui: &mut Ui, current: &str) -> Option<String> {
    let t = Tokens::get(ui.ctx());
    let all = skills(app);
    if all.is_empty() {
        hint(ui, &t, "This copy's question bank has no questions that can be made again.");
        return None;
    }
    let mut strands: Vec<String> = vec![];
    for k in &all {
        if !strands.contains(&k.strand) {
            strands.push(k.strand.clone());
        }
    }
    let st = &mut app.maths.qpane;
    ui.horizontal(|ui| {
        let r = egui::ComboBox::from_id_salt("qpane-strand")
            .selected_text(if st.strand.is_empty() { "Every strand" } else { st.strand.as_str() })
            .width(ui.available_width().min(220.0))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut st.strand, String::new(), "Every strand");
                for s in &strands {
                    ui.selectable_value(&mut st.strand, s.clone(), s);
                }
            });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Strand"));
    });
    let search = ui.add(egui::TextEdit::singleline(&mut st.search).hint_text("Search skills").desired_width(f32::INFINITY));
    search.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Search skills"));
    let words = st.search.trim().to_string();
    let strand = st.strand.clone();
    let mut hits: Vec<&SetSkill> =
        all.iter().filter(|k| (strand.is_empty() || k.strand == strand) && (words.is_empty() || k.matches(&words))).collect();
    if !words.is_empty() {
        // The names that hold the most search words first, otherwise the scheme of work's order.
        let score =
            |k: &SetSkill| words.to_lowercase().split_whitespace().filter(|w| k.name.to_lowercase().contains(w.trim_end_matches('s'))).count();
        hits.sort_by_key(|k| std::cmp::Reverse(score(k)));
    }
    let mut picked = None;
    egui::Frame::new().stroke(egui::Stroke::new(1.0, t.border)).corner_radius(6.0).inner_margin(4.0).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("qpane-skills").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
            if hits.is_empty() {
                hint(ui, &t, "No skill matches. Try fewer words or every strand.");
            }
            for k in hits.iter().take(200) {
                if ui.add(egui::Button::selectable(k.key == current, &k.name).truncate()).on_hover_text(&k.key).clicked() {
                    picked = Some(k.key.clone());
                }
            }
        });
    });
    picked
}

/// A new set on this skill (or, with `replace`, the current slide turned into one).
fn new_set(app: &mut SlideApp, ui: &mut Ui, replace: Option<usize>) {
    let t = Tokens::get(ui.ctx());
    heading(ui, "Practice questions");
    hint(ui, &t, "A slide of lettered questions on one skill. Reroll gives new numbers of the same kind.");
    let current = app.maths.qpane.skill.clone();
    if let Some(k) = skill_picker(app, ui, &current) {
        let level = skills(app).iter().find(|s| s.key == k).map(SetSkill::default_level).unwrap_or(2);
        let st = &mut app.maths.qpane;
        st.skill = k;
        st.level = level;
        st.error = None;
    }
    let all = skills(app);
    let chosen = all.iter().find(|k| k.key == app.maths.qpane.skill);
    let st = &mut app.maths.qpane;
    if let Some(d) = chips(ui, st.level, &level_options(chosen)) {
        st.level = d;
    }
    if let Some(n) = count_stepper(ui, st.count) {
        st.count = n;
    }
    if let Some(c) = columns_row(ui, st.columns) {
        st.columns = c;
    }
    ui.checkbox(&mut st.answers, "Answers slide after it");
    ui.add_space(4.0);
    let ready = chosen.is_some_and(|k| k.levels[usize::from(st.level).clamp(1, 4) - 1] > 0);
    let label = if replace.is_some() { "Turn into a new set" } else { "Insert practice questions" };
    let go = ui
        .add_enabled(ready, egui::Button::new(RichText::new(label).color(t.accent_text)).fill(t.accent).min_size(vec2(ui.available_width(), 32.0)))
        .clicked();
    if go {
        let st = &app.maths.qpane;
        let mut p =
            json!({"skill": st.skill, "difficulty": st.level, "count": st.count, "columns": st.columns, "answers": st.answers, "seed": fresh_seed()});
        if let Some(r) = replace {
            p["replace"] = json!(r);
        }
        run(app, "questions.insertSet", p);
    }
}

/// The controls for the set on the current slide.
fn set_slide(app: &mut SlideApp, ui: &mut Ui, index: usize, slide: &deckcraft_model::Slide, state: SetState) {
    let t = Tokens::get(ui.ctx());
    let all = skills(app);
    let skill = all.iter().find(|k| k.key == state.skill);

    // The title, sent when the teacher presses Enter or leaves the box.
    let mut title = match &app.maths.qpane.title {
        Some((i, text)) if *i == index => text.clone(),
        _ => state.title.clone(),
    };
    let r = ui.add(egui::TextEdit::singleline(&mut title).font(egui::TextStyle::Heading).desired_width(f32::INFINITY));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Slide title"));
    if r.has_focus() {
        app.maths.qpane.title = Some((index, title.clone()));
    } else {
        app.maths.qpane.title = None;
        if r.lost_focus() && title.trim() != state.title && !title.trim().is_empty() {
            run(app, "questions.setOptions", json!({"index": index, "title": title.trim()}));
        }
    }

    ui.horizontal(|ui| {
        let name = skill.map(|k| k.name.clone()).unwrap_or_else(|| state.skill_name.clone());
        let label = if app.maths.qpane.picking { "Done" } else { "Change skill" };
        let w = (ui.available_width() - 96.0).max(40.0);
        ui.add_sized(vec2(w, 20.0), egui::Label::new(RichText::new(name).color(t.text_dim)).truncate()).on_hover_text(&state.skill);
        if ui.small_button(label).clicked() {
            app.maths.qpane.picking = !app.maths.qpane.picking;
        }
    });
    if app.maths.qpane.picking
        && let Some(k) = skill_picker(app, ui, &state.skill)
    {
        let level = all
            .iter()
            .find(|s| s.key == k)
            .map(|s| if s.levels[usize::from(state.difficulty).clamp(1, 4) - 1] > 0 { state.difficulty } else { s.default_level() });
        run(app, "questions.setOptions", json!({"index": index, "skill": k, "difficulty": level, "seed": fresh_seed()}));
        app.maths.qpane.picking = false;
    }
    if let Some(d) = chips(ui, state.difficulty, &level_options(skill)) {
        run(app, "questions.setOptions", json!({"index": index, "difficulty": d, "seed": fresh_seed()}));
    }
    if let Some(n) = count_stepper(ui, state.items.len()) {
        run(app, "questions.setOptions", json!({"index": index, "count": n, "seed": fresh_seed()}));
    }
    if let Some(c) = columns_row(ui, state.columns) {
        run(app, "questions.setOptions", json!({"index": index, "columns": c}));
    }
    let mut answers = state.answers;
    if ui.checkbox(&mut answers, "Answers slide after it").changed() {
        run(app, "questions.setOptions", json!({"index": index, "answers": answers}));
    }

    ui.add_space(6.0);
    let all_button = egui::Button::new(RichText::new("Reroll all").color(t.accent_text)).fill(t.accent).min_size(vec2(ui.available_width(), 32.0));
    if ui.add(all_button).on_hover_text("New questions of the same kinds; the layout stays").clicked() {
        run(app, "questions.rerollAll", json!({"index": index, "seed": fresh_seed()}));
    }
    ui.add_space(4.0);

    // Each question, with its own reroll.
    let shown = question_set::shown_questions(slide);
    for (i, q) in shown.iter().enumerate() {
        let letter = format!("{})", char::from(b'a' + u8::try_from(i % 26).unwrap_or(0)));
        let mut clicked = false;
        ui.horizontal(|ui| {
            ui.add_sized(vec2(22.0, 22.0), egui::Label::new(RichText::new(&letter).strong().color(t.accent)));
            let w = (ui.available_width() - 32.0).max(40.0);
            ui.allocate_ui_with_layout(vec2(w, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_width(w);
                ui.add(egui::Label::new(RichText::new(q).color(t.text)).truncate()).on_hover_text(state.full_text(q));
            });
            clicked = reroll_button(ui, &t, &format!("New question for {letter}")).clicked();
        });
        if clicked {
            run(app, "questions.rerollOne", json!({"index": index, "item": i, "seed": fresh_seed()}));
        }
    }
    ui.add_space(6.0);
    hint(ui, &t, "Each answer shows on a click, and all are in the speaker notes. Each change is one Undo.");
}

/// A small circular-arrow button, drawn (not a font glyph, which not every font has).
fn reroll_button(ui: &mut Ui, t: &Tokens, name: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    let name = name.to_string();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
    let response = response.on_hover_text(name.clone());
    if ui.is_rect_visible(rect) {
        let p = ui.painter();
        if response.hovered() || response.has_focus() {
            p.rect_filled(rect, 5.0, t.hover);
        }
        if response.has_focus() {
            p.rect_stroke(rect, 5.0, egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        }
        let ink = if response.hovered() { t.accent } else { t.text_dim };
        let c = rect.center();
        let r = 6.5_f32;
        let at = |deg: f32| c + vec2(deg.to_radians().cos() * r, deg.to_radians().sin() * r);
        let arc: Vec<egui::Pos2> = (0..=20).map(|k| at(-60.0 + 290.0 * k as f32 / 20.0)).collect();
        p.add(egui::Shape::line(arc, egui::Stroke::new(1.8, ink)));
        // The arrowhead at the arc's start, pointing along it.
        let tip = at(-60.0);
        let along = vec2((-60.0_f32 + 90.0).to_radians().cos(), (-60.0_f32 + 90.0).to_radians().sin());
        let side = vec2(-along.y, along.x);
        p.add(egui::Shape::convex_polygon(vec![tip - along * 3.5, tip + side * 3.5, tip - side * 3.5], ink, egui::Stroke::NONE));
    }
    response
}

/// On a revision hub exam question slide: what it shows, and another question like it.
fn exam_slide(app: &mut SlideApp, ui: &mut Ui, index: usize, tag: Option<ExamTag>) {
    let t = Tokens::get(ui.ctx());
    heading(ui, "Exam questions");
    match &tag {
        Some(tag) => {
            for (label, value) in [("Strand", &tag.strand), ("Skill", &tag.skill), ("Tier", &tag.tier)] {
                if !value.is_empty() {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(label).color(t.text_dim));
                        ui.label(value);
                    });
                }
            }
            if tag.marks > 0 {
                hint(ui, &t, &format!("{} mark{}", tag.marks, if tag.marks == 1 { "" } else { "s" }));
            }
        }
        None => hint(ui, &t, "This slide was made before exam slides remembered their skill, so another question can be of any skill."),
    }
    ui.add_space(4.0);
    let enabled = app.hub_exam().is_some();
    let b = egui::Button::new(RichText::new("Another question").color(t.accent_text)).fill(t.accent).min_size(vec2(ui.available_width(), 32.0));
    if ui.add_enabled(enabled, b).on_hover_text("Swap it for another exam question of the same skill and tier").clicked() {
        run(app, "slide.hubExamQuestion", json!({"reroll": true, "index": index, "seed": fresh_seed()}));
    }
    if !enabled {
        hint(ui, &t, NO_EXAM_QUESTIONS);
    }
}

/// A new revision hub exam question slide, by strand, skill and tier.
fn new_exam(app: &mut SlideApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    heading(ui, "Exam questions");
    let Some(hub) = app.hub_exam() else {
        hint(ui, &t, NO_EXAM_QUESTIONS);
        return;
    };
    let st = &mut app.maths.qpane;
    let strands = exam_library::strands(&hub.exam);
    let combo = |ui: &mut Ui, id: &str, any: &str, value: &mut String, choices: &[String]| -> bool {
        let before = value.clone();
        let r = egui::ComboBox::from_id_salt(("qpane-exam", id))
            .selected_text(if value.is_empty() { any } else { value.as_str() })
            .width(ui.available_width().min(260.0))
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(value, String::new(), any);
                for c in choices {
                    ui.selectable_value(value, c.clone(), c);
                }
            });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, any.trim_start_matches("Any ")));
        *value != before
    };
    if combo(ui, "strand", "Any strand", &mut st.exam_strand, &strands) {
        st.exam_skill.clear();
    }
    let skills = exam_library::skills(&hub.exam, Some(st.exam_strand.as_str()).filter(|s| !s.is_empty()));
    combo(ui, "skill", "Any skill", &mut st.exam_skill, &skills);
    let tier = st.exam_tier.clone();
    if let Some(v) = chips(ui, tier.as_str(), &[("", "Any tier", true), ("Foundation", "Foundation", true), ("Higher", "Higher", true)]) {
        st.exam_tier = v.to_string();
    }
    let opt = |s: &String| Some(s.clone()).filter(|s| !s.is_empty());
    let q = Query { strand: opt(&st.exam_strand), skill: opt(&st.exam_skill), tier: opt(&st.exam_tier), ..Query::default() };
    let n = exam_library::search(&hub.exam, &q, usize::MAX).len();
    hint(
        ui,
        &t,
        &match n {
            0 => "No exam question for this choice.".to_string(),
            1 => "1 exam question for this choice.".to_string(),
            n => format!("{n} exam questions for this choice; one is picked at random."),
        },
    );
    let b = egui::Button::new("Insert exam question").min_size(vec2(ui.available_width(), 30.0));
    if ui.add_enabled(n > 0, b).clicked() {
        run(app, "slide.hubExamQuestion", json!({"strand": q.strand, "skill": q.skill, "tier": q.tier, "seed": fresh_seed()}));
    }
}
