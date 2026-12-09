//! Teacher Mode ink, kept on the slide it was drawn on.
//!
//! The overlay (in `deckcraft-ui-egui`) turns a slide's marks into text; this command only stores
//! that text as a slide tag, so it is saved with the deck (`.deckcraft` and, as an add-in tag,
//! `.pptx`) and can never end up on another deck. The engine does not read the text.

use serde_json::{Value, json};

use super::{CommandSpec, bad, cmd, has_doc, opt_usize_param, str_param};
use crate::{Result, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "slide.teacherInk",
        "Keep Teacher Mode Ink",
        [],
        None,
        "{index: slide, ink?: the slide's marks as text (absent, null or empty removes them)} → {changed}",
        has_doc,
        teacher_ink
    )]
}

/// The slide tag that holds a slide's Teacher Mode ink (text made by the overlay).
pub const TEACHER_INK_TAG: &str = "deckcraft.teacherInk";

fn teacher_ink(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "slide.teacherInk";
    let index = match opt_usize_param(p, "index", CMD)? {
        Some(i) => i,
        None => return Err(bad(CMD, "`index` is required")),
    };
    let ink = str_param(p, "ink").filter(|t| !t.is_empty());
    let st = s.doc()?;
    let Some(slide) = st.doc.slides.get(index) else {
        return Err(bad(CMD, format!("no slide {index}")));
    };
    let now = slide.tags.iter().find(|(k, _)| k == TEACHER_INK_TAG).map(|(_, v)| v.as_str());
    if now == ink {
        return Ok(json!({"changed": false}));
    }
    let ink = ink.map(str::to_string);
    s.edit(|doc, _| {
        let sl = std::sync::Arc::make_mut(&mut doc.slides[index]);
        sl.tags.retain(|(k, _)| k != TEACHER_INK_TAG);
        if let Some(t) = ink {
            sl.tags.push((TEACHER_INK_TAG.to_string(), t));
        }
        Ok(())
    })?;
    Ok(json!({"changed": true}))
}

/// The slide's stored ink text, if any.
pub fn read_ink(slide: &deckcraft_model::Slide) -> Option<&str> {
    slide.tags.iter().find(|(k, _)| k == TEACHER_INK_TAG).map(|(_, v)| v.as_str())
}
