//! LM Studio and Ollama: OpenAI-compatible `POST {base}/chat/completions` with `tools`, and
//! `GET {base}/models` to find a loaded model.

use serde_json::{Value, json};

use crate::chat::{AiError, Message, ToolCall, Turn, error_message, strip_thinking};
use crate::http::{Request, Response};
use crate::provider::{Config, Provider};
use crate::tools::ToolSpec;

pub(crate) fn request(cfg: &Config, system: &str, history: &[Message], tools: Option<&[ToolSpec]>) -> Request {
    let mut messages = vec![json!({"role": "system", "content": system})];
    for m in history {
        match m {
            Message::User(t) => messages.push(json!({"role": "user", "content": t})),
            Message::Assistant { text, calls, .. } => {
                let mut a = json!({"role": "assistant", "content": text});
                if !calls.is_empty() {
                    a["tool_calls"] = calls
                        .iter()
                        .map(|c| json!({"id": c.id, "type": "function", "function": {"name": c.name, "arguments": c.args.to_string()}}))
                        .collect();
                }
                messages.push(a);
            }
            Message::Tools(replies) => {
                for r in replies {
                    messages.push(json!({"role": "tool", "tool_call_id": r.id, "content": r.text}));
                }
            }
        }
    }
    let mut body = json!({"model": cfg.model, "messages": messages, "stream": false});
    if let Some(tools) = tools.filter(|t| !t.is_empty()) {
        body["tools"] = tools
            .iter()
            .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
            .collect();
    }
    Request {
        method: "POST",
        url: format!("{}/chat/completions", cfg.base_url),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: body.to_string(),
    }
}

pub(crate) fn models_request(cfg: &Config) -> Request {
    Request { method: "GET", url: format!("{}/models", cfg.base_url), headers: vec![], body: String::new() }
}

/// The first chat model the server lists (embedding models skipped).
pub(crate) fn first_model(provider: Provider, res: &Response) -> Result<String, AiError> {
    if res.status != 200 {
        return Err(AiError::Server(res.status, error_message(&res.body)));
    }
    let v: Value = serde_json::from_str(&res.body).map_err(|e| AiError::BadReply(e.to_string()))?;
    v["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m["id"].as_str())
        .find(|id| !id.to_lowercase().contains("embed"))
        .map(String::from)
        .ok_or(AiError::NoModel(provider))
}

pub(crate) fn response(provider: Provider, model: &str, res: &Response) -> Result<Turn, AiError> {
    if res.status != 200 {
        let m = error_message(&res.body);
        let low = m.to_lowercase();
        return Err(if low.contains("support") && low.contains("tool") {
            AiError::NoTools
        } else if low.contains("no models loaded") || low.contains("no model loaded") {
            AiError::NoModel(provider)
        } else if res.status == 404 || (low.contains("model") && low.contains("not found")) {
            AiError::UnknownModel(provider, model.to_string())
        } else if res.status == 429 {
            AiError::RateLimited(provider, m)
        } else {
            AiError::Server(res.status, m)
        });
    }
    let v: Value = serde_json::from_str(&res.body).map_err(|e| AiError::BadReply(e.to_string()))?;
    let msg = &v["choices"][0]["message"];
    if msg.is_null() {
        return Err(AiError::BadReply("no message in the reply".into()));
    }
    let calls = msg["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, c)| {
            let name = c["function"]["name"].as_str()?.to_string();
            let args = match &c["function"]["arguments"] {
                Value::String(s) if s.trim().is_empty() => json!({}),
                Value::String(s) => serde_json::from_str(s).unwrap_or_else(|_| json!({})),
                Value::Object(_) => c["function"]["arguments"].clone(),
                _ => json!({}),
            };
            let id = c["id"].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("call_{i}"));
            Some(ToolCall { id, name, args })
        })
        .collect();
    let text = strip_thinking(msg["content"].as_str().unwrap_or(""));
    Ok(Turn { text, calls, raw: msg.clone() })
}
