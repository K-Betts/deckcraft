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

    /// Run one of [`COMMANDS`]. A re-import starts on a thread of its own and returns at once
    /// (`{started: true}`); [`SlideApp::poll_hub_import`] uses its result when it is done. With
    /// `wait: true` (scripts) it runs to the end first. `revisionSite` and `hub` point the importer
    /// at other folders.
    pub(crate) fn run_question_source(&mut self, id: &str, p: &Value) -> Result<Value, String> {
        let v = match id {
            "app.useBuiltInQuestions" => {
                self.ui.maths.question_source = BUILT_IN.into();
                self.session.execute("bank.useBuiltIn", &json!({})).map_err(|e| e.to_string())?
            }
            "app.useHubQuestions" => {
                let dir = self.maths.hub_dir.clone().ok_or("this copy of DeckCraft has no imported revision hub questions")?;
                let v = self.session.execute("bank.hubLoad", &json!({"dir": dir})).map_err(|e| e.to_string())?;
                self.ui.maths.question_source.clear();
                v
            }
            "app.reimportQuestions" => return self.start_hub_import(p),
            _ => return Err(format!("unknown UI command `{id}`")),
        };
        self.after_source_change();
        Ok(v)
    }

    fn after_source_change(&mut self) {
        self.maths.exam_lib = Default::default();
        let line = self.question_source_line();
        self.set_status(line);
    }

    /// Whether a re-import is running.
    pub fn hub_importing(&self) -> bool {
        self.maths.hub_import.is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_hub_import(&mut self, p: &Value) -> Result<Value, String> {
        let dir = self.maths.hub_dir.clone().ok_or("this copy of DeckCraft has nowhere to import the revision hub questions into")?;
        if self.hub_importing() {
            return Err("the questions are already being imported".into());
        }
        let text = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_string);
        let (site, hub) = (text("revisionSite"), text("hub"));
        let (tx, rx) = std::sync::mpsc::channel();
        self.maths.hub_import = Some(rx);
        self.maths.hub_import_note = None;
        let work = move || {
            let r = deckcraft_engine::hub_bank::run_importer(&dir, site.as_deref(), hub.as_deref());
            let _ = tx.send(r);
        };
        if p.get("wait").and_then(Value::as_bool).unwrap_or(false) {
            work();
            self.poll_hub_import();
            return match &self.maths.hub_import_note {
                Some(Ok(report)) => Ok(json!({"done": true, "report": report})),
                Some(Err(e)) => Err(e.clone()),
                None => Err("the import did not report back".into()),
            };
        }
        if let Err(e) = std::thread::Builder::new().name("hub-import".into()).spawn(work) {
            self.maths.hub_import = None;
            return Err(format!("the import could not start: {e}"));
        }
        self.set_status("Importing the revision hub questions…");
        Ok(json!({"started": true}))
    }

    #[cfg(target_arch = "wasm32")]
    fn start_hub_import(&mut self, _p: &Value) -> Result<Value, String> {
        Err("importing from the revision hub needs the Mac app; this web app uses the questions its site was published with".into())
    }

    /// Every pass: when a re-import has finished, use what it wrote and say how it went.
    pub(crate) fn poll_hub_import(&mut self) {
        let Some(rx) = &self.maths.hub_import else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the import stopped without finishing".into()),
        };
        self.maths.hub_import = None;
        let result = result.and_then(|report| {
            let dir = self.maths.hub_dir.clone().unwrap_or_default();
            self.session.execute("bank.hubLoad", &json!({"dir": dir})).map_err(|e| e.to_string())?;
            self.ui.maths.question_source.clear();
            Ok(report)
        });
        match &result {
            Ok(_) => self.after_source_change(),
            Err(e) => self.set_status(format!("Re-import failed: {e}")),
        }
        self.maths.hub_import_note = Some(result);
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
