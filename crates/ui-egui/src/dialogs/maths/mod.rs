//! The maths edition's dialogs (Get Ready, Choose a Skill, Manage Questions, Exam Question, the
//! Question Library, its own Equation dialog, the Graph dialog, Update) and its additions to Preferences. Upstream's
//! `dialogs.rs` asks here first: [`title`], [`body`] and the Preferences hooks.

mod diagram;
mod equation;
pub(crate) mod exam_library;
mod exam_question;
pub(crate) mod function_graph;
mod get_ready;
pub(crate) mod insert_questions;
mod practice;
pub(crate) mod question_pane;
mod taught;

use egui::{Color32, Ui, vec2};
use serde_json::Value;

use crate::SlideApp;
use crate::theme::{self, Tokens};

#[cfg(test)]
pub(crate) use get_ready::shows_as_for_tests;

/// Ask for a text file for `purpose` (`curriculum`, `questions` or `handwriting`). The text arrives
/// on a later pass, for [`take_text`].
pub(crate) fn pick_text(app: &mut SlideApp, purpose: &'static str) {
    app.pick_and_apply_text(purpose);
}

/// The text the browser read for `purpose`, once, when it has arrived.
pub(crate) fn take_text(app: &mut SlideApp, purpose: &str) -> Option<Result<String, String>> {
    if app.maths.picked_text.as_ref().is_some_and(|(p, _)| *p == purpose) {
        return app.maths.picked_text.take().map(|(_, t)| t);
    }
    None
}

/// A file the browser read for a maths dialog (see [`pick_text`]).
pub(crate) fn text_arrived(app: &mut SlideApp, purpose: &'static str, bytes: &[u8]) {
    app.maths.picked_text = Some((purpose, text(bytes.to_vec())));
}

/// A new seed for questions, as the dialogs make them.
pub(crate) fn get_ready_seed() -> u64 {
    get_ready::fresh_seed()
}

fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| "that file is not text".to_string())
}

/// A maths edition dialog that is open. These are plain egui windows the fork draws itself, beside
/// the framework dialogs of upstream's forms.
#[derive(Clone, Debug)]
pub struct Dialog {
    pub id: String,
    pub params: Value,
    /// Field values while the dialog is open.
    pub fields: std::collections::HashMap<String, String>,
}

impl Dialog {
    pub fn new(id: &str) -> Self {
        Dialog { id: id.into(), params: Value::Null, fields: Default::default() }
    }

    fn get(&mut self, k: &str, default: &str) -> String {
        self.fields.entry(k.into()).or_insert_with(|| default.to_string()).clone()
    }
}

/// Opens `id` when it is one of the maths edition's dialogs.
pub(super) fn open(app: &mut SlideApp, id: &str, params: &Value) -> bool {
    if title(id).is_none() {
        return false;
    }
    app.maths.dialog = Some(Dialog { params: params.clone(), ..Dialog::new(id) });
    true
}

/// The window title of a maths edition dialog.
fn title(id: &str) -> Option<&'static str> {
    Some(match id {
        "equation" => "Equation",
        function_graph::ID => "Graph of a Function",
        "getReady" => "Get Ready Starter",
        "examQuestion" => "Exam Question",
        "examLibrary" => "Question Library",
        "practice" => "Practice Questions",
        "insertQuestions" => "Insert Questions",
        "chooseSkill" => "Choose a Skill",
        "questionBank" => "Manage Questions",
        "update" => "Update DeckCraft",
        "numberLine" => "Number Line",
        "coordinateGrid" => "Coordinate Grid",
        _ => return None,
    })
}

/// Draws the open maths dialog; called once a pass after the window's own UI.
pub(crate) fn show(app: &mut SlideApp, ctx: &egui::Context) {
    let Some(mut d) = app.maths.dialog.take() else { return };
    let mut open = true;
    let mut close = false;
    let mut window = egui::Window::new(title(&d.id).unwrap_or("DeckCraft"))
        .id(egui::Id::unique(("maths_dialog", d.id.clone())))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -40.0))
        .open(&mut open);
    if d.id == "examLibrary" {
        window = window.default_size(vec2(980.0, 640.0)).min_width(940.0).min_height(600.0);
    }
    window.show(ctx, |ui| {
        ui.set_min_width(340.0);
        close = body(app, ui, &mut d);
    });
    let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    // A body may have opened another dialog (Choose a Skill from Get Ready): that one stays.
    if open && !close && !escape && app.maths.dialog.is_none() {
        app.maths.dialog = Some(d);
    }
}

/// Draw dialog `d`; true when it should close.
fn body(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    match d.id.as_str() {
        "equation" => equation::equation_dialog(app, ui, d),
        function_graph::ID => function_graph::dialog(app, ui, d),
        "getReady" => get_ready::get_ready_dialog(app, ui, d),
        "examQuestion" => exam_question::exam_question_dialog(app, ui, d),
        "examLibrary" => exam_library::dialog(app, ui, d),
        "practice" => practice::practice_dialog(app, ui, d),
        "insertQuestions" => insert_questions::dialog(app, ui, d),
        "chooseSkill" => get_ready::choose_skill_dialog(app, ui, d),
        "questionBank" => get_ready::question_bank_dialog(app, ui, d),
        "update" => crate::maths::update_ui::dialog(app, ui),
        "numberLine" => diagram::number_line_dialog(app, ui, d),
        "coordinateGrid" => diagram::grid_dialog(app, ui, d),
        _ => true,
    }
}

fn buttons(ui: &mut Ui, ok_label: &str) -> (bool, bool) {
    buttons_if(ui, ok_label, true)
}

/// Draw a labelled single-line field bound to `key`, falling back to `default`, and store the
/// edited value in the dialog.
fn field(ui: &mut Ui, d: &mut Dialog, label: &str, key: &str, default: &str) {
    let mut v = d.get(key, default);
    ui.horizontal(|ui| {
        let l = ui.add_sized(vec2(120.0, 20.0), egui::Label::new(label));
        ui.add(egui::TextEdit::singleline(&mut v).desired_width(180.0)).labelled_by(l.id);
    });
    d.fields.insert(key.into(), v);
}

fn check(ui: &mut Ui, d: &mut Dialog, label: &str, key: &str, default: bool) -> bool {
    let mut v = d.get(key, if default { "1" } else { "0" }) == "1";
    ui.checkbox(&mut v, label);
    d.fields.insert(key.into(), if v { "1".into() } else { "0".into() });
    v
}

/// OK and Cancel, with OK greyed out until there is something to do.
pub(super) fn buttons_if(ui: &mut Ui, ok_label: &str, can_ok: bool) -> (bool, bool) {
    let mut ok = false;
    let mut cancel = false;
    ui.add_space(8.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let t = Tokens::get(ui.ctx());
        // The one main action is a filled accent button; the way out is quiet text.
        let go = ui.add_enabled(
            can_ok,
            egui::Button::new(egui::RichText::new(ok_label).color(t.accent_text).font(theme::bold(13.0)))
                .fill(t.accent)
                .corner_radius(theme::radius::CONTROL)
                .min_size(vec2(88.0, 32.0)),
        );
        if can_ok && (go.clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter))) {
            ok = true;
        }
        if ui.add(egui::Button::new(egui::RichText::new("Cancel").color(t.text_dim)).fill(Color32::TRANSPARENT).min_size(vec2(80.0, 32.0))).clicked()
        {
            cancel = true;
        }
    });
    (ok, cancel)
}
