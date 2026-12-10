//! Ask AI's tools: a subset of the MCP server's, run through `deckcraft_mcp::call_tool`.
//!
//! The subset leaves out files (open, save, export), raw input (pointer, keys), screenshots and
//! `run_command`: the model makes maths slides and edits text on the open deck, nothing else.
//! [`allowed`] checks each control call those tools make, so a tool can't reach further than that.

use serde_json::{Value, json};

/// The MCP tools the model gets, by name.
pub const TOOL_NAMES: &[&str] = &[
    "maths_skills",
    "exam_skills",
    "make_practice_slide",
    "change_practice_slide",
    "answers_slide",
    "make_get_ready_starter",
    "make_exam_question",
    "insert_equation",
    "inspect_document",
    "inspect_slide",
    "add_slide",
    "go_to_slide",
    "add_text_box",
    "set_text",
];

/// Engine commands those tools run (`engine.execute`).
const COMMANDS: &[&str] = &[
    "maths.skills",
    "maths.examSkills",
    "slide.practice",
    "slide.practiceAnswers",
    "slide.getReady",
    "slide.hubExamQuestion",
    "insert.equation",
    "slide.inspect",
    "slide.new",
    "slide.go",
    "insert.textBox",
    "text.exit",
    "edit.select",
    "format.size",
    "format.color",
    "format.align",
    "text.set",
];

/// Tools that only read: they need no Undo step.
pub fn reads_only(name: &str) -> bool {
    matches!(name, "maths_skills" | "exam_skills" | "inspect_document" | "inspect_slide")
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub title: String,
    pub description: String,
    pub schema: Value,
}

/// The tools, from the MCP server's own definitions.
pub fn specs() -> Vec<ToolSpec> {
    deckcraft_mcp::tool_definitions()
        .into_iter()
        .filter_map(|t| {
            let name = t["name"].as_str()?;
            TOOL_NAMES.contains(&name).then(|| ToolSpec {
                name: name.to_string(),
                title: t["title"].as_str().unwrap_or(name).to_string(),
                description: t["description"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" "),
                schema: t["inputSchema"].clone(),
            })
        })
        .collect()
}

/// May an Ask AI tool make this control call?
pub fn allowed(method: &str, params: &Value) -> bool {
    match method {
        "document.inspect" => true,
        "engine.execute" => params["command"].as_str().is_some_and(|c| COMMANDS.contains(&c)),
        _ => false,
    }
}

/// The text a tool result gives the model, and whether it failed.
pub fn result_text(r: &deckcraft_mcp::ToolResult) -> (String, bool) {
    let text: Vec<&str> = r.content.iter().filter_map(|c| c["text"].as_str()).collect();
    let mut text = text.join("\n");
    // Inspecting a big deck can be long; local models have small context windows.
    if text.len() > 12_000 {
        let mut cut = 12_000;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n… (cut short)");
    }
    (text, r.is_error)
}

/// The activity line the chat shows for a finished tool call, e.g. “Made a slide: 12 questions on
/// Subtract directed numbers”. `skill_name` names a skill key from an earlier `maths_skills`.
pub fn describe(name: &str, args: &Value, result: &str, ok: bool, skill_name: &dyn Fn(&str) -> Option<String>) -> String {
    let r: Value = serde_json::from_str(result).unwrap_or(Value::Null);
    let slide = |v: &Value| v["index"].as_u64().map(|i| format!(" (slide {})", i + 1)).unwrap_or_default();
    let on = || {
        let s = args["skill"].as_str().map(|k| skill_name(k).unwrap_or_else(|| k.to_string()));
        s.or_else(|| args["search"].as_str().map(String::from)).or_else(|| args["topic"].as_str().map(String::from))
    };
    let first_line = || result.lines().next().unwrap_or("").chars().take(160).collect::<String>();
    if !ok {
        let what = specs().into_iter().find(|t| t.name == name).map(|t| t.title).unwrap_or_else(|| name.to_string());
        return format!("Couldn't {}: {}", what.to_lowercase(), first_line());
    }
    match name {
        "maths_skills" => {
            let n = r["skills"].as_array().map_or(0, Vec::len);
            let words = args["search"].as_str().map(|s| format!(" for “{s}”")).unwrap_or_default();
            format!("Looked up skills{words}: {n} found")
        }
        "exam_skills" => "Looked up exam question strands".into(),
        "make_practice_slide" => {
            let made = if r["practice"].is_object() { &r["practice"] } else { &r };
            let n = made["count"].as_u64().or(args["count"].as_u64()).unwrap_or(6);
            let kind = if args["mode"].as_str() == Some("example") { "a worked example".to_string() } else { format!("{n} questions") };
            let topic = on().map(|t| format!(" on {t}")).unwrap_or_default();
            let answers = if r["answers"].is_object() { ", plus an answers slide" } else { "" };
            format!("Made a slide: {kind}{topic}{}{answers}", slide(made))
        }
        "change_practice_slide" => {
            if let Some(n) = args["more"].as_u64() {
                format!("Added {n} questions{}", slide(&r))
            } else {
                format!("New numbers on the practice slide{}", slide(&r))
            }
        }
        "answers_slide" => format!("Made an answers slide{}", slide(&r)),
        "make_get_ready_starter" => {
            let topic = on().map(|t| format!(" on {t}")).unwrap_or_default();
            format!("Made a Get Ready starter{topic}")
        }
        "make_exam_question" => format!("Added an exam question{}", slide(&r)),
        "insert_equation" => format!("Inserted the equation {}", args["linear"].as_str().unwrap_or("")),
        "inspect_document" => "Read the presentation's outline".into(),
        "inspect_slide" => match args["index"].as_u64() {
            Some(i) => format!("Read slide {}", i + 1),
            None => "Read the current slide".into(),
        },
        "add_slide" => match args["title"].as_str().filter(|t| !t.is_empty()) {
            Some(t) => format!("Added a slide: {t}"),
            None => "Added a slide".into(),
        },
        "go_to_slide" => format!("Went to slide {}", args["index"].as_u64().map_or(0, |i| i + 1)),
        "add_text_box" => "Added a text box".into(),
        "set_text" => "Changed some text".into(),
        other => format!("Ran {other}"),
    }
}

/// Skill keys and names in a `maths_skills` result, to name skills in activity lines.
pub fn skill_names(result: &str) -> Vec<(String, String)> {
    let v: Value = serde_json::from_str(result).unwrap_or(json!({}));
    v["skills"].as_array().into_iter().flatten().filter_map(|s| Some((s["key"].as_str()?.to_string(), s["name"].as_str()?.to_string()))).collect()
}
