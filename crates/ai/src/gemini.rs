//! Gemini: `POST {base}/models/{model}:generateContent` with `functionDeclarations`.
//!
//! The key goes in the `x-goog-api-key` header, never the URL. The model's own `content` is sent
//! back unchanged so its thought signatures survive between tool calls.

use serde_json::{Value, json};

use crate::chat::{AiError, Message, ToolCall, Turn, error_message};
use crate::http::{Request, Response};
use crate::provider::{Config, Provider};
use crate::tools::ToolSpec;

/// Gemini calls without an id get one here, marked so it isn't sent back.
const MADE_UP: &str = "deckcraft-";

pub(crate) fn request(cfg: &Config, system: &str, history: &[Message], tools: Option<&[ToolSpec]>) -> Request {
    let contents: Vec<Value> = history
        .iter()
        .map(|m| match m {
            Message::User(t) => json!({"role": "user", "parts": [{"text": t}]}),
            Message::Assistant { text, calls, raw } => {
                if let Some((Provider::Gemini, content)) = raw {
                    return content.clone();
                }
                let mut parts = vec![];
                if !text.trim().is_empty() {
                    parts.push(json!({"text": text}));
                }
                for c in calls {
                    parts.push(json!({"functionCall": call_part(c)}));
                }
                if parts.is_empty() {
                    parts.push(json!({"text": "(no reply)"}));
                }
                json!({"role": "model", "parts": parts})
            }
            Message::Tools(replies) => json!({
                "role": "user",
                "parts": replies.iter().map(|r| {
                    let mut fr = json!({"name": r.name, "response": if r.is_error { json!({"error": r.text}) } else { json!({"result": r.text}) }});
                    if !r.id.is_empty() && !r.id.starts_with(MADE_UP) {
                        fr["id"] = json!(r.id);
                    }
                    json!({"functionResponse": fr})
                }).collect::<Vec<_>>()
            }),
        })
        .collect();
    let mut body = json!({"systemInstruction": {"parts": [{"text": system}]}, "contents": contents});
    if let Some(tools) = tools.filter(|t| !t.is_empty()) {
        body["tools"] = json!([{
            "functionDeclarations": tools.iter().map(|t| json!({"name": t.name, "description": t.description, "parametersJsonSchema": t.schema})).collect::<Vec<_>>()
        }]);
    }
    Request {
        method: "POST",
        url: format!("{}/models/{}:generateContent", cfg.base_url, cfg.model),
        headers: vec![("Content-Type".into(), "application/json".into()), ("x-goog-api-key".into(), cfg.key.clone().unwrap_or_default())],
        body: body.to_string(),
    }
}

fn call_part(c: &ToolCall) -> Value {
    let mut fc = json!({"name": c.name, "args": c.args});
    if !c.id.is_empty() && !c.id.starts_with(MADE_UP) {
        fc["id"] = json!(c.id);
    }
    fc
}

pub(crate) fn response(model: &str, res: &Response) -> Result<Turn, AiError> {
    let p = Provider::Gemini;
    if res.status != 200 {
        let m = error_message(&res.body);
        let low = m.to_lowercase();
        return Err(if res.status == 401 || res.status == 403 || low.contains("api key not valid") || low.contains("api_key_invalid") {
            AiError::BadKey(p)
        } else if res.status == 429 {
            AiError::RateLimited(p, m)
        } else if res.status == 404 {
            AiError::UnknownModel(p, model.to_string())
        } else {
            AiError::Server(res.status, m)
        });
    }
    let v: Value = serde_json::from_str(&res.body).map_err(|e| AiError::BadReply(e.to_string()))?;
    let content = &v["candidates"][0]["content"];
    if content.is_null() {
        let why = v["promptFeedback"]["blockReason"].as_str().or(v["candidates"][0]["finishReason"].as_str()).unwrap_or("no answer");
        return Err(AiError::BadReply(format!("Gemini gave no answer ({why})")));
    }
    let mut text = String::new();
    let mut calls = vec![];
    for (i, part) in content["parts"].as_array().into_iter().flatten().enumerate() {
        if part["thought"].as_bool() == Some(true) {
            continue;
        }
        if let Some(t) = part["text"].as_str() {
            text.push_str(t);
        }
        let fc = &part["functionCall"];
        if let Some(name) = fc["name"].as_str() {
            let id = fc["id"].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| format!("{MADE_UP}{i}"));
            calls.push(ToolCall { id, name: name.to_string(), args: if fc["args"].is_object() { fc["args"].clone() } else { json!({}) } });
        }
    }
    let mut raw = content.clone();
    if raw["role"].is_null() {
        raw["role"] = json!("model");
    }
    Ok(Turn { text: text.trim().to_string(), calls, raw })
}
