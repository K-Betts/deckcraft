//! Connects the interface's Ask AI pane to `deckcraft-ai`.
//!
//! Built only for native targets. Constructing the backend reads no keychain and opens no
//! connection: that waits for the teacher to switch Ask AI on and send a message.

use std::sync::Arc;

use deckcraft_ai::agent::{Agent, Event, system_prompt};
use deckcraft_ai::http::Ureq;
use deckcraft_ai::keys::Keychain;
use deckcraft_ai::privacy::{DeckText, pupil_data_reason};
use deckcraft_ai::provider::{Config, Provider, check_local_url};
use deckcraft_ui_egui::maths::ask_ai::{AskAiBackend, AskDeck, AskNote, AskRequest};
use serde_json::Value;

pub struct Backend(Agent);

pub fn backend() -> Backend {
    Backend(Agent::new(Arc::new(Ureq::default()), Arc::new(Keychain)))
}

fn provider(id: &str) -> Result<Provider, String> {
    Provider::from_id(id).ok_or_else(|| format!("unknown provider `{id}`"))
}

fn note(e: Event) -> AskNote {
    match e {
        Event::Model(m) => AskNote::Model(m),
        Event::Text(t) => AskNote::Text(t),
        Event::TextOnly => AskNote::TextOnly,
        Event::ToolStarted { name, .. } => AskNote::ToolStarted(name),
        Event::Control { method, params } => AskNote::Control { method, params },
        Event::ToolFinished { line, ok, changes, .. } => AskNote::ToolFinished { line, ok, changes },
        Event::Done => AskNote::Done,
        Event::Stopped => AskNote::Stopped,
        Event::Failed(e) => AskNote::Failed(e.message()),
    }
}

impl AskAiBackend for Backend {
    fn send(&mut self, req: AskRequest) -> Result<(), String> {
        let cfg = Config::new(provider(&req.provider)?, &req.url, &req.model)?;
        self.0.send(cfg, system_prompt(&req.context), req.prompt)
    }

    fn stop(&mut self) {
        self.0.stop();
    }

    fn clear(&mut self) {
        self.0.clear();
    }

    fn reply(&mut self, result: Result<Value, String>) {
        self.0.reply(result);
    }

    fn poll(&mut self) -> Vec<AskNote> {
        self.0.poll().into_iter().map(note).collect()
    }

    fn check_url(&self, provider_id: &str, url: &str) -> Result<String, String> {
        if !provider(provider_id)?.is_local() {
            return Err("only a local model's address can be changed".into());
        }
        check_local_url(url)
    }

    fn has_key(&self, provider_id: &str) -> Result<bool, String> {
        Ok(self.0.keys().get(provider(provider_id)?)?.is_some())
    }

    fn set_key(&mut self, provider_id: &str, key: &str) -> Result<(), String> {
        self.0.keys().set(provider(provider_id)?, key)
    }

    fn forget_key(&mut self, provider_id: &str) -> Result<(), String> {
        self.0.keys().delete(provider(provider_id)?)
    }

    fn pupil_data(&self, deck: &AskDeck) -> Option<String> {
        pupil_data_reason(&DeckText { lines: deck.lines.clone(), tables: deck.tables.clone() })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use std::sync::Arc;

    use craft::host::Wake;
    use craft::settings::Location;
    use craft::ui::runtime::InstallSpec;
    use craft::window::system::NoWindows;
    use deckcraft_ai::http::fake::Fake;
    use deckcraft_ai::keys::Memory;
    use deckcraft_ui_egui::SlideApp;
    use deckcraft_ui_egui::maths::app::MathsServices;
    use serde_json::json;

    use super::*;

    fn reply(body: serde_json::Value) -> Result<deckcraft_ai::http::Response, deckcraft_ai::http::NetError> {
        Fake::json(200, &body.to_string())
    }

    /// The whole path with a recorded model: the real agent, the MCP tool, the engine's practice
    /// slide, one Undo step.
    #[test]
    fn a_recorded_local_model_makes_a_practice_slide_in_the_window() {
        let fake = Arc::new(Fake::with(vec![
            reply(json!({"choices": [{"message": {"content": "", "tool_calls": [{"id": "a", "type": "function", "function": {
                "name": "make_practice_slide", "arguments": "{\"search\":\"directed numbers\",\"count\":8,\"answers_slide\":true}"
            }}]}}]})),
            reply(json!({"choices": [{"message": {"content": "Made 8 questions with an answers slide."}}]})),
        ]));
        let ctx = egui::Context::default();
        let (platform, _panels) =
            crate::desktop_platform(InstallSpec::new(Default::default(), Arc::new(NoWindows)), Location::Memory, Wake::new(|| {}), None);
        let mut app = SlideApp::new(&ctx, platform).unwrap();
        app.services.maths =
            MathsServices { ask_ai: Some(Box::new(Backend(Agent::new(fake.clone(), Arc::new(Memory::default()))))), ..Default::default() };
        if app.session.active().is_none() {
            app.run("file.new", json!({})).unwrap();
        }
        let slides = app.session.active().unwrap().doc.slides.len();
        let steps = app.session.active().unwrap().history.undo.len();
        app.run("ai.enable", json!({"on": true})).unwrap();
        app.run("ai.provider", json!({"model": "test-model"})).unwrap();
        app.run("ai.send", json!({"text": "8 questions on directed numbers with answers"})).unwrap();
        let t0 = std::time::Instant::now();
        while app.maths.ask_ai.busy {
            assert!(t0.elapsed().as_secs() < 20, "Ask AI didn't finish: {:?}", app.maths.ask_ai.chat);
            app.run("view.normal", json!({})).unwrap();
            deckcraft_ui_egui::maths::ask_ai::poll_for_tests(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let chat: Vec<String> = app.maths.ask_ai.chat.iter().map(|c| c.text.clone()).collect();
        let st = app.session.active().unwrap();
        assert_eq!(st.doc.slides.len(), slides + 2, "a practice slide and its answers slide: {chat:?}");
        assert_eq!(st.history.undo.len(), steps + 1, "one Undo for the AI's action: {chat:?}");
        assert!(st.history.undo.last().unwrap().label.starts_with("Ask AI: Made a slide: 8 questions"), "{}", st.history.undo.last().unwrap().label);
        assert_eq!(chat.last().map(String::as_str), Some("Made 8 questions with an answers slide."));
        let sent = fake.requests();
        assert!(sent[0].body.contains("The open presentation"));
    }

    /// One live try against LM Studio on this Mac (a model loaded, the server on port 1234):
    /// `DECKCRAFT_LIVE_LMSTUDIO=1 cargo test -p deckcraft --bins live_lm_studio -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs LM Studio's server with a model loaded"]
    fn live_lm_studio() {
        if std::env::var_os("DECKCRAFT_LIVE_LMSTUDIO").is_none() {
            return;
        }
        let ctx = egui::Context::default();
        let (platform, _panels) =
            crate::desktop_platform(InstallSpec::new(Default::default(), Arc::new(NoWindows)), Location::Memory, Wake::new(|| {}), None);
        let mut app = SlideApp::new(&ctx, platform).unwrap();
        app.services.maths = MathsServices {
            ask_ai: Some(Box::new(Backend(Agent::new(Arc::new(Ureq::default()), Arc::new(Memory::default()))))),
            ..Default::default()
        };
        if app.session.active().is_none() {
            app.run("file.new", json!({})).unwrap();
        }
        let slides = app.session.active().unwrap().doc.slides.len();
        app.run("ai.enable", json!({"on": true})).unwrap();
        let prompt = std::env::var("DECKCRAFT_LIVE_PROMPT")
            .unwrap_or_else(|_| "Make a Year 7 practice slide with 8 questions on subtracting negative numbers, with an answers slide.".into());
        app.run("ai.send", json!({"text": prompt})).unwrap();
        let t0 = std::time::Instant::now();
        while app.maths.ask_ai.busy && t0.elapsed().as_secs() < 600 {
            app.run("view.normal", json!({})).unwrap();
            deckcraft_ui_egui::maths::ask_ai::poll_for_tests(&mut app, &ctx);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let secs = t0.elapsed().as_secs();
        for c in &app.maths.ask_ai.chat {
            println!("[{:?}] {}", c.kind, c.text);
        }
        let st = app.session.active().unwrap();
        println!("slides {slides} -> {} in {secs} s; last undo: {:?}", st.doc.slides.len(), st.history.undo.last().map(|e| e.label.clone()));
        if let Ok(dir) = std::env::var("DECKCRAFT_LIVE_OUT") {
            let path = format!("{dir}/live-lmstudio.deckcraft");
            let _ = deckcraft_engine::file_access::unconfined(|| app.run("file.save", json!({"path": path})));
        }
    }
}
