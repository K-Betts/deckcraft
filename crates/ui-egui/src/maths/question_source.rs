//! Which questions the maths dialogs use: the Y11 revision hub's, when this build has them baked
//! in, or the built-in practice questions and no exam questions (`deckcraft_engine::hub_bank`).
//!
//! The host gives the baked questions as it starts: the Mac app from its own binary
//! (`apps/deckcraft/src/maths/hub.rs`), a private web build from its `school.json`. Nothing is
//! imported or switched at run time; a build made without them (every public one) says so.

use std::sync::Arc;

use deckcraft_engine::hub_bank::HubBank;

use crate::SlideApp;

impl SlideApp {
    /// Use the revision hub's questions baked into this build.
    pub fn use_baked_hub(&mut self, hub: HubBank) {
        self.session.hub_bank = Some(Arc::new(hub));
        self.maths.exam_lib = Default::default();
    }

    /// “Questions from: Y11 revision hub (553 questions, 3509 exam questions, imported …)”, for
    /// the dialogs.
    pub fn question_source_line(&self) -> String {
        match &self.session.hub_bank {
            Some(hub) => {
                let mut extra = vec![format!("{} questions", hub.from_hub)];
                if !hub.exam.is_empty() {
                    extra.push(format!("{} exam questions", hub.exam.len()));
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

    /// The revision hub's exam questions, when this build has some.
    pub fn hub_exam(&self) -> Option<Arc<HubBank>> {
        self.session.hub_bank.clone().filter(|h| !h.exam.is_empty())
    }

    /// Whether this copy has the revision hub's questions built in, so that an update published
    /// for everyone (which has none) would take them away.
    pub fn hub_baked(&self) -> bool {
        self.session.hub_bank.as_ref().is_some_and(|h| h.baked)
    }
}

/// What the exam question dialogs say when this build has no exam questions.
pub const NO_EXAM_QUESTIONS: &str = "This copy of DeckCraft has no exam questions. They come from the Y11 revision hub and are built into the \
     school's own copy of the app (see tools/hub-import in DeckCraft's source). You can still insert a blank exam question to type into.";
