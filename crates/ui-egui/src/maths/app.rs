//! The maths edition's part of the app state, its settings and its UI commands. Upstream's
//! `SlideApp`, `UiState` and `Services` each carry one field of these types.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ask_ai, drive_ui, handwriting, handwriting_ui, maths_tools, packs, teacher_overlay, update_ui};
use crate::{SlideApp, theme};

/// Host services only the maths edition uses (`Services::maths`).
#[derive(Default)]
pub struct MathsServices {
    /// Google Drive, when the host was built with it (desktop only). See [`drive_ui`].
    pub drive: Option<Box<dyn drive_ui::DriveBackend>>,
    /// Updating from inside the app, when the host can (installed Mac app). See [`update_ui`].
    pub updates: Option<Box<dyn update_ui::UpdateBackend>>,
    /// Stores the handwriting profile on this computer. See [`handwriting`].
    pub keep_handwriting: Option<handwriting::KeepFn>,
    /// Ask AI's providers, tools and keychain (desktop only). See [`ask_ai`].
    pub ask_ai: Option<Box<dyn ask_ai::AskAiBackend>>,
    /// Save the maths tools' settings; called once, as the app leaves.
    pub keep_tools: Option<Box<dyn FnMut(&maths_tools::MathsToolsSettings)>>,
}

/// The maths edition's saved interface settings (`UiState::maths`, flattened into `ui.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MathsUi {
    /// Light or dark follows the computer's setting (the default). Choosing Light or Dark yourself turns this off.
    pub follow_system: bool,
    /// Teacher Mode keeps its marks and revealer when the slide changes.
    pub keep_annotations_on_advance: bool,
    /// The slide show draws its slides with projector contrast (stronger darks, white whites,
    /// richer colours) for a washed-out classroom projector. Only the picture changes, never the deck.
    pub projector_contrast: bool,
    /// Teacher Mode's pens and highlighters offer colour-blind-safe colours instead of red/green.
    pub colour_safe_pens: bool,
    /// Upstream community links (Discord, app page, source) in Home, Info and About. Off by
    /// default: a school app does not point staff at another product's chat server.
    pub show_community_links: bool,
    /// Subject packs the teacher has switched on (see [`packs`]); empty on a fresh install.
    pub packs: std::collections::BTreeSet<String>,
    /// The Home screen's “teach a subject?” card was dismissed.
    pub subjects_hint_dismissed: bool,
    /// Google Drive features are switched on (Preferences). Off by default: signed out, silent.
    pub drive_enabled: bool,
    /// Ask GitHub for a newer version when DeckCraft starts. Off by default: nothing contacts the
    /// network until the teacher turns this on or presses Check now.
    pub check_for_updates: bool,
    /// The Get Ready starter's last choices, one `(topic, level)` per question; topic "" and level 0 mean any.
    pub get_ready_slots: Vec<(String, u8)>,
    /// Questions the teacher has added to the Get Ready bank (Manage Questions).
    pub my_questions: Vec<deckcraft_engine::questions::Question>,
    /// Question templates the teacher imported from a file (Manage Questions ▸ Import).
    pub my_templates: Vec<deckcraft_engine::template::Template>,
    /// The skill (small step) chosen for each Get Ready question: a `Question::skill_key`, or empty for any.
    pub get_ready_skill: Vec<String>,
    /// Ids of built-in questions the teacher has taken out of the bank.
    pub removed_questions: Vec<String>,
    /// The department's curriculum (a curriculum file's JSON, see `deckcraft_engine::curriculum`),
    /// loaded in the Get Ready dialog; empty until one is loaded.
    pub curriculum: String,
    /// Get Ready: `taught` (plan from the curriculum) or `choose` (each question by hand); empty
    /// until the teacher picks, which means `taught` once a curriculum is loaded.
    pub get_ready_mode: String,
    /// Get Ready's last year group and route, e.g. `Y7` and `Core`.
    pub get_ready_year: String,
    pub get_ready_route: String,
    /// Ask AI's provider, models and local addresses (off by default; keys are in the keychain).
    pub ask_ai: ask_ai::AskAiSettings,
}

impl Default for MathsUi {
    fn default() -> Self {
        MathsUi {
            follow_system: true,
            keep_annotations_on_advance: false,
            projector_contrast: false,
            colour_safe_pens: false,
            show_community_links: false,
            packs: Default::default(),
            subjects_hint_dismissed: false,
            drive_enabled: false,
            check_for_updates: false,
            get_ready_slots: vec![(String::new(), 0); 4],
            my_questions: vec![],
            my_templates: vec![],
            get_ready_skill: vec![String::new(); 4],
            removed_questions: vec![],
            curriculum: String::new(),
            get_ready_mode: String::new(),
            get_ready_year: String::new(),
            get_ready_route: String::new(),
            ask_ai: Default::default(),
        }
    }
}

impl MathsUi {
    /// Bring values read from `ui.json` back within bounds (see `UiState::sanitized`).
    pub fn sanitize(&mut self) {
        self.packs = packs::sanitized(std::mem::take(&mut self.packs));
        self.get_ready_slots.truncate(6);
        if self.get_ready_slots.len() < 2 {
            self.get_ready_slots = MathsUi::default().get_ready_slots;
        }
        for (topic, level) in &mut self.get_ready_slots {
            topic.truncate(60);
            *level = (*level).min(4);
        }
        self.my_questions
            .retain(|q| !q.id.is_empty() && !q.text.trim().is_empty() && deckcraft_engine::questions::DIFFICULTIES.contains(&q.difficulty));
        self.my_questions.truncate(5_000);
        self.my_templates.retain(|t| t.check().is_ok());
        self.my_templates.truncate(2_000);
        self.get_ready_skill.resize(4, String::new());
        for w in &mut self.get_ready_skill {
            w.truncate(200);
        }
        self.removed_questions.truncate(5_000);
        if self.curriculum.len() > 8 << 20 {
            self.curriculum.clear();
        }
        self.ask_ai.sanitize();
        for short in [&mut self.get_ready_mode, &mut self.get_ready_year, &mut self.get_ready_route] {
            if short.len() > 40 {
                short.clear();
            }
        }
    }
}

/// The maths edition's part of the running app (`SlideApp::maths`); none of it is saved here.
#[derive(Default)]
pub struct MathsApp {
    /// The appearance egui was last styled for ([`SlideApp::style_egui`]).
    pub styled: Option<theme::Brightness>,
    /// Tab (`true`) or Shift+Tab pressed in a show, until the show takes it.
    pub step_key: Option<bool>,
    /// The maths dialog that is open.
    pub dialog: Option<crate::dialogs::maths::Dialog>,
    /// Maths tools available to the current local teacher account.
    pub tools: maths_tools::MathsToolsSettings,
    /// The teacher's trained handwriting, for Tidy writing.
    pub handwriting: handwriting::Handwriting,
    /// The handwriting training screen, while it is open.
    pub training: Option<handwriting_ui::Training>,
    pub drive: drive_ui::DriveUi,
    /// The Ask AI pane's chat and requests.
    pub ask_ai: ask_ai::AskAiState,
    pub(crate) update_started: bool,
    /// An update was installed and the teacher chose Restart: close the window on the next frame.
    pub(crate) pending_quit: bool,
    /// Teacher Mode's settings and whiteboard, kept when the show ends, one per deck (by session
    /// id). Slide ink is not here: it lives on the slides, so it can never reach another deck.
    pub teacher_stash: std::collections::HashMap<u64, teacher_overlay::TeacherOverlay>,
    /// Insert › Question Library: the last search among the revision hub's exam questions.
    pub(crate) exam_lib: crate::dialogs::maths::exam_library::LibState,
    /// The Questions pane's choices (`dialogs/maths/question_pane.rs`).
    pub(crate) qpane: crate::dialogs::maths::question_pane::PaneState,
    /// A text file the browser read for a maths dialog: `(purpose, its text or why not)`.
    pub(crate) picked_text: Option<(&'static str, Result<String, String>)>,
}

/// Narrower than this (in points) is a phone held upright: panels give way to the slide.
pub const COMPACT_WIDTH: f32 = 640.0;

pub fn is_compact(width: f32) -> bool {
    width < COMPACT_WIDTH
}

/// The maths edition's UI commands (listed in `UI_COMMANDS`), run by `SlideApp::run_ui`.
pub(crate) fn owns(id: &str) -> bool {
    id.starts_with("ai.")
        || matches!(
            id,
            "view.appearance"
                | "show.teacher"
                | "app.pack"
                | "app.updates"
                | "update.check"
                | "update.install"
                | "update.restart"
                | "app.drive"
                | "drive.signIn"
                | "drive.cancel"
                | "drive.signOut"
                | "drive.refresh"
                | "drive.open"
                | "drive.save"
                | "app.dismissSubjectsHint"
                | "app.communityLinks"
                | "show.teacherKeep"
                | "show.projector"
                | "show.teacherColourSafe"
                | "handwriting.train"
                | "handwriting.export"
                | "handwriting.import"
                | "handwriting.delete"
        )
}

impl SlideApp {
    /// Run one of the commands [`owns`] names.
    pub(crate) fn run_maths(&mut self, id: &str, p: &Value) -> Result<Value, String> {
        match id {
            "view.appearance" => match p.get("mode").and_then(Value::as_str) {
                Some("system") => self.ui.maths.follow_system = true,
                Some("light") => (self.ui.maths.follow_system, self.ui.brightness) = (false, theme::Brightness::Light),
                Some("dark") => (self.ui.maths.follow_system, self.ui.brightness) = (false, theme::Brightness::Dark),
                _ => return Err("mode must be system, light or dark".into()),
            },
            "show.teacher" => {
                let on = self.flag(p, self.show.as_ref().is_some_and(|s| s.teacher.is_some()));
                self.set_teacher_mode(on);
            }
            "app.pack" => {
                let id = p.get("id").and_then(Value::as_str).unwrap_or_default();
                if packs::find(id).is_none() {
                    return Err(format!("unknown subject pack “{id}”"));
                }
                let on = self.flag(p, self.pack_on(id));
                if on {
                    self.ui.maths.packs.insert(id.to_string());
                } else {
                    self.ui.maths.packs.remove(id);
                }
            }
            "app.updates" => self.ui.maths.check_for_updates = self.flag(p, self.ui.maths.check_for_updates),
            "update.check" | "update.install" | "update.restart" => return self.run_update(id),
            "app.drive" => {
                self.ui.maths.drive_enabled = self.flag(p, self.ui.maths.drive_enabled);
                if !self.ui.maths.drive_enabled {
                    self.maths.drive = Default::default();
                }
            }
            "drive.signIn" | "drive.cancel" | "drive.signOut" | "drive.refresh" | "drive.open" | "drive.save" => return self.run_drive(id, p),
            id if id.starts_with("ai.") => return self.run_ask_ai(id, p),
            "app.dismissSubjectsHint" => self.ui.maths.subjects_hint_dismissed = true,
            "app.communityLinks" => self.ui.maths.show_community_links = self.flag(p, self.ui.maths.show_community_links),
            "show.teacherKeep" => self.ui.maths.keep_annotations_on_advance = self.flag(p, self.ui.maths.keep_annotations_on_advance),
            "show.projector" => {
                self.ui.maths.projector_contrast = self.flag(p, self.ui.maths.projector_contrast);
                return Ok(serde_json::json!({"on": self.ui.maths.projector_contrast}));
            }
            "show.teacherColourSafe" => {
                self.ui.maths.colour_safe_pens = self.flag(p, self.ui.maths.colour_safe_pens);
                return Ok(serde_json::json!({"on": self.ui.maths.colour_safe_pens}));
            }
            "handwriting.train" | "handwriting.export" | "handwriting.import" | "handwriting.delete" => return self.run_handwriting(id, p),
            _ => return Err(format!("unknown UI command `{id}`")),
        }
        Ok(Value::Null)
    }

    /// Whether the subject pack `id` is switched on.
    pub fn pack_on(&self, id: &str) -> bool {
        self.ui.maths.packs.contains(id)
    }

    /// Teacher Mode is the slide show with the annotation overlay on top. Turning it on starts a
    /// show at the current slide when none is running; turning it off puts the overlay away.
    pub fn set_teacher_mode(&mut self, on: bool) {
        if on && self.show.is_none() {
            let from = self.session.active().map(|d| d.selection.slide).unwrap_or(0);
            self.start_show(from, false);
        }
        if on {
            // This deck's settings and board from the last time, and the ink saved on its slides.
            let open: Vec<u64> = self.session.documents().iter().map(|d| d.uid).collect();
            self.maths.teacher_stash.retain(|uid, _| open.contains(uid));
            let uid = self.session.active().map(|d| d.uid);
            let mut t = uid.and_then(|u| self.maths.teacher_stash.remove(&u)).unwrap_or_default();
            t.forget_slide_marks();
            t.timers.clear();
            if let (Some(uid), Some(doc)) = (uid, self.session.active()) {
                t.bind_deck(uid);
                for (i, slide) in doc.doc.slides.iter().enumerate() {
                    if let Some(text) = deckcraft_engine::cmd::teacher_ink::read_ink(slide) {
                        t.load_stored(i, text);
                    }
                }
            }
            // A browser tab has nowhere to put a presenter window: it would cover the board.
            let one_tab = cfg!(target_arch = "wasm32") && self.services.presenter.is_none();
            if let Some(show) = self.show.as_mut() {
                if one_tab {
                    show.presenter_start = crate::show::PresenterStart::Off;
                    show.presenter = false;
                }
                show.teacher = Some(t);
            }
        } else {
            self.stash_teacher();
        }
    }

    /// The maths windows and overlays are plain egui, which upstream's widgets do not style:
    /// give egui the app's appearance and colours.
    pub(crate) fn style_egui(&mut self, ctx: &egui::Context) {
        if self.maths.styled == Some(self.ui.brightness) {
            return;
        }
        ctx.set_theme(if self.ui.brightness == theme::Brightness::Dark { egui::Theme::Dark } else { egui::Theme::Light });
        theme::apply(ctx, &theme::Tokens::for_brightness(self.ui.brightness));
        self.maths.styled = Some(self.ui.brightness);
    }

    /// In a show, Tab and Shift+Tab reveal and hide lines of working. The framework keeps Tab for
    /// moving focus, so it never reaches the show's commands: take it from the raw input.
    pub(crate) fn take_step_keys(&mut self, raw: &mut egui::RawInput) {
        if self.show.is_none() || self.maths.training.is_some() {
            return;
        }
        raw.events.retain(|event| match event {
            egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. } if !modifiers.command && !modifiers.ctrl && !modifiers.alt => {
                self.maths.step_key = Some(!modifiers.shift);
                false
            }
            _ => true,
        });
    }

    /// Save what the maths tools keep between runs. Part of leaving: on a Mac the process can end
    /// before the host's own exit hook runs.
    pub(crate) fn keep_maths(&mut self) {
        if let Some(keep) = self.services.maths.keep_tools.as_mut() {
            keep(&self.maths.tools);
        }
        // Handwriting is saved after every change; this is a last try if that failed.
        if self.maths.handwriting.is_unsaved() {
            self.keep_handwriting();
        }
    }

    /// A maths dialog or the handwriting screen is up: keys and commands are its own.
    pub(crate) fn maths_has_the_window(&self) -> bool {
        self.maths.dialog.is_some() || self.maths.training.is_some()
    }

    /// Puts the Teacher Mode overlay of a show that is ending (or being turned off) aside.
    pub fn stash_teacher(&mut self) {
        if let Some(t) = self.show.as_mut().and_then(|s| s.teacher.take()) {
            self.put_teacher_away(t);
        }
    }

    /// Teacher Mode is ending: write the ink onto its slides (only of the deck it was made for),
    /// then keep its settings and board for that deck.
    pub fn put_teacher_away(&mut self, mut t: teacher_overlay::TeacherOverlay) {
        t.set_whiteboard(false);
        let Some(deck) = t.deck() else { return };
        if self.session.active().is_some_and(|d| d.uid == deck) {
            for (index, ink) in t.ink_to_store() {
                let _ = self.session.execute("slide.teacherInk", &serde_json::json!({"index": index, "ink": ink}));
            }
        }
        t.forget_slide_marks();
        self.maths.teacher_stash.insert(deck, t);
    }

    /// The format a Save dialog suggests: PowerPoint (`pptx`) for a new presentation, and the
    /// presentation's own format when it already has a `.deckcraft` or `.pptx` file.
    pub fn default_save_format(&self) -> &'static str {
        let path = self.session.active().and_then(|d| d.path.clone()).unwrap_or_default().to_lowercase();
        if path.ends_with(".deckcraft") { "deckcraft" } else { "pptx" }
    }

    /// Start of `logic`: an update was installed and the teacher chose Restart.
    pub(crate) fn maths_quit_if_asked(&mut self, ctx: &egui::Context) {
        if self.maths.pending_quit {
            self.maths.pending_quit = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Every `logic` pass: collect what Google Drive and the updater finished.
    pub(crate) fn poll_maths(&mut self, ctx: &egui::Context) {
        self.poll_drive();
        self.poll_ask_ai(ctx);
        self.poll_updates();
        self.keep_handwriting();
        self.open_question_pane();
    }

    /// Opens the Questions pane when the teacher moves to a question set or exam question slide
    /// (once per slide, so closing it keeps it closed there).
    fn open_question_pane(&mut self) {
        use crate::dialogs::maths::question_pane::{PANE, is_question_slide};
        if self.show.is_some() {
            return;
        }
        let Some(st) = self.session.active() else { return };
        let Some(slide) = st.doc.slides.get(st.selection.slide) else { return };
        let here = (st.uid, u64::from(slide.id.0));
        if self.maths.qpane.seen == Some(here) {
            return;
        }
        let wanted = is_question_slide(slide);
        self.maths.qpane.seen = Some(here);
        if wanted && self.ui.pane.is_none() {
            self.ui.pane = Some(PANE.to_string());
        }
    }

    /// Light or dark follows the computer's setting while the teacher has not chosen one.
    pub(crate) fn follow_system_theme(&mut self, system: Option<egui::Theme>) {
        if self.ui.maths.follow_system
            && let Some(system) = system
        {
            let want = if system == egui::Theme::Dark { theme::Brightness::Dark } else { theme::Brightness::Light };
            if want != self.ui.brightness {
                self.ui.brightness = want;
            }
        }
    }
}
