//! One Ask AI request at a time, on a worker thread.
//!
//! The worker talks to the provider and runs the model's tool calls through
//! `deckcraft_mcp::call_tool`. Each control call a tool makes comes to the window as
//! [`Event::Control`]; the window runs it on its own thread and answers with [`Agent::reply`].
//! [`Agent::stop`] abandons the request at once: whatever the provider still sends is ignored.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use crate::chat::{AiError, Message, ToolReply, Turn, tidy};
use crate::http::{Http, NetError, Response};
use crate::keys::KeyStore;
use crate::provider::{Config, Provider};
use crate::tools::{self, ToolSpec};
use crate::{anthropic, gemini, openai};

/// Most model turns in one request (each tool round is one).
pub const MAX_ROUNDS: usize = 12;

/// What the window hears from a request.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The local server's model in use (when none was chosen).
    Model(String),
    /// The model's answer text.
    Text(String),
    /// The model can't use tools: it answers in words only from now on.
    TextOnly,
    /// A tool call starts (the window notes where Undo should go back to).
    ToolStarted {
        name: String,
        args: Value,
    },
    /// Run this control call in the window and [`Agent::reply`] with its result.
    Control {
        method: String,
        params: Value,
    },
    /// A tool call finished: the activity line for the chat. `changes` is false for tools that only read.
    ToolFinished {
        name: String,
        line: String,
        ok: bool,
        changes: bool,
    },
    Done,
    Stopped,
    Failed(AiError),
}

struct Running {
    events: Receiver<Event>,
    replies: Sender<Result<Value, String>>,
    cancel: Arc<AtomicBool>,
}

pub struct Agent {
    http: Arc<dyn Http>,
    keys: Arc<dyn KeyStore>,
    history: Arc<Mutex<Vec<Message>>>,
    running: Option<Running>,
}

impl Agent {
    pub fn new(http: Arc<dyn Http>, keys: Arc<dyn KeyStore>) -> Self {
        Agent { http, keys, history: Arc::default(), running: None }
    }

    pub fn keys(&self) -> &Arc<dyn KeyStore> {
        &self.keys
    }

    pub fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The conversation so far.
    pub fn history(&self) -> Vec<Message> {
        self.history.lock().map(|h| h.clone()).unwrap_or_default()
    }

    /// Start a new conversation.
    pub fn clear(&mut self) {
        self.stop();
        self.history = Arc::default();
    }

    /// Send `prompt` with `system` instructions. Fails only when the worker can't start.
    pub fn send(&mut self, cfg: Config, system: String, prompt: String) -> Result<(), String> {
        self.stop();
        {
            let mut h = self.history.lock().map_err(|e| e.to_string())?;
            tidy(&mut h);
            h.push(Message::User(prompt));
        }
        let (event_tx, events) = channel();
        let (replies, reply_rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            http: self.http.clone(),
            keys: self.keys.clone(),
            cfg,
            system,
            history: self.history.clone(),
            cancel: cancel.clone(),
            events: event_tx,
            replies: reply_rx,
        };
        std::thread::Builder::new().name("ask-ai".into()).spawn(move || worker.run()).map_err(|e| e.to_string())?;
        self.running = Some(Running { events, replies, cancel });
        Ok(())
    }

    /// Abandon the request. The worker stops at its next step; nothing it does after this reaches
    /// the window or the conversation.
    pub fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            r.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// The result of the last [`Event::Control`].
    pub fn reply(&mut self, result: Result<Value, String>) {
        if let Some(r) = &self.running {
            let _ = r.replies.send(result);
        }
    }

    /// Everything that happened since the last poll. After `Done`, `Stopped` or `Failed` the agent is idle.
    pub fn poll(&mut self) -> Vec<Event> {
        let Some(r) = &self.running else { return vec![] };
        let mut out = vec![];
        loop {
            match r.events.try_recv() {
                Ok(e) => {
                    let last = matches!(e, Event::Done | Event::Stopped | Event::Failed(_));
                    out.push(e);
                    if last {
                        self.running = None;
                        break;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    out.push(Event::Failed(AiError::BadReply("the request ended unexpectedly".into())));
                    self.running = None;
                    break;
                }
            }
        }
        out
    }
}

struct Worker {
    http: Arc<dyn Http>,
    keys: Arc<dyn KeyStore>,
    cfg: Config,
    system: String,
    history: Arc<Mutex<Vec<Message>>>,
    cancel: Arc<AtomicBool>,
    events: Sender<Event>,
    replies: Receiver<Result<Value, String>>,
}

pub(crate) fn build(cfg: &Config, system: &str, history: &[Message], tools: Option<&[ToolSpec]>) -> crate::http::Request {
    match cfg.provider {
        Provider::LmStudio | Provider::Ollama => openai::request(cfg, system, history, tools),
        Provider::Gemini => gemini::request(cfg, system, history, tools),
        Provider::Claude => anthropic::request(cfg, system, history, tools),
    }
}

pub(crate) fn parse(cfg: &Config, res: &Response) -> Result<Turn, AiError> {
    match cfg.provider {
        Provider::LmStudio | Provider::Ollama => openai::response(cfg.provider, &cfg.model, res),
        Provider::Gemini => gemini::response(&cfg.model, res),
        Provider::Claude => anthropic::response(&cfg.model, res),
    }
}

fn net_error(provider: Provider, e: NetError) -> AiError {
    match e {
        NetError::Refused if provider.is_local() => AiError::NotRunning(provider),
        NetError::Refused => AiError::Network(format!("{} refused the connection", provider.name())),
        NetError::Other(m) => AiError::Network(m),
    }
}

impl Worker {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }

    /// Add to the conversation unless the request was stopped.
    fn record(&self, m: Message) -> bool {
        let Ok(mut h) = self.history.lock() else { return false };
        if self.cancelled() {
            return false;
        }
        h.push(m);
        true
    }

    fn run(mut self) {
        let end = match self.prepare().and_then(|()| self.converse()) {
            Ok(()) => Event::Done,
            Err(_) if self.cancelled() => Event::Stopped,
            Err(e) => Event::Failed(e),
        };
        self.emit(end);
    }

    fn prepare(&mut self) -> Result<(), AiError> {
        let p = self.cfg.provider;
        if !p.is_local() {
            self.cfg.key = Some(self.keys.get(p).map_err(AiError::Keychain)?.ok_or(AiError::NoKey(p))?);
        } else if self.cfg.model.is_empty() {
            let res = self.http.send(&openai::models_request(&self.cfg)).map_err(|e| net_error(p, e))?;
            self.cfg.model = openai::first_model(p, &res)?;
            self.emit(Event::Model(self.cfg.model.clone()));
        }
        Ok(())
    }

    fn converse(&mut self) -> Result<(), AiError> {
        let specs = tools::specs();
        let mut use_tools = true;
        let mut skills: HashMap<String, String> = HashMap::new();
        let stopped = || AiError::BadReply("stopped".into());
        for _ in 0..MAX_ROUNDS {
            if self.cancelled() {
                return Err(stopped());
            }
            let history = self.history.lock().map(|h| h.clone()).unwrap_or_default();
            let req = build(&self.cfg, &self.system, &history, use_tools.then_some(specs.as_slice()));
            let res = self.http.send(&req).map_err(|e| net_error(self.cfg.provider, e));
            if self.cancelled() {
                return Err(stopped());
            }
            let turn = match res.and_then(|r| parse(&self.cfg, &r)) {
                Err(AiError::NoTools) if use_tools => {
                    use_tools = false;
                    self.emit(Event::TextOnly);
                    continue;
                }
                other => other?,
            };
            let raw = Some((self.cfg.provider, turn.raw.clone()));
            if !self.record(Message::Assistant { text: turn.text.clone(), calls: turn.calls.clone(), raw }) {
                return Err(stopped());
            }
            if !turn.text.is_empty() {
                self.emit(Event::Text(turn.text.clone()));
            }
            if turn.calls.is_empty() {
                return Ok(());
            }
            let mut replies = vec![];
            for call in turn.calls {
                if self.cancelled() {
                    return Err(stopped());
                }
                self.emit(Event::ToolStarted { name: call.name.clone(), args: call.args.clone() });
                let result = if tools::TOOL_NAMES.contains(&call.name.as_str()) {
                    let mut bridge = Bridge { events: &self.events, replies: &self.replies, cancel: &self.cancel };
                    deckcraft_mcp::call_tool(&mut bridge, &call.name, &call.args)
                } else {
                    deckcraft_mcp::ToolResult::error(format!("there is no tool called {}", call.name))
                };
                let (text, is_error) = tools::result_text(&result);
                if call.name == "maths_skills" {
                    skills.extend(tools::skill_names(&text));
                }
                let line = tools::describe(&call.name, &call.args, &text, !is_error, &|k| skills.get(k).cloned());
                self.emit(Event::ToolFinished { name: call.name.clone(), line, ok: !is_error, changes: !tools::reads_only(&call.name) });
                replies.push(ToolReply { id: call.id, name: call.name, text, is_error });
            }
            if !self.record(Message::Tools(replies)) {
                return Err(stopped());
            }
        }
        Err(AiError::BadReply("the AI took too many steps; ask for less at once".into()))
    }
}

/// The MCP tools' backend: each control call goes to the window and waits for its answer.
struct Bridge<'a> {
    events: &'a Sender<Event>,
    replies: &'a Receiver<Result<Value, String>>,
    cancel: &'a AtomicBool,
}

impl deckcraft_mcp::Backend for Bridge<'_> {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if !tools::allowed(method, &params) {
            let what = params["command"].as_str().unwrap_or(method);
            return Err(format!("Ask AI can't use {what}"));
        }
        if self.events.send(Event::Control { method: method.to_string(), params }).is_err() {
            return Err("stopped".into());
        }
        loop {
            if self.cancel.load(Ordering::SeqCst) {
                return Err("stopped".into());
            }
            match self.replies.recv_timeout(Duration::from_millis(100)) {
                Ok(r) => return r,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("stopped".into()),
            }
        }
    }

    fn has_ui(&self) -> bool {
        true
    }

    fn describe(&self) -> String {
        "Ask AI".into()
    }
}

/// The instructions every request starts with, followed by `context` (the open deck's outline).
pub fn system_prompt(context: &str) -> String {
    format!(
        "You are Ask AI inside DeckCraft, a slides app for UK secondary maths teachers. Use British English and short, plain answers.\n\
         You can change the open presentation with your tools; every change you make can be undone by the teacher.\n\
         To make maths questions: first call maths_skills with the teacher's words (and year group if given) to find a skill key, then make_practice_slide, make_get_ready_starter or answers_slide with that key. \
         For a worked example use make_practice_slide with mode \"example\". To make a slide easier or harder, make a new practice slide on the same skill with a lower or higher difficulty (1 support, 2 core, 3 stretch, 4 exam style). \
         Read slides with inspect_document and inspect_slide before changing text. Don't invent question banks: use the tools.\n\
         After you act, say in one or two sentences what you made and where.\n\n{context}"
    )
}
