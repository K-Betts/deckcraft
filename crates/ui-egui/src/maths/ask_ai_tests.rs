//! Ask AI in the interface: off by default, one Undo per AI action, a cloud provider only after
//! the teacher confirms the deck, and nothing for AI apps.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Value, json};

use crate::maths::ask_ai::{AskAiBackend, AskDeck, AskNote, AskRequest, ChatKind, PANE};
use crate::{Services, SlideApp};
use deckcraft_engine::Session;
use deckcraft_engine::file_access::{self, AutomationRoots};

#[derive(Default)]
struct Log {
    sent: Vec<AskRequest>,
    queue: Vec<AskNote>,
    replies: Vec<Result<Value, String>>,
    keys: Vec<String>,
    stops: usize,
    warn: Option<String>,
}

struct Fake(Rc<RefCell<Log>>);

impl AskAiBackend for Fake {
    fn send(&mut self, req: AskRequest) -> Result<(), String> {
        self.0.borrow_mut().sent.push(req);
        Ok(())
    }
    fn stop(&mut self) {
        self.0.borrow_mut().stops += 1;
    }
    fn clear(&mut self) {}
    fn reply(&mut self, result: Result<Value, String>) {
        self.0.borrow_mut().replies.push(result);
    }
    fn poll(&mut self) -> Vec<AskNote> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }
    fn check_url(&self, _: &str, url: &str) -> Result<String, String> {
        if url.starts_with("http://localhost") { Ok(url.trim_end_matches('/').to_string()) } else { Err("not on this computer".into()) }
    }
    fn has_key(&self, provider: &str) -> Result<bool, String> {
        Ok(self.0.borrow().keys.iter().any(|k| k == provider))
    }
    fn set_key(&mut self, provider: &str, _key: &str) -> Result<(), String> {
        self.0.borrow_mut().keys.push(provider.to_string());
        Ok(())
    }
    fn forget_key(&mut self, provider: &str) -> Result<(), String> {
        self.0.borrow_mut().keys.retain(|k| k != provider);
        Ok(())
    }
    fn pupil_data(&self, _: &AskDeck) -> Option<String> {
        self.0.borrow().warn.clone()
    }
}

fn services() -> (Services, Rc<RefCell<Log>>) {
    let log = Rc::new(RefCell::new(Log::default()));
    let services = Services {
        maths: crate::maths::app::MathsServices { ask_ai: Some(Box::new(Fake(log.clone()))), ..Default::default() },
        ..Default::default()
    };
    (services, log)
}

fn app() -> (SlideApp, Rc<RefCell<Log>>) {
    let (services, log) = services();
    (crate::test_harness::app(Session::with_new(), services), log)
}

fn poll(app: &mut SlideApp) {
    app.poll_ask_ai(&egui::Context::default());
}

fn slides(app: &SlideApp) -> usize {
    app.session.active().unwrap().doc.slides.len()
}

#[test]
fn ask_ai_is_off_until_switched_on_and_sends_nothing() {
    let (mut app, log) = app();
    assert!(!app.ui.maths.ask_ai.enabled);
    assert_eq!(app.ui.maths.ask_ai.provider, "lmstudio", "local first");
    assert!(app.run("ai.send", json!({"text": "Make a starter"})).is_err());
    assert!(log.borrow().sent.is_empty());
    app.run("ai.pane", json!({})).unwrap();
    assert_eq!(app.ui.pane.as_deref(), Some(PANE));
    app.run("ai.pane", json!({})).unwrap();
    assert_eq!(app.ui.pane, None);
}

#[test]
fn a_local_request_carries_the_deck_outline_and_each_tool_call_is_one_undo() {
    let (mut app, log) = app();
    app.run("ai.enable", json!({"on": true})).unwrap();
    let r = app.run("ai.send", json!({"text": "Two slides please"})).unwrap();
    assert_eq!(r["status"], "sent");
    {
        let l = log.borrow();
        assert_eq!(l.sent.len(), 1);
        assert_eq!(l.sent[0].provider, "lmstudio");
        assert!(l.sent[0].context.contains("has 1 slides"), "{}", l.sent[0].context);
    }
    assert!(app.maths.ask_ai.busy);
    let before = slides(&app);
    let steps = app.session.active().unwrap().history.undo.len();
    let new_slide = AskNote::Control { method: "engine.execute".into(), params: json!({"command": "slide.new", "params": {}}) };
    log.borrow_mut().queue = vec![AskNote::ToolStarted("add_slide".into()), new_slide.clone(), new_slide];
    poll(&mut app);
    log.borrow_mut().queue = vec![
        AskNote::ToolFinished { line: "Added two slides".into(), ok: true, changes: true },
        AskNote::Text("Done: two new slides.".into()),
        AskNote::Done,
    ];
    poll(&mut app);
    assert_eq!(slides(&app), before + 2);
    assert_eq!(log.borrow().replies.len(), 2);
    assert!(log.borrow().replies.iter().all(Result::is_ok));
    let st = app.session.active().unwrap();
    assert_eq!(st.history.undo.len(), steps + 1, "both slides are one Undo step");
    assert_eq!(st.history.undo.last().unwrap().label, "Ask AI: Added two slides");
    assert!(!app.maths.ask_ai.busy);
    let kinds: Vec<&ChatKind> = app.maths.ask_ai.chat.iter().map(|c| &c.kind).collect();
    assert_eq!(kinds, [&ChatKind::You, &ChatKind::Activity { ok: true }, &ChatKind::Ai]);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(slides(&app), before);
}

#[test]
fn tools_only_reach_the_commands_they_are_given() {
    let (mut app, log) = app();
    app.run("ai.enable", json!({"on": true})).unwrap();
    app.run("ai.send", json!({"text": "x"})).unwrap();
    log.borrow_mut().queue = vec![
        AskNote::ToolStarted("x".into()),
        AskNote::Control { method: "ui.pointer".into(), params: json!({}) },
        // A file command runs with no folders allowed.
        AskNote::Control { method: "engine.execute".into(), params: json!({"command": "file.open", "params": {"path": "/etc/hosts"}}) },
    ];
    poll(&mut app);
    let l = log.borrow();
    assert!(l.replies[0].is_err());
    assert!(l.replies[1].is_err(), "{:?}", l.replies[1]);
}

#[test]
fn a_cloud_provider_needs_a_key_and_a_confirmation_once_per_deck() {
    let (mut app, log) = app();
    app.run("ai.enable", json!({"on": true})).unwrap();
    app.run("ai.provider", json!({"provider": "gemini"})).unwrap();
    assert!(app.run("ai.provider", json!({"url": "http://localhost:1/v1"})).is_err(), "a cloud address is fixed");
    let e = app.run("ai.send", json!({"text": "hi"})).unwrap_err();
    assert!(e.contains("API key"), "{e}");
    app.run("ai.setKey", json!({"provider": "gemini", "key": "abc"})).unwrap();
    let r = app.run("ai.send", json!({"text": "hi"})).unwrap();
    assert_eq!(r["status"], "confirm");
    assert!(log.borrow().sent.is_empty(), "nothing goes to the cloud before the teacher confirms");
    assert!(app.maths.ask_ai.pending.as_ref().unwrap().warning.is_none());
    app.run("ai.confirm", json!({})).unwrap();
    assert_eq!(log.borrow().sent.len(), 1);
    log.borrow_mut().queue = vec![AskNote::Done];
    poll(&mut app);
    assert_eq!(app.run("ai.send", json!({"text": "again"})).unwrap()["status"], "sent", "asked once per deck");
    // Another provider asks again.
    log.borrow_mut().queue = vec![AskNote::Done];
    poll(&mut app);
    app.run("ai.setKey", json!({"provider": "claude", "key": "k"})).unwrap();
    app.run("ai.provider", json!({"provider": "claude"})).unwrap();
    assert_eq!(app.run("ai.send", json!({"text": "hi"})).unwrap()["status"], "confirm");
}

#[test]
fn a_deck_that_looks_like_pupil_data_is_flagged_and_can_go_local_instead() {
    let (mut app, log) = app();
    log.borrow_mut().warn = Some("it has a table of names with marks or grades".into());
    log.borrow_mut().keys.push("claude".into());
    app.run("ai.enable", json!({"on": true})).unwrap();
    app.run("ai.provider", json!({"provider": "claude"})).unwrap();
    app.run("ai.send", json!({"text": "hi"})).unwrap();
    assert!(app.maths.ask_ai.pending.as_ref().unwrap().warning.as_deref().unwrap().contains("names"));
    app.run("ai.cancel", json!({})).unwrap();
    app.run("ai.provider", json!({"provider": "lmstudio"})).unwrap();
    assert_eq!(app.maths.ask_ai.input, "hi", "the message is kept to send locally");
    assert_eq!(app.run("ai.send", json!({"text": "hi"})).unwrap()["status"], "sent");
    assert_eq!(log.borrow().sent[0].provider, "lmstudio");
}

#[test]
fn ai_apps_and_ask_ais_own_model_cannot_use_ask_ai_commands() {
    let (mut app, log) = app();
    app.run("ai.enable", json!({"on": true})).unwrap();
    let none = AutomationRoots::none();
    for (id, p) in [("ai.send", json!({"text": "x"})), ("ai.setKey", json!({"provider": "claude", "key": "k"})), ("ai.enable", json!({"on": true}))] {
        assert!(file_access::confine(Some(&none), || app.run(id, p.clone())).is_err(), "{id}");
    }
    assert!(log.borrow().sent.is_empty() && log.borrow().keys.is_empty());
}

#[test]
fn local_addresses_and_stop() {
    let (mut app, log) = app();
    app.run("ai.enable", json!({"on": true})).unwrap();
    assert!(app.run("ai.provider", json!({"url": "http://example.com/v1"})).is_err());
    app.run("ai.provider", json!({"url": "http://localhost:4321/v1/"})).unwrap();
    assert_eq!(app.ui.maths.ask_ai.url(), "http://localhost:4321/v1");
    app.run("ai.send", json!({"text": "x"})).unwrap();
    assert_eq!(log.borrow().sent[0].url, "http://localhost:4321/v1");
    app.run("ai.stop", json!({})).unwrap();
    assert!(!app.maths.ask_ai.busy);
    assert_eq!(log.borrow().stops, 1);
    // A failure is shown as it is.
    app.run("ai.send", json!({"text": "y"})).unwrap();
    log.borrow_mut().queue = vec![AskNote::Failed("LM Studio's server isn't running.".into())];
    poll(&mut app);
    assert_eq!(app.maths.ask_ai.chat.last().unwrap().kind, ChatKind::Error);
}

/// `DECKCRAFT_SHOT_DIR=… cargo test -p deckcraft-ui-egui ask_ai_screenshots -- --ignored`
#[test]
#[ignore = "writes screenshots for review"]
fn ask_ai_screenshots() {
    let _gpu = crate::gpu_lock::gpu_lock();
    let dir = std::path::PathBuf::from(std::env::var("DECKCRAFT_SHOT_DIR").unwrap_or_else(|_| "/tmp".into()));
    for dark in [false, true] {
        for scene in ["off", "chat", "confirm"] {
            let (services, log) = services();
            let mut h = crate::test_harness::harness(Session::with_new(), services);
            {
                let app = h.state_mut();
                app.run("app.pack", json!({"id": "maths", "on": true})).unwrap();
                app.run("view.appearance", json!({"mode": if dark { "dark" } else { "light" }})).unwrap();
                app.run("view.tab", json!({"tab": "Insert"})).unwrap();
                app.run("ai.pane", json!({"on": true})).unwrap();
                if scene != "off" {
                    app.run("ai.enable", json!({"on": true})).unwrap();
                }
                if scene == "chat" {
                    app.run("ai.send", json!({"text": "12 questions on subtracting negatives for Year 7, with answers"})).unwrap();
                    log.borrow_mut().queue = vec![
                        AskNote::Model("qwen/qwen3.6-35b-a3b".into()),
                        AskNote::ToolFinished { line: "Looked up skills for “subtracting negatives”: 3 found".into(), ok: true, changes: false },
                        AskNote::ToolFinished {
                            line: "Made a slide: 12 questions on Subtract directed numbers (slide 2), plus an answers slide".into(),
                            ok: true,
                            changes: true,
                        },
                        AskNote::Text("I've added a practice slide with 12 questions on subtracting directed numbers (slide 2) and its answers slide (slide 3). Press ⌘Z to take them back.".into()),
                        AskNote::Done,
                    ];
                    app.poll_ask_ai(&egui::Context::default());
                }
                if scene == "confirm" {
                    log.borrow_mut().keys.push("gemini".into());
                    log.borrow_mut().warn = Some("it has a table of names with marks or grades".into());
                    app.run("ai.provider", json!({"provider": "gemini"})).unwrap();
                    app.run("ai.send", json!({"text": "Make this slide easier"})).unwrap();
                }
            }
            h.run_steps(6);
            let name = format!("ask-ai-{scene}-{}.png", if dark { "dark" } else { "light" });
            h.render().unwrap().save(dir.join(name)).unwrap();
        }
    }
}
