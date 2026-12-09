//! Which questions the maths dialogs use: those imported from the Y11 revision hub, when there is
//! an import, or the built-in bank (`deckcraft_engine::hub_bank`).
//!
//! The host says where imports live ([`MathsApp::hub_dir`]: the Mac app's settings folder/`hub`);
//! a private web build carries its import inside (`deckcraft-web`'s `school.rs`). The teacher's
//! choice ([`MathsUi::question_source`]) is kept with the other settings. The Question Library
//! reads the hub's exam questions too, unless the teacher chose built-in.
//!
//! [`MathsApp::hub_dir`]: super::app::MathsApp::hub_dir
//! [`MathsUi::question_source`]: super::app::MathsUi::question_source

use serde_json::{Value, json};

use crate::SlideApp;

/// [`super::app::MathsUi::question_source`] when the teacher chose the built-in questions.
pub const BUILT_IN: &str = "built-in";

/// The UI commands this module runs (see `super::app::owns`).
pub(crate) const COMMANDS: [&str; 3] = ["app.useHubQuestions", "app.useBuiltInQuestions", "app.reimportQuestions"];

impl SlideApp {
    /// At start: use the imported hub questions when there are some and the teacher has not chosen
    /// the built-in ones. No import (or a damaged one) leaves the built-in questions in use.
    pub fn load_hub_questions(&mut self) {
        if self.ui.maths.question_source == BUILT_IN {
            return;
        }
        if let Some(dir) = self.maths.hub_dir.clone()
            && let Err(e) = self.session.execute("bank.hubLoad", &json!({"dir": dir}))
        {
            log::info!("no imported revision hub questions: {e}");
        }
    }

    /// Run one of [`COMMANDS`].
    pub(crate) fn run_question_source(&mut self, id: &str) -> Result<Value, String> {
        let v = match id {
            "app.useBuiltInQuestions" => {
                self.ui.maths.question_source = BUILT_IN.into();
                self.session.execute("bank.useBuiltIn", &json!({})).map_err(|e| e.to_string())?
            }
            "app.useHubQuestions" | "app.reimportQuestions" => {
                let dir = self.maths.hub_dir.clone().ok_or("this copy of DeckCraft has no imported revision hub questions")?;
                let cmd = if id == "app.reimportQuestions" { "bank.hubImport" } else { "bank.hubLoad" };
                let v = self.session.execute(cmd, &json!({"dir": dir})).map_err(|e| e.to_string())?;
                self.ui.maths.question_source.clear();
                v
            }
            _ => return Err(format!("unknown UI command `{id}`")),
        };
        self.maths.exam_lib = Default::default();
        let line = self.question_source_line();
        self.set_status(line);
        Ok(v)
    }

    /// “Questions from: Y11 revision hub (553 questions, imported …)”, for the dialogs and the
    /// status bar.
    pub fn question_source_line(&self) -> String {
        match &self.session.hub_bank {
            Some(hub) => {
                let mut extra = vec![format!("{} questions", hub.from_hub)];
                if hub.exam_count > 0 {
                    extra.push(format!("{} exam questions", hub.exam_count));
                }
                if !hub.imported_at.is_empty() {
                    extra.push(format!("imported {}", hub.imported_at));
                }
                let years = if hub.fallback_years.is_empty() { String::new() } else { format!("; built-in for {}", hub.fallback_years.join(", ")) };
                format!("Questions from: {} ({}){years}", hub.label, extra.join(", "))
            }
            None => "Questions from: the built-in question bank".into(),
        }
    }

    /// Whether the teacher can import or switch to the hub's questions here (the Mac app).
    pub fn can_import_hub(&self) -> bool {
        self.maths.hub_dir.is_some()
    }

    /// The Question Library folder in use: the hub's exam questions when they are in use, else
    /// the folder the teacher chose.
    pub fn exam_library_dir(&self) -> String {
        self.session.hub_bank.as_ref().and_then(|h| h.exam_dir.clone()).unwrap_or_else(|| self.ui.maths.exam_library_dir.clone())
    }
}
