#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::agent::{Agent, Event, build, parse};
use crate::chat::{AiError, Message, ToolCall, ToolReply};
use crate::http::fake::Fake;
use crate::http::{NetError, Response};
use crate::keys::{KeyStore, Memory};
use crate::privacy::{DeckText, pupil_data_reason};
use crate::provider::{Config, Provider, check_local_url};
use crate::tools;

fn cfg(p: Provider, model: &str) -> Config {
    let mut c = Config::new(p, "", model).unwrap();
    if !p.is_local() {
        c.key = Some("test-key-123".into());
    }
    c
}

fn conversation() -> Vec<Message> {
    vec![
        Message::User("Make a starter on directed numbers".into()),
        Message::Assistant {
            text: String::new(),
            calls: vec![ToolCall { id: "c1".into(), name: "maths_skills".into(), args: json!({"search": "directed numbers"}) }],
            raw: None,
        },
        Message::Tools(vec![ToolReply { id: "c1".into(), name: "maths_skills".into(), text: "{\"skills\": []}".into(), is_error: false }]),
    ]
}

/// Run the agent against `fake` until it ends, answering each control call with `control`.
fn drive(agent: &mut Agent, control: &dyn Fn(&str, &Value) -> Result<Value, String>) -> Vec<Event> {
    let mut seen = vec![];
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(10) {
        for e in agent.poll() {
            if let Event::Control { method, params } = &e {
                let r = control(method, params);
                agent.reply(r);
            }
            seen.push(e);
        }
        if !agent.busy() {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the agent didn't finish: {seen:?}");
}

#[test]
fn local_addresses_only_for_local_models() {
    assert_eq!(check_local_url("http://localhost:1234/v1/").unwrap(), "http://localhost:1234/v1");
    assert!(check_local_url("http://127.0.0.1:11434/v1").is_ok());
    assert!(check_local_url("http://[::1]:1234/v1").is_ok());
    for bad in
        ["https://localhost:1234/v1", "http://example.com/v1", "http://localhost.evil.com/v1", "http://user@evil.com/v1", "http://192.168.1.4:1234"]
    {
        assert!(check_local_url(bad).is_err(), "{bad} must be refused");
    }
    // A cloud provider's address can't be changed: the key only ever goes there.
    assert_eq!(Config::new(Provider::Claude, "http://localhost:9/v1", "").unwrap().base_url, "https://api.anthropic.com/v1");
    assert_eq!(Config::new(Provider::Claude, "", "").unwrap().model, "claude-sonnet-5-5");
    assert!(!format!("{:?}", cfg(Provider::Gemini, "")).contains("test-key-123"), "keys never show in debug output");
}

#[test]
fn the_tools_are_the_mcp_servers_own() {
    let specs = tools::specs();
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), tools::TOOL_NAMES.len(), "every Ask AI tool must exist in deckcraft-mcp: {names:?}");
    assert!(specs.iter().all(|s| s.schema["type"] == "object" && !s.description.is_empty()));
    assert!(!names.contains(&"save_presentation") && !names.contains(&"run_command") && !names.contains(&"export"));
    assert!(tools::allowed("engine.execute", &json!({"command": "slide.practice"})));
    assert!(!tools::allowed("engine.execute", &json!({"command": "file.save"})));
    assert!(!tools::allowed("engine.execute", &json!({"command": "file.export"})));
    assert!(!tools::allowed("ui.pointer", &json!({})));
}

#[test]
fn openai_compatible_requests_and_replies() {
    let c = cfg(Provider::LmStudio, "qwen");
    let req = build(&c, "SYS", &conversation(), Some(&tools::specs()));
    assert_eq!(req.url, "http://localhost:1234/v1/chat/completions");
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["messages"][0], json!({"role": "system", "content": "SYS"}));
    assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["name"], "maths_skills");
    assert_eq!(body["messages"][2]["tool_calls"][0]["function"]["arguments"], "{\"search\":\"directed numbers\"}");
    assert_eq!(body["messages"][3], json!({"role": "tool", "tool_call_id": "c1", "content": "{\"skills\": []}"}));
    assert_eq!(body["tools"][0]["type"], "function");
    assert!(req.header("Authorization").is_none(), "local servers get no key");
    let no_tools: Value = serde_json::from_str(&build(&c, "S", &conversation(), None).body).unwrap();
    assert!(no_tools.get("tools").is_none());

    let reply = Response {
        status: 200,
        body: json!({"choices": [{"message": {"role": "assistant", "content": "<think>hmm</think>On it.", "tool_calls": [
            {"id": "x9", "type": "function", "function": {"name": "make_practice_slide", "arguments": "{\"count\": 12}"}}
        ]}, "finish_reason": "tool_calls"}]})
        .to_string(),
    };
    let t = parse(&c, &reply).unwrap();
    assert_eq!(t.text, "On it.");
    assert_eq!(t.calls, vec![ToolCall { id: "x9".into(), name: "make_practice_slide".into(), args: json!({"count": 12}) }]);

    let ollama = cfg(Provider::Ollama, "llama");
    let no = Response { status: 400, body: json!({"error": {"message": "registry.ollama.ai/library/gemma:2b does not support tools"}}).to_string() };
    assert_eq!(parse(&ollama, &no), Err(AiError::NoTools));
    let none = Response {
        status: 400,
        body: json!({"error": "No models loaded. Please load a model in the developer page or use the `lms load` command."}).to_string(),
    };
    assert_eq!(parse(&c, &none), Err(AiError::NoModel(Provider::LmStudio)));
}

#[test]
fn claude_requests_and_replies() {
    let c = cfg(Provider::Claude, "claude-sonnet-5-5");
    let req = build(&c, "SYS", &conversation(), Some(&tools::specs()));
    assert_eq!(req.url, "https://api.anthropic.com/v1/messages");
    assert_eq!(req.header("x-api-key"), Some("test-key-123"));
    assert!(req.header("anthropic-version").is_some());
    assert!(!req.url.contains("test-key") && !req.body.contains("test-key"));
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["system"], "SYS");
    assert_eq!(body["model"], "claude-sonnet-5-5");
    assert!(body["max_tokens"].as_u64().unwrap() > 0);
    assert_eq!(
        body["messages"][1]["content"][0],
        json!({"type": "tool_use", "id": "c1", "name": "maths_skills", "input": {"search": "directed numbers"}})
    );
    assert_eq!(body["messages"][2]["role"], "user");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "c1");
    assert!(body["tools"][0]["input_schema"].is_object());

    let reply = Response {
        status: 200,
        body: json!({"id": "msg_1", "type": "message", "role": "assistant", "stop_reason": "tool_use", "content": [
            {"type": "text", "text": "Let me find that skill."},
            {"type": "tool_use", "id": "toolu_1", "name": "maths_skills", "input": {"search": "negatives"}}
        ]})
        .to_string(),
    };
    let t = parse(&c, &reply).unwrap();
    assert_eq!(t.text, "Let me find that skill.");
    assert_eq!(t.calls[0].id, "toolu_1");
    // Sent back unchanged.
    let echoed =
        build(&c, "S", &[Message::Assistant { text: t.text.clone(), calls: t.calls.clone(), raw: Some((Provider::Claude, t.raw.clone())) }], None);
    let echoed: Value = serde_json::from_str(&echoed.body).unwrap();
    assert_eq!(echoed["messages"][0]["content"], t.raw);

    let err = |status, kind: &str| Response { status, body: json!({"type": "error", "error": {"type": kind, "message": "nope"}}).to_string() };
    assert_eq!(parse(&c, &err(401, "authentication_error")), Err(AiError::BadKey(Provider::Claude)));
    assert!(matches!(parse(&c, &err(429, "rate_limit_error")), Err(AiError::RateLimited(Provider::Claude, _))));
    assert!(matches!(parse(&c, &err(529, "overloaded_error")), Err(AiError::RateLimited(Provider::Claude, _))));
}

#[test]
fn gemini_requests_and_replies() {
    let c = cfg(Provider::Gemini, "gemini-3.5-flash-lite");
    let req = build(&c, "SYS", &conversation(), Some(&tools::specs()));
    assert_eq!(req.url, "https://generativelanguage.googleapis.com/v1beta/models/gemini-3.5-flash-lite:generateContent");
    assert_eq!(req.header("x-goog-api-key"), Some("test-key-123"), "the key goes in a header, never the URL");
    let body: Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "SYS");
    assert_eq!(body["contents"][1]["role"], "model");
    assert_eq!(body["contents"][1]["parts"][0]["functionCall"]["name"], "maths_skills");
    assert_eq!(body["contents"][2]["parts"][0]["functionResponse"]["name"], "maths_skills");
    assert_eq!(body["contents"][2]["parts"][0]["functionResponse"]["response"]["result"], "{\"skills\": []}");
    assert!(body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"].is_object());

    let content = json!({"role": "model", "parts": [
        {"functionCall": {"name": "make_practice_slide", "args": {"count": 12}}, "thoughtSignature": "sig-abc"}
    ]});
    let reply = Response { status: 200, body: json!({"candidates": [{"content": content, "finishReason": "STOP"}]}).to_string() };
    let t = parse(&c, &reply).unwrap();
    assert_eq!(t.calls[0].name, "make_practice_slide");
    assert_eq!(t.calls[0].args, json!({"count": 12}));
    // The thought signature goes back unchanged; a made-up id is never sent.
    let next = vec![
        Message::Assistant { text: String::new(), calls: t.calls.clone(), raw: Some((Provider::Gemini, t.raw.clone())) },
        Message::Tools(vec![ToolReply { id: t.calls[0].id.clone(), name: "make_practice_slide".into(), text: "ok".into(), is_error: false }]),
    ];
    let body: Value = serde_json::from_str(&build(&c, "S", &next, None).body).unwrap();
    assert_eq!(body["contents"][0]["parts"][0]["thoughtSignature"], "sig-abc");
    assert!(body["contents"][1]["parts"][0]["functionResponse"].get("id").is_none());

    let bad = Response {
        status: 400,
        body: json!({"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT"}}).to_string(),
    };
    assert_eq!(parse(&c, &bad), Err(AiError::BadKey(Provider::Gemini)));
    let quota = Response {
        status: 429,
        body: json!({"error": {"code": 429, "message": "Resource has been exhausted", "status": "RESOURCE_EXHAUSTED"}}).to_string(),
    };
    assert!(matches!(parse(&c, &quota), Err(AiError::RateLimited(Provider::Gemini, _))));
}

fn ok(body: Value) -> Result<Response, NetError> {
    Fake::json(200, &body.to_string())
}

#[test]
fn a_local_model_makes_a_practice_slide_through_the_windows_commands() {
    let fake = Arc::new(Fake::with(vec![
        ok(json!({"data": [{"id": "text-embedding-nomic"}, {"id": "qwen/qwen3.6-35b-a3b"}]})),
        ok(json!({"choices": [{"message": {"content": "", "tool_calls": [
            {"id": "a", "type": "function", "function": {"name": "maths_skills", "arguments": "{\"search\":\"subtracting negatives\"}"}}
        ]}}]})),
        ok(json!({"choices": [{"message": {"content": "", "tool_calls": [
            {"id": "b", "type": "function", "function": {"name": "make_practice_slide", "arguments": "{\"skill\":\"y7-directed-sub\",\"count\":12}"}}
        ]}}]})),
        ok(json!({"choices": [{"message": {"content": "I made 12 questions on slide 2."}}]})),
    ]));
    let mut agent = Agent::new(fake.clone(), Arc::new(Memory::default()));
    agent.send(Config::new(Provider::LmStudio, "", "").unwrap(), "SYS".into(), "12 questions on subtracting negatives".into()).unwrap();
    let events = drive(&mut agent, &|method, params| {
        assert_eq!(method, "engine.execute");
        match params["command"].as_str().unwrap() {
            "maths.skills" => Ok(json!({"skills": [{"key": "y7-directed-sub", "name": "Subtract directed numbers"}]})),
            "slide.practice" => Ok(json!({"index": 1, "count": 12, "questions": []})),
            other => Err(format!("unexpected {other}")),
        }
    });
    assert_eq!(events.first(), Some(&Event::Model("qwen/qwen3.6-35b-a3b".into())));
    let lines: Vec<&str> = events.iter().filter_map(|e| if let Event::ToolFinished { line, .. } = e { Some(line.as_str()) } else { None }).collect();
    assert_eq!(lines, ["Looked up skills for “subtracting negatives”: 1 found", "Made a slide: 12 questions on Subtract directed numbers (slide 2)"]);
    assert!(events.contains(&Event::Text("I made 12 questions on slide 2.".into())));
    assert_eq!(events.last(), Some(&Event::Done));
    let sent = fake.requests();
    assert_eq!(sent[0].url, "http://localhost:1234/v1/models");
    let last: Value = serde_json::from_str(&sent[3].body).unwrap();
    assert_eq!(last["model"], "qwen/qwen3.6-35b-a3b");
    assert_eq!(last["messages"].as_array().unwrap().last().unwrap()["role"], "tool");
    assert_eq!(agent.history().len(), 6);
}

#[test]
fn a_model_without_tools_answers_in_words() {
    let fake = Arc::new(Fake::with(vec![
        Fake::json(400, &json!({"error": "gemma does not support tools"}).to_string()),
        ok(json!({"choices": [{"message": {"content": "Here is a starter: ..."}}]})),
    ]));
    let mut agent = Agent::new(fake.clone(), Arc::new(Memory::default()));
    agent.send(Config::new(Provider::Ollama, "", "gemma").unwrap(), "SYS".into(), "hi".into()).unwrap();
    let events = drive(&mut agent, &|_, _| Err("no".into()));
    assert_eq!(events, vec![Event::TextOnly, Event::Text("Here is a starter: ...".into()), Event::Done]);
    let second: Value = serde_json::from_str(&fake.requests()[1].body).unwrap();
    assert!(second.get("tools").is_none());
}

#[test]
fn failures_say_what_to_do() {
    let mut agent = Agent::new(Arc::new(Fake::with(vec![Err(NetError::Refused)])), Arc::new(Memory::default()));
    agent.send(Config::new(Provider::LmStudio, "", "m").unwrap(), "S".into(), "hi".into()).unwrap();
    let events = drive(&mut agent, &|_, _| Err("no".into()));
    let Some(Event::Failed(e)) = events.last() else { panic!("{events:?}") };
    assert_eq!(e, &AiError::NotRunning(Provider::LmStudio));
    assert!(e.message().contains("Start server") && e.message().contains("lms server start"));

    // No key: nothing is sent anywhere.
    let fake = Arc::new(Fake::default());
    let mut agent = Agent::new(fake.clone(), Arc::new(Memory::default()));
    agent.send(Config::new(Provider::Claude, "", "").unwrap(), "S".into(), "hi".into()).unwrap();
    let events = drive(&mut agent, &|_, _| Err("no".into()));
    assert_eq!(events, vec![Event::Failed(AiError::NoKey(Provider::Claude))]);
    assert!(fake.requests().is_empty());

    // With a key, it goes in the header.
    let keys = Arc::new(Memory::default());
    keys.set(Provider::Claude, "sk-test").unwrap();
    let fake = Arc::new(Fake::with(vec![Fake::json(
        401,
        &json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}).to_string(),
    )]));
    let mut agent = Agent::new(fake.clone(), keys);
    agent.send(Config::new(Provider::Claude, "", "").unwrap(), "S".into(), "hi".into()).unwrap();
    let events = drive(&mut agent, &|_, _| Err("no".into()));
    assert_eq!(events, vec![Event::Failed(AiError::BadKey(Provider::Claude))]);
    assert_eq!(fake.requests()[0].header("x-api-key"), Some("sk-test"));
}

#[test]
fn stop_abandons_the_request_and_the_next_one_starts_clean() {
    let fake = Arc::new(Fake::with(vec![
        ok(
            json!({"choices": [{"message": {"content": "", "tool_calls": [{"id": "a", "type": "function", "function": {"name": "make_practice_slide", "arguments": "{}"}}]}}]}),
        ),
        ok(json!({"choices": [{"message": {"content": "Hello"}}]})),
    ]));
    let mut agent = Agent::new(fake.clone(), Arc::new(Memory::default()));
    agent.send(Config::new(Provider::LmStudio, "", "m").unwrap(), "S".into(), "first".into()).unwrap();
    // Wait for the tool's control call, then stop instead of answering.
    let t0 = Instant::now();
    while !agent.poll().iter().any(|e| matches!(e, Event::Control { .. })) {
        assert!(t0.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    agent.stop();
    assert!(!agent.busy());
    assert!(agent.poll().is_empty());
    std::thread::sleep(Duration::from_millis(250));
    agent.send(Config::new(Provider::LmStudio, "", "m").unwrap(), "S".into(), "second".into()).unwrap();
    let events = drive(&mut agent, &|_, _| Err("no".into()));
    assert_eq!(events, vec![Event::Text("Hello".into()), Event::Done]);
    // The unanswered tool call was dropped, so the request is valid.
    let body: Value = serde_json::from_str(&fake.requests()[1].body).unwrap();
    let roles: Vec<&str> = body["messages"].as_array().unwrap().iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "user"]);
}

#[test]
fn a_tool_cannot_reach_beyond_its_commands() {
    // add_text_box runs insert.textBox and a few format commands; file commands are refused.
    let fake = Arc::new(Fake::with(vec![
        ok(
            json!({"choices": [{"message": {"content": "", "tool_calls": [{"id": "a", "type": "function", "function": {"name": "save_presentation", "arguments": "{\"path\":\"/tmp/x.pptx\"}"}}]}}]}),
        ),
        ok(json!({"choices": [{"message": {"content": "ok"}}]})),
    ]));
    let mut agent = Agent::new(fake, Arc::new(Memory::default()));
    agent.send(Config::new(Provider::LmStudio, "", "m").unwrap(), "S".into(), "save it".into()).unwrap();
    let events = drive(&mut agent, &|m, p| panic!("no control call may run: {m} {p}"));
    assert!(events.iter().any(|e| matches!(e, Event::ToolFinished { ok: false, .. })));
    assert_eq!(events.last(), Some(&Event::Done));
}

#[test]
fn pupil_data_is_spotted_and_maths_decks_are_not() {
    let maths = DeckText {
        lines: [
            "Get Ready",
            "Last Lesson",
            "Last Week",
            "A student says 3 - -2 = 1. Explain the mistake.",
            "(3 marks)",
            "Practice Questions",
            "Worked Example",
            "Amira has 5 sweets",
        ]
        .map(String::from)
        .to_vec(),
        tables: vec![vec![vec!["x".into(), "y".into()], vec!["1".into(), "3".into()]]],
    };
    assert_eq!(pupil_data_reason(&maths), None);
    let marks = DeckText { lines: vec![], tables: vec![vec![vec!["Name".into(), "Mark".into()], vec!["A B".into(), "12".into()]]] };
    assert!(pupil_data_reason(&marks).unwrap().contains("names with marks"));
    let names = DeckText {
        lines: ["Amira Khan", "Tom O'Neill", "Jessica Smith", "Oliver Brown", "Priya Patel", "Daniel Jones"].map(String::from).to_vec(),
        tables: vec![],
    };
    assert!(pupil_data_reason(&names).unwrap().contains("names"));
    let upn = DeckText { lines: vec!["UPN: A123".into()], tables: vec![] };
    assert!(pupil_data_reason(&upn).is_some());
}
