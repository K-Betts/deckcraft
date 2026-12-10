//! Ask AI: a chat pane that talks to a local model (LM Studio, Ollama), Gemini or Claude and can
//! act on the open deck with the maths tools.
//!
//! The network, the tools and the keychain live in the host (`deckcraft-ai`, injected through
//! `MathsServices::ask_ai`); this file keeps the chat, runs the tools' commands on the window's
//! thread, groups each tool call's changes into one Undo step, and guards what goes to a cloud
//! provider: nothing is sent while Ask AI is off, and a deck goes to a cloud provider only after
//! the teacher confirms it for that deck, with a strong warning when it looks like pupil data.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use deckcraft_engine::file_access::{self, AutomationRoots};
use deckcraft_model::{Presentation, Shape, ShapeKind, Slide};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::SlideApp;

/// The task pane's id (`view.pane {pane: "askAi"}`).
pub const PANE: &str = "askAi";

/// The providers, as `(id, name, where the deck goes)`.
pub const PROVIDERS: [(&str, &str, &str); 4] = [
    ("lmstudio", "LM Studio", "On this Mac"),
    ("ollama", "Ollama", "On this Mac"),
    ("gemini", "Gemini", "Sends to Google (free tier)"),
    ("claude", "Claude", "Sends to Anthropic (paid per use)"),
];

pub fn is_local(provider: &str) -> bool {
    matches!(provider, "lmstudio" | "ollama")
}

pub fn provider_name(provider: &str) -> &'static str {
    PROVIDERS.iter().find(|p| p.0 == provider).map_or("AI", |p| p.1)
}

/// Starter prompts shown in an empty chat.
pub const STARTERS: [&str; 4] =
    ["Make a starter on directed numbers", "Add an answers slide", "Make this slide easier", "Write a worked example for expanding brackets"];

/// The deck's text for the pupil-data check: paragraphs, and each table as rows of cells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AskDeck {
    pub lines: Vec<String>,
    pub tables: Vec<Vec<Vec<String>>>,
}

/// One request.
#[derive(Clone, Debug, PartialEq)]
pub struct AskRequest {
    pub provider: String,
    pub url: String,
    pub model: String,
    /// The open deck's outline and current slide (read-only context).
    pub context: String,
    pub prompt: String,
}

/// What the host reports about a request.
#[derive(Clone, Debug, PartialEq)]
pub enum AskNote {
    Model(String),
    Text(String),
    TextOnly,
    ToolStarted(String),
    /// Run this control call (`engine.execute` or `document.inspect`) and `reply` with the result.
    Control {
        method: String,
        params: Value,
    },
    ToolFinished {
        line: String,
        ok: bool,
        changes: bool,
    },
    Done,
    Stopped,
    Failed(String),
}

/// What the host provides. Every method returns at once; results arrive through `poll`.
pub trait AskAiBackend {
    /// Start a request (the previous one, if any, is abandoned).
    fn send(&mut self, req: AskRequest) -> Result<(), String>;
    fn stop(&mut self);
    /// Forget the conversation.
    fn clear(&mut self);
    /// The result of the last [`AskNote::Control`].
    fn reply(&mut self, result: Result<Value, String>);
    fn poll(&mut self) -> Vec<AskNote>;
    /// A local provider's address, checked: only this computer's addresses pass.
    fn check_url(&self, provider: &str, url: &str) -> Result<String, String>;
    /// Whether a key is saved for a cloud provider (reads the keychain).
    fn has_key(&self, provider: &str) -> Result<bool, String>;
    fn set_key(&mut self, provider: &str, key: &str) -> Result<(), String>;
    fn forget_key(&mut self, provider: &str) -> Result<(), String>;
    /// Why the deck may hold pupil data, or `None`.
    fn pupil_data(&self, deck: &AskDeck) -> Option<String>;
}

/// Ask AI's saved settings (`MathsUi::ask_ai`). No keys: those are in the keychain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AskAiSettings {
    /// Off until the teacher switches it on: no network call before that.
    pub enabled: bool,
    pub provider: String,
    /// Addresses of the local providers, by provider id (empty: the default).
    pub urls: BTreeMap<String, String>,
    /// Chosen models, by provider id (empty: the default).
    pub models: BTreeMap<String, String>,
}

impl Default for AskAiSettings {
    fn default() -> Self {
        AskAiSettings { enabled: false, provider: "lmstudio".into(), urls: BTreeMap::new(), models: BTreeMap::new() }
    }
}

impl AskAiSettings {
    pub fn sanitize(&mut self) {
        if !PROVIDERS.iter().any(|p| p.0 == self.provider) {
            self.provider = "lmstudio".into();
        }
        let known = |k: &String| PROVIDERS.iter().any(|p| p.0 == k);
        self.urls.retain(|k, v| is_local(k) && v.len() < 300);
        self.models.retain(|k, v| known(k) && v.len() < 200);
    }

    pub fn model(&self) -> String {
        self.models.get(&self.provider).cloned().unwrap_or_default()
    }

    pub fn url(&self) -> String {
        self.urls.get(&self.provider).cloned().unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ChatKind {
    You,
    Ai,
    /// Something the AI did to the deck (`ok` false: it failed).
    Activity {
        ok: bool,
    },
    /// A note from DeckCraft (text-only fallback, stopped, the model in use).
    Note,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatItem {
    pub kind: ChatKind,
    pub text: String,
}

/// A message waiting for the teacher to confirm sending this deck to a cloud provider.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub prompt: String,
    pub provider: String,
    pub doc: u64,
    /// Why the deck may hold pupil data.
    pub warning: Option<String>,
}

/// Ask AI's state while the app runs (`MathsApp::ask_ai`); none of it is saved.
#[derive(Default)]
pub struct AskAiState {
    pub chat: Vec<ChatItem>,
    pub input: String,
    pub busy: bool,
    pub pending: Option<Pending>,
    /// Decks (by document uid) the teacher allowed to go to a cloud provider, per provider.
    pub allowed: HashSet<(u64, String)>,
    /// The document as it was when the running tool call started: its changes become one Undo step.
    pub undo_mark: Option<(u64, Arc<Presentation>)>,
    /// Keys known to be saved, by provider (read once per provider when it is picked).
    pub has_key: HashMap<String, bool>,
    /// The key being typed in the pane (cleared once saved).
    pub key_draft: String,
    pub show_settings: bool,
    /// Scroll the chat to the end on the next frame.
    pub scroll: bool,
}

impl AskAiState {
    fn say(&mut self, kind: ChatKind, text: impl Into<String>) {
        self.chat.push(ChatItem { kind, text: text.into() });
        self.scroll = true;
    }
}

/// Every paragraph and table of `doc`, for the pupil-data check.
pub fn deck_text(doc: &Presentation) -> AskDeck {
    slides_text(&doc.slides)
}

/// Every paragraph (notes too) and table of `slides`.
pub fn slides_text(slides: &[Arc<Slide>]) -> AskDeck {
    fn walk(shapes: &[Shape], deck: &mut AskDeck) {
        for s in shapes {
            if let Some(t) = &s.text {
                deck.lines.extend(t.text().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from));
            }
            if let ShapeKind::Table(table) = &s.kind {
                deck.tables.push(table.rows.iter().map(|r| r.cells.iter().map(|c| c.text.text().trim().to_string()).collect()).collect());
            }
            walk(s.children(), deck);
        }
    }
    let mut deck = AskDeck::default();
    for slide in slides {
        walk(&slide.shapes, &mut deck);
        deck.lines.extend(slide.notes_text().lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from));
    }
    deck
}

/// What the model is told about the open deck: its slide titles and the current slide's text.
pub fn deck_context(app: &SlideApp) -> String {
    let Some(st) = app.session.active() else { return "No presentation is open.".into() };
    let doc = &st.doc;
    let current = st.selection.slide;
    let mut out = format!(
        "The open presentation, “{}”, has {} slides; the current slide is slide {} (index {current}).\nSlides:\n",
        st.title(),
        doc.slides.len(),
        current + 1
    );
    for (i, slide) in doc.slides.iter().enumerate().take(60) {
        let title = slide.title();
        out.push_str(&format!("{}. {}\n", i + 1, if title.trim().is_empty() { "(no title)" } else { title.trim() }));
    }
    if doc.slides.len() > 60 {
        out.push_str("…\n");
    }
    if let Some(slide) = doc.slides.get(current) {
        let deck = slides_text(std::slice::from_ref(slide));
        let text: String = deck.lines.join("\n").chars().take(2000).collect();
        out.push_str(&format!("\nText on the current slide:\n{text}\n"));
    }
    out
}

impl SlideApp {
    pub fn ask_ai_available(&self) -> bool {
        self.services.maths.ask_ai.is_some()
    }

    /// Run an Ask AI command (`ai.*`).
    pub(crate) fn run_ask_ai(&mut self, id: &str, p: &Value) -> Result<Value, String> {
        if id == "ai.pane" {
            let open = self.ui.pane.as_deref() == Some(PANE);
            let on = self.flag(p, open);
            if on {
                self.ui.pane = Some(PANE.to_string());
            } else if open {
                self.ui.pane = None;
            }
            return Ok(json!({"on": on}));
        }
        // An AI app connected to DeckCraft, or Ask AI's own model, can't send decks, keys or switches.
        if file_access::current().is_some() {
            return Err("AI apps can't use Ask AI's commands: the teacher uses Ask AI in its pane".into());
        }
        if self.services.maths.ask_ai.is_none() {
            return Err("Ask AI is only in the desktop app".into());
        }
        let s = |k: &str| p.get(k).and_then(Value::as_str);
        match id {
            "ai.enable" => {
                let on = self.flag(p, self.ui.maths.ask_ai.enabled);
                self.ui.maths.ask_ai.enabled = on;
                if !on {
                    self.ask_ai_stop();
                    self.maths.ask_ai.pending = None;
                }
                Ok(json!({"on": on}))
            }
            "ai.provider" => {
                let provider = s("provider").map(String::from).unwrap_or_else(|| self.ui.maths.ask_ai.provider.clone());
                if !PROVIDERS.iter().any(|x| x.0 == provider) {
                    return Err(format!("unknown provider `{provider}` (lmstudio, ollama, gemini, claude)"));
                }
                if let Some(url) = s("url") {
                    if !is_local(&provider) {
                        return Err(format!("{}'s address can't be changed", provider_name(&provider)));
                    }
                    let checked = if url.trim().is_empty() { String::new() } else { self.ask_backend()?.check_url(&provider, url)? };
                    self.ui.maths.ask_ai.urls.insert(provider.clone(), checked);
                }
                if let Some(model) = s("model") {
                    self.ui.maths.ask_ai.models.insert(provider.clone(), model.trim().chars().take(200).collect());
                }
                if provider != self.ui.maths.ask_ai.provider {
                    self.ask_ai_stop();
                    self.maths.ask_ai.pending = None;
                    self.ui.maths.ask_ai.provider = provider.clone();
                }
                Ok(json!({"provider": provider, "model": self.ui.maths.ask_ai.model(), "url": self.ui.maths.ask_ai.url()}))
            }
            "ai.setKey" => {
                let provider = s("provider").ok_or("missing `provider`")?.to_string();
                let key = s("key").map(str::trim).filter(|k| !k.is_empty()).ok_or("missing `key`")?;
                if is_local(&provider) || !PROVIDERS.iter().any(|x| x.0 == provider) {
                    return Err("keys are for gemini or claude".into());
                }
                self.ask_backend()?.set_key(&provider, key)?;
                self.maths.ask_ai.has_key.insert(provider.clone(), true);
                self.maths.ask_ai.key_draft.clear();
                Ok(json!({"provider": provider, "saved": true}))
            }
            "ai.forgetKey" => {
                let provider = s("provider").ok_or("missing `provider`")?.to_string();
                self.ask_backend()?.forget_key(&provider)?;
                self.maths.ask_ai.has_key.insert(provider.clone(), false);
                Ok(json!({"provider": provider, "saved": false}))
            }
            "ai.send" => {
                let text = s("text").map(str::trim).filter(|t| !t.is_empty()).ok_or("missing `text`")?.to_string();
                self.ask_ai_send(text)
            }
            "ai.confirm" => {
                let Some(pending) = self.maths.ask_ai.pending.take() else { return Err("nothing is waiting to be sent".into()) };
                if self.session.active().map(|d| d.uid) != Some(pending.doc) || pending.provider != self.ui.maths.ask_ai.provider {
                    return Err("the presentation or provider changed: send the message again".into());
                }
                self.maths.ask_ai.allowed.insert((pending.doc, pending.provider));
                self.ask_ai_send(pending.prompt)
            }
            "ai.cancel" => {
                let had = self.maths.ask_ai.pending.take();
                if let Some(p) = &had {
                    self.maths.ask_ai.input.clone_from(&p.prompt);
                }
                Ok(json!({"cancelled": had.is_some()}))
            }
            "ai.stop" => {
                let was = self.maths.ask_ai.busy;
                self.ask_ai_stop();
                Ok(json!({"stopped": was}))
            }
            "ai.clear" => {
                self.ask_ai_stop();
                if let Some(b) = self.services.maths.ask_ai.as_mut() {
                    b.clear();
                }
                let ai = &mut self.maths.ask_ai;
                ai.chat.clear();
                ai.pending = None;
                Ok(json!({}))
            }
            other => Err(format!("unknown Ask AI command `{other}`")),
        }
    }

    fn ask_backend(&mut self) -> Result<&mut Box<dyn AskAiBackend>, String> {
        self.services.maths.ask_ai.as_mut().ok_or_else(|| "Ask AI is only in the desktop app".to_string())
    }

    fn ask_ai_stop(&mut self) {
        if self.maths.ask_ai.busy {
            if let Some(b) = self.services.maths.ask_ai.as_mut() {
                b.stop();
            }
            self.ask_ai_close_undo_step();
            self.maths.ask_ai.busy = false;
            self.maths.ask_ai.say(ChatKind::Note, "Stopped.");
        }
    }

    /// Send `prompt`, or hold it for the cloud confirmation. Returns `{status: sent|confirm}`.
    fn ask_ai_send(&mut self, prompt: String) -> Result<Value, String> {
        let settings = self.ui.maths.ask_ai.clone();
        if !settings.enabled {
            return Err("Ask AI is off: switch it on in the Ask AI pane".into());
        }
        if self.maths.ask_ai.busy {
            return Err("Ask AI is still working: wait, or press Stop".into());
        }
        let provider = settings.provider.clone();
        let doc = self.session.active().map(|d| d.uid);
        if !is_local(&provider) {
            if !self.maths.ask_ai.has_key.get(&provider).copied().unwrap_or(false) && !self.ask_backend()?.has_key(&provider)? {
                return Err(format!("Add your {} API key first", provider_name(&provider)));
            }
            self.maths.ask_ai.has_key.insert(provider.clone(), true);
            if let Some(doc) = doc
                && !self.maths.ask_ai.allowed.contains(&(doc, provider.clone()))
            {
                let deck = self.session.active().map(|d| deck_text(&d.doc)).unwrap_or_default();
                let warning = self.ask_backend()?.pupil_data(&deck);
                self.maths.ask_ai.pending = Some(Pending { prompt, provider: provider.clone(), doc, warning: warning.clone() });
                self.maths.ask_ai.scroll = true;
                return Ok(json!({"status": "confirm", "provider": provider, "warning": warning}));
            }
        }
        let req = AskRequest {
            provider: provider.clone(),
            url: settings.url(),
            model: settings.model(),
            context: deck_context(self),
            prompt: prompt.clone(),
        };
        self.ask_backend()?.send(req)?;
        let ai = &mut self.maths.ask_ai;
        ai.input.clear();
        ai.busy = true;
        ai.say(ChatKind::You, prompt);
        Ok(json!({"status": "sent", "provider": provider}))
    }

    /// Merge the running tool call's changes into one Undo step named after `line`.
    fn ask_ai_close_undo_step_as(&mut self, line: &str) {
        let Some((uid, before)) = self.maths.ask_ai.undo_mark.take() else { return };
        if let Some(d) = self.session.active_mut().filter(|d| d.uid == uid) {
            let label: String = format!("Ask AI: {line}").chars().take(80).collect();
            if d.merge_undo_since(&before, &label) == 0
                && let Some(step) = d.history.undo.last_mut().filter(|e| Arc::ptr_eq(&e.doc, &before))
            {
                step.label = label;
            }
        }
    }

    fn ask_ai_close_undo_step(&mut self) {
        self.ask_ai_close_undo_step_as("changes");
    }

    /// Every logic pass: take what the host finished, and run the tools' commands.
    pub(crate) fn poll_ask_ai(&mut self, ctx: &egui::Context) {
        if !self.maths.ask_ai.busy {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        let Some(backend) = self.services.maths.ask_ai.as_mut() else { return };
        let notes = backend.poll();
        for note in notes {
            match note {
                AskNote::Model(m) => self.maths.ask_ai.say(ChatKind::Note, format!("Using {m}")),
                AskNote::Text(t) => self.maths.ask_ai.say(ChatKind::Ai, t),
                AskNote::TextOnly => {
                    self.maths.ask_ai.say(ChatKind::Note, "This model can't use DeckCraft's tools, so it will answer in words only.")
                }
                AskNote::ToolStarted(_) => {
                    self.maths.ask_ai.undo_mark = self.session.active().map(|d| (d.uid, d.doc.clone()));
                }
                AskNote::Control { method, params } => {
                    // The tools' commands open and save no files.
                    let none = AutomationRoots::none();
                    let r = file_access::confine(Some(&none), || match method.as_str() {
                        "engine.execute" => {
                            let id = params["command"].as_str().unwrap_or("").to_string();
                            let p = params.get("params").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}));
                            self.run(&id, p)
                        }
                        "document.inspect" => self.run("document.inspect", json!({})),
                        other => Err(format!("Ask AI can't use {other}")),
                    });
                    if let Some(b) = self.services.maths.ask_ai.as_mut() {
                        b.reply(r);
                    }
                }
                AskNote::ToolFinished { line, ok, changes } => {
                    if changes {
                        self.ask_ai_close_undo_step_as(&line);
                    } else {
                        self.maths.ask_ai.undo_mark = None;
                    }
                    self.maths.ask_ai.say(ChatKind::Activity { ok }, line);
                }
                AskNote::Done => self.maths.ask_ai.busy = false,
                AskNote::Stopped => {
                    self.maths.ask_ai.busy = false;
                    self.maths.ask_ai.say(ChatKind::Note, "Stopped.");
                }
                AskNote::Failed(e) => {
                    self.ask_ai_close_undo_step();
                    self.maths.ask_ai.busy = false;
                    self.maths.ask_ai.say(ChatKind::Error, e);
                }
            }
        }
    }
}

/// One poll of Ask AI, for the host's tests.
#[doc(hidden)]
pub fn poll_for_tests(app: &mut SlideApp, ctx: &egui::Context) {
    app.poll_ask_ai(ctx);
}
