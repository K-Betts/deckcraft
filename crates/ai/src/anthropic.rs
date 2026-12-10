//! Claude: `POST https://api.anthropic.com/v1/messages` with `tools` (the Messages API).

use serde_json::{Value, json};

use crate::chat::{AiError, Message, ToolCall, Turn, error_message};
use crate::http::{Request, Response};
use crate::provider::{Config, Provider};
use crate::tools::ToolSpec;

/// The `anthropic-version` header. The documentation's newest examples show a later date; this
/// first version of the Messages API is still accepted and has the same tool-use format.
pub(crate) const VERSION: &str = "2023-06-01";
const MAX_TOKENS: u32 = 4096;

fn assistant_content(text: &str, calls: &[ToolCall], raw: Option<&(Provider, Value)>) -> Value {
    if let Some((Provider::Claude, content)) = raw
        && content.is_array()
    {
        return content.clone();
    }
    let mut blocks = vec![];
    if !text.trim().is_empty() {
        blocks.push(json!({"type": "text", "text": text}));
    }
    for c in calls {
        blocks.push(json!({"type": "tool_use", "id": c.id, "name": c.name, "input": c.args}));
    }
    if blocks.is_empty() {
        blocks.push(json!({"type": "text", "text": "(no reply)"}));
    }
    Value::Array(blocks)
}

pub(crate) fn request(cfg: &Config, system: &str, history: &[Message], tools: Option<&[ToolSpec]>) -> Request {
    let messages: Vec<Value> = history
        .iter()
        .map(|m| match m {
            Message::User(t) => json!({"role": "user", "content": t}),
            Message::Assistant { text, calls, raw } => json!({"role": "assistant", "content": assistant_content(text, calls, raw.as_ref())}),
            Message::Tools(replies) => json!({
                "role": "user",
                "content": replies.iter().map(|r| json!({"type": "tool_result", "tool_use_id": r.id, "content": r.text, "is_error": r.is_error})).collect::<Vec<_>>()
            }),
        })
        .collect();
    let mut body = json!({"model": cfg.model, "max_tokens": MAX_TOKENS, "system": system, "messages": messages});
    if let Some(tools) = tools.filter(|t| !t.is_empty()) {
        body["tools"] = tools.iter().map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema})).collect();
    }
    Request {
        method: "POST",
        url: format!("{}/messages", cfg.base_url),
        headers: vec![
            ("Content-Type".into(), "application/json".into()),
            ("x-api-key".into(), cfg.key.clone().unwrap_or_default()),
            ("anthropic-version".into(), VERSION.into()),
        ],
        body: body.to_string(),
    }
}

pub(crate) fn response(model: &str, res: &Response) -> Result<Turn, AiError> {
    let p = Provider::Claude;
    if res.status != 200 {
        let m = error_message(&res.body);
        return Err(match res.status {
            401 | 403 => AiError::BadKey(p),
            429 | 529 => AiError::RateLimited(p, m),
            404 => AiError::UnknownModel(p, model.to_string()),
            s => AiError::Server(s, m),
        });
    }
    let v: Value = serde_json::from_str(&res.body).map_err(|e| AiError::BadReply(e.to_string()))?;
    let content = v["content"].as_array().cloned().ok_or_else(|| AiError::BadReply("no content in the reply".into()))?;
    let mut text = String::new();
    let mut calls = vec![];
    for b in &content {
        match b["type"].as_str() {
            Some("text") => text.push_str(b["text"].as_str().unwrap_or("")),
            Some("tool_use") => calls.push(ToolCall {
                id: b["id"].as_str().unwrap_or("").to_string(),
                name: b["name"].as_str().unwrap_or("").to_string(),
                args: b["input"].clone(),
            }),
            _ => {}
        }
    }
    Ok(Turn { text: text.trim().to_string(), calls, raw: Value::Array(content) })
}
