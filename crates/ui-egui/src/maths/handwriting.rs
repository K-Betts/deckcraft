//! The teacher's handwriting profile while the app runs: when it is saved, and moving it between
//! computers as a file. The host keeps it (`handwriting.json` on the desktop, local storage in the
//! browser) through [`MathsServices::keep_handwriting`](super::app::MathsServices). The training
//! screen is [`super::handwriting_ui`].
//!
//! Nothing here serialises the profile every frame: each change bumps a revision number, and it
//! is written only when that number has moved.

use egui::Pos2;
use serde_json::{Value, json};

use super::handwriting_ui::{Page, Training};
use super::ink_profile::{Guide, Profile};
use crate::dialogs::maths::{pick_text, take_text};
use crate::{PickKind, SlideApp};

/// Keeps the stored profile: `Some(text)` writes it, `None` removes it.
pub type KeepFn = Box<dyn FnMut(Option<&str>) -> Result<(), String>>;

/// The file name an exported profile is offered under.
pub const EXPORT_NAME: &str = "my-handwriting.json";
/// The purpose the file pickers are asked with.
pub(crate) const PURPOSE: &str = "handwriting";

const LOCKED: &str = "The saved handwriting can't be read by this version of DeckCraft, so it has been left alone. \
                      Update DeckCraft, or delete the profile to start again.";

/// The running app's handwriting profile.
#[derive(Default)]
pub struct Handwriting {
    profile: Profile,
    /// Moves on every change.
    revision: u64,
    /// The revision the host was last asked to keep.
    tried: u64,
    /// The revision the host last kept successfully.
    kept: u64,
    /// There is stored handwriting that could not be read. It is never written over; only
    /// deleting it (which the teacher confirms) unlocks the profile.
    locked: bool,
    /// Why the last save failed.
    save_error: Option<String>,
}

impl Handwriting {
    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_locked(&self) -> bool {
        self.locked
    }

    /// Why the profile could not be saved the last time, if it could not.
    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }

    /// Take in the text the host had stored. Text that is not a readable profile locks it.
    pub fn load(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        match Profile::from_json(text) {
            Some(p) => {
                self.profile = p;
                self.locked = false;
                self.revision += 1;
                self.tried = self.revision;
                self.kept = self.revision;
            }
            None => self.lock(),
        }
    }

    /// The host has stored handwriting it could not read.
    pub fn lock(&mut self) {
        self.locked = true;
    }

    /// Add an example of `symbol`; false if the profile is locked or the ink cannot be used.
    pub fn add_sample(&mut self, symbol: char, strokes: &[Vec<Pos2>], guide: Guide) -> bool {
        let added = !self.locked && self.profile.add_sample(symbol, strokes, guide);
        self.revision += u64::from(added);
        added
    }

    /// Replace every example of `symbol` with this one; nothing is lost if the ink is unusable.
    pub fn retrain(&mut self, symbol: char, strokes: &[Vec<Pos2>], guide: Guide) -> bool {
        let mut fresh = self.profile.clone();
        fresh.clear_symbol(symbol);
        let added = !self.locked && fresh.add_sample(symbol, strokes, guide);
        if added {
            self.profile = fresh;
            self.revision += 1;
        }
        added
    }

    pub fn remove_last_sample(&mut self, symbol: char) -> bool {
        let removed = !self.locked && self.profile.remove_last_sample(symbol);
        self.revision += u64::from(removed);
        removed
    }

    /// Use `profile` instead (an import). False if the profile is locked.
    pub fn replace(&mut self, profile: Profile) -> bool {
        if self.locked {
            return false;
        }
        self.profile = profile;
        self.revision += 1;
        true
    }

    /// Forget the handwriting, including stored handwriting that could not be read.
    pub fn delete(&mut self) {
        self.profile = Profile::default();
        self.locked = false;
        self.revision += 1;
    }

    /// Whether there are changes the host has not kept.
    pub fn is_unsaved(&self) -> bool {
        !self.locked && self.revision != self.kept
    }

    /// What the host should store now: `None` to remove the stored profile.
    pub fn stored_text(&self) -> Option<String> {
        (!self.profile.is_empty()).then(|| self.profile.to_json())
    }
}

/// The symbols and samples in a profile.
pub(crate) fn counts(profile: &Profile) -> (usize, usize) {
    (profile.symbols().count(), profile.sample_count())
}

/// A profile from the text of a chosen file.
pub(crate) fn read_import(text: &str) -> Result<Profile, String> {
    let profile = Profile::from_json(text.trim_start_matches('\u{feff}'))
        .ok_or_else(|| "That file is not a handwriting profile, or it came from a newer DeckCraft.".to_string())?;
    if profile.is_empty() {
        return Err("That file holds no handwriting samples.".into());
    }
    Ok(profile)
}

impl SlideApp {
    /// Hand a changed profile to the host. Each change is tried once; a failure is shown on the
    /// training screen and tried again after the next change.
    pub(crate) fn keep_handwriting(&mut self) {
        let hw = &mut self.maths.handwriting;
        if hw.locked || hw.revision == hw.tried {
            return;
        }
        let Some(keep) = self.services.maths.keep_handwriting.as_mut() else {
            hw.tried = hw.revision;
            hw.save_error = Some("there is nowhere to store it here".into());
            return;
        };
        hw.tried = hw.revision;
        let text = hw.stored_text();
        match keep(text.as_deref()) {
            Ok(()) => {
                hw.kept = hw.revision;
                hw.save_error = None;
            }
            Err(e) => {
                log::warn!("handwriting not saved: {e}");
                hw.save_error = Some(e);
            }
        }
    }

    /// Open the training screen (over the editor or over a running show), or close it.
    pub fn set_handwriting_training(&mut self, on: bool) {
        if !on {
            self.maths.training = None;
        } else if self.maths.training.is_none() {
            self.maths.training = Some(Training::new(self.maths.handwriting.profile()));
        }
    }

    /// A message for wherever the teacher is looking: the training screen, else the status bar.
    pub(crate) fn handwriting_says(&mut self, message: String, error: bool) {
        match self.maths.training.as_mut() {
            Some(t) => t.message = Some((message, error)),
            None => self.set_status(message),
        }
    }

    /// Save a copy of the profile as a file the teacher chooses (a download in the browser).
    pub(crate) fn export_handwriting(&mut self) -> Result<(), String> {
        if self.maths.handwriting.is_locked() {
            return Err(LOCKED.into());
        }
        let profile = self.maths.handwriting.profile();
        if profile.is_empty() {
            return Err("There is no handwriting to export yet.".into());
        }
        let text = profile.to_json();
        let bytes = text.clone().into_bytes();
        let asked = self.pick_then(PickKind::Save(EXPORT_NAME.into()), move |app, path| {
            let Some(path) = path else { return };
            let wrote = match app.services.write.as_mut() {
                Some(write) => write(&path, text.as_bytes()),
                None => Err("this window cannot write files".into()),
            };
            match wrote {
                Ok(()) => app.handwriting_says("Handwriting exported.".into(), false),
                Err(e) => app.handwriting_says(format!("The export failed: {e}"), true),
            }
        });
        if asked {
            return Ok(());
        }
        let Some(download) = self.services.download.as_mut() else { return Err("This window cannot save files.".into()) };
        download(EXPORT_NAME, &bytes);
        self.handwriting_says(format!("{EXPORT_NAME} is in your downloads."), false);
        Ok(())
    }

    /// Ask for a profile file. It arrives now or on a later pass (see [`Self::poll_handwriting_import`]).
    pub(crate) fn pick_handwriting_import(&mut self) -> Result<(), String> {
        if self.maths.handwriting.is_locked() {
            return Err(LOCKED.into());
        }
        if !crate::dialogs::maths::can_pick_text(self) {
            return Err("This window cannot open files.".into());
        }
        self.set_handwriting_training(true);
        if let Some(t) = self.maths.training.as_mut() {
            t.page = Page::Symbols;
        }
        if let Some(text) = pick_text(self, PURPOSE) {
            self.offer_handwriting_import(text);
        }
        Ok(())
    }

    pub(crate) fn poll_handwriting_import(&mut self) {
        if let Some(text) = take_text(self, PURPOSE) {
            self.offer_handwriting_import(text);
        }
    }

    /// A chosen file: take it at once when there is nothing to lose, else ask first.
    fn offer_handwriting_import(&mut self, text: Result<String, String>) {
        match text.and_then(|t| read_import(&t)) {
            Err(e) => self.handwriting_says(e, true),
            Ok(profile) if self.maths.handwriting.profile().is_empty() => self.import_handwriting(profile),
            Ok(profile) => {
                if let Some(t) = self.maths.training.as_mut() {
                    t.ask_to_import(profile);
                }
            }
        }
    }

    pub(crate) fn import_handwriting(&mut self, profile: Profile) {
        let (symbols, samples) = counts(&profile);
        if !self.maths.handwriting.replace(profile) {
            self.handwriting_says(LOCKED.into(), true);
            return;
        }
        if let Some(t) = self.maths.training.as_mut() {
            t.profile_replaced(self.maths.handwriting.profile());
        }
        self.keep_handwriting();
        self.handwriting_says(format!("Imported {samples} samples of {symbols} symbols."), false);
    }

    pub(crate) fn delete_handwriting(&mut self) {
        self.maths.handwriting.delete();
        if let Some(t) = self.maths.training.as_mut() {
            t.profile_replaced(self.maths.handwriting.profile());
        }
        self.keep_handwriting();
        self.handwriting_says("Handwriting profile deleted.".into(), false);
    }

    /// The `handwriting.*` UI commands.
    pub(crate) fn run_handwriting(&mut self, id: &str, p: &Value) -> Result<Value, String> {
        match id {
            "handwriting.train" => {
                let on = self.flag(p, self.maths.training.is_some());
                self.set_handwriting_training(on);
            }
            "handwriting.export" => self.export_handwriting()?,
            "handwriting.import" => match p.get("json").and_then(Value::as_str) {
                Some(text) => {
                    if self.maths.handwriting.is_locked() {
                        return Err(LOCKED.into());
                    }
                    let profile = read_import(text)?;
                    let (symbols, samples) = counts(&profile);
                    self.import_handwriting(profile);
                    return Ok(json!({"symbols": symbols, "samples": samples}));
                }
                None => self.pick_handwriting_import()?,
            },
            "handwriting.delete" => {
                if p.get("confirm").and_then(Value::as_bool) != Some(true) {
                    return Err("deleting the handwriting profile needs {\"confirm\": true}".into());
                }
                self.delete_handwriting();
            }
            _ => return Err(format!("unknown UI command `{id}`")),
        }
        Ok(Value::Null)
    }
}

/// Shown while the stored profile is locked.
pub(crate) fn locked_message() -> &'static str {
    LOCKED
}
