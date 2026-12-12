//! A conversation in a form every provider's messages are made from.

use serde_json::Value;

use crate::provider::Provider;

/// A tool the model asked to run.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolCall {
    /// The provider's id for the call (Gemini may give none: then it is empty).
    pub id: String,
    pub name: String,
    pub args: Value,
}

/// What a tool call gave back.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolReply {
    pub id: String,
    pub name: String,
    pub text: String,
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    User(String),
    Assistant {
        text: String,
        calls: Vec<ToolCall>,
        /// The provider's own message, sent back unchanged to the same provider (Gemini's thought
        /// signatures, Claude's content blocks).
        raw: Option<(Provider, Value)>,
    },
    /// The replies to the previous assistant message's calls, in order.
    Tools(Vec<ToolReply>),
}

/// One reply from the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub raw: Value,
}

/// Why a request failed, in terms a teacher can act on.
#[derive(Clone, Debug, PartialEq)]
pub enum AiError {
    /// Nothing answers at the local address.
    NotRunning(Provider),
    /// The local server has no model loaded.
    NoModel(Provider),
    /// No key saved for a cloud provider.
    NoKey(Provider),
    /// The key was refused.
    BadKey(Provider),
    /// Too many requests, or out of free quota.
    RateLimited(Provider, String),
    /// The model can't use tools (the agent then retries without them).
    NoTools,
    /// The model name is unknown.
    UnknownModel(Provider, String),
    /// No connection (offline, timeout).
    Network(String),
    /// Any other error status with the provider's message.
    Server(u16, String),
    /// A reply that couldn't be read.
    BadReply(String),
    /// The keychain couldn't be read.
    Keychain(String),
}

impl AiError {
    /// What the chat shows.
    pub fn message(&self) -> String {
        match self {
            AiError::NotRunning(Provider::LmStudio) => "LM Studio's server isn't running. In LM Studio, open the Developer tab and switch on Start server (or run `lms server start` in Terminal), load a model, then try again.".into(),
            AiError::NotRunning(Provider::Ollama) => "Ollama isn't running. Open the Ollama app (or run `ollama serve` in Terminal), then try again.".into(),
            AiError::NotRunning(p) => format!("{} can't be reached.", p.name()),
            AiError::NoModel(p) => format!(
                "{} has no model loaded. Load one that can use tools (for example a Qwen or Gemma model) and try again.",
                p.name()
            ),
            AiError::NoKey(p) => format!("Add your {} API key first (the key button above the chat).", p.name()),
            AiError::BadKey(p) => format!("{} refused the API key. Check it, or paste a new one.", p.name()),
            AiError::RateLimited(p, m) => {
                let m = if m.is_empty() { String::new() } else { format!(" ({m})") };
                format!("{} says too many requests or the free allowance is used up{m}. Wait a minute, or switch to the local model.", p.name())
            }
            AiError::NoTools => "This model can't use DeckCraft's tools, so it can only answer in words.".into(),
            AiError::UnknownModel(p, m) => format!("{} doesn't know the model “{m}”. Pick another model.", p.name()),
            AiError::Network(m) => format!("No connection: {m}"),
            AiError::Server(status, m) => format!("The AI service answered with an error ({status}): {m}"),
            AiError::BadReply(m) => format!("The AI's reply couldn't be read: {m}"),
            AiError::Keychain(m) => format!("The API key couldn't be read from the keychain: {m}"),
        }
    }
}

/// Drop an assistant message whose tool calls never got replies (a stopped or failed request), so
/// the next request is one every provider accepts.
pub fn tidy(history: &mut Vec<Message>) {
    if let Some(Message::Assistant { calls, .. }) = history.last()
        && !calls.is_empty()
    {
        history.pop();
    }
}

/// Remove `<think>…</think>` blocks some local models write before their answer.
pub fn strip_thinking(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// The first `message` in an error body: `{error: {message}}`, `{error: "..."}` or `{message}`.
pub(crate) fn error_message(body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let e = &v["error"];
    let m = e["message"].as_str().or(e.as_str()).or(v["message"].as_str()).unwrap_or("");
    let m = if m.is_empty() { body.trim() } else { m };
    m.chars().take(300).collect()
}
