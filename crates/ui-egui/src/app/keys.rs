use super::SlideApp;
use craft::keymap::{Chord, Key, Mods as KeyMods};
use craft::ui::runtime::focus;
use craft::ui::runtime::keys::{Intent, with_window_intents};

/// Alt+1 addresses slot zero; Alt+9 addresses slot eight. There is no Alt+0 slot.
pub(crate) const QAT_CLAIMS: &[Chord] = &[
    Chord::new(KeyMods::ALT, Key::Num1),
    Chord::new(KeyMods::ALT, Key::Num2),
    Chord::new(KeyMods::ALT, Key::Num3),
    Chord::new(KeyMods::ALT, Key::Num4),
    Chord::new(KeyMods::ALT, Key::Num5),
    Chord::new(KeyMods::ALT, Key::Num6),
    Chord::new(KeyMods::ALT, Key::Num7),
    Chord::new(KeyMods::ALT, Key::Num8),
    Chord::new(KeyMods::ALT, Key::Num9),
];

impl SlideApp {
    /// Applies only the raw input this pass receives after the framework has routed owned keys.
    /// A second pass has no earlier pass's events or queued key state to replay.
    pub(super) fn keyboard(&mut self, ctx: &egui::Context) {
        if crate::dialogs::modal_open(ctx) || self.palette_open {
            return;
        }
        if self.anim_preview.is_some() {
            with_window_intents(ctx, false, |intents| {
                if intents.take(Intent::Cancel) {
                    self.anim_preview = None;
                    true
                } else {
                    false
                }
            });
        }
        if self.session.active().is_none() || self.backstage_open() {
            return;
        }
        for event in ctx.input(|input| input.events.clone()) {
            if crate::dialogs::modal_open(ctx) || self.palette_open || self.backstage_open() {
                break;
            }
            match event {
                // Bound chords fire through the command catalogue and the canvas tool's key claims
                // run the slide's own keys, so a key event here only keeps Tab on the slide.
                egui::Event::Key { key: egui::Key::Tab, pressed: true, .. } if !focus::has_any(ctx) => {
                    // The slide has the keyboard, so Tab is ours (indent, tab character, next
                    // shape). Left to egui it would also focus the first ribbon widget, and
                    // every key after it would go there instead of the slide (#78).
                    ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                }
                // egui 0.37 carries a clipboard image as its own event; it inserts once.
                egui::Event::PasteImage(image) if !focus::has_any(ctx) => {
                    if let Err(error) = self.paste_picture(&image) {
                        self.set_status(error);
                    }
                }
                egui::Event::Text(text) if !focus::has_any(ctx) => {
                    if self.session.active().is_some_and(|d| d.selection.text.is_some() || d.selection.shapes.len() == 1)
                        && let Err(error) = self.session.type_text(&text)
                    {
                        self.set_status(error.to_string());
                    }
                }
                // The canvas composes for a selected shape (`text_host::show_selection_ime`): the first preedit starts
                // editing it, and the framework editor takes the composition from there. A commit or deletion with
                // nothing edited is a stale one and must not replace the shape's text.
                egui::Event::Ime(egui::ImeEvent::Preedit { text, active_range_chars }) if !focus::has_any(ctx) => {
                    if self.session.active().is_some_and(|d| d.selection.text.is_none() && d.selection.shapes.len() == 1)
                        && let Err(error) = self.session.compose_text(&text, active_range_chars.map(|range| (range.start, range.end)))
                    {
                        self.set_status(error.to_string());
                    }
                }
                _ => {}
            }
        }
        self.drain_requests();
    }

    /// A Ctrl/Cmd+V release with no paste seen before it: the clipboard holds only a picture.
    fn paste_released_image(&mut self, image_paste: bool) {
        let img = if image_paste { self.services.clipboard_image.as_mut().and_then(|f| f()) } else { None };
        if let Some(png) = img {
            let data = deckcraft_engine::cmd::base64_encode(&png);
            if let Err(e) = self.session.execute("insert.picture", &json!({"name": "Pasted image.png", "data": data})) {
                self.set_status(e.to_string());
            }
        }
    }

    /// Copy, Cut, Paste and PasteImage act on the slide. `false` when `e` is none of them.
    fn clipboard_event(&mut self, ctx: &egui::Context, e: &egui::Event, pasted_image_event: bool) -> bool {
        match e {
            egui::Event::PasteImage(image) => match color_image_png(image) {
                Ok(png) => {
                    let params = json!({"name": "Pasted image.png", "data": deckcraft_engine::cmd::base64_encode(&png)});
                    if let Err(e) = self.session.execute("insert.picture", &params) {
                        self.set_status(e.to_string());
                    }
                }
                Err(e) => self.set_status(e),
            },
            egui::Event::Copy => self.publish_clipboard(ctx, false),
            egui::Event::Cut => self.publish_clipboard(ctx, true),
            egui::Event::Paste(text) => {
                // Our own marker for objects without text: paste what the session copied.
                let text = if text == OBJECTS_MARKER { String::new() } else { text.clone() };
                // A picture (TIFF from Keynote, a screenshot) lands when the paste has no text.
                // Text keeps its HTML (bold, italic, underline) when the host can read it.
                let html = self.services.clipboard_html.as_mut().and_then(|f| f()).filter(|h| !h.is_empty());
                // egui 0.37 sends `PasteImage` directly; the services fallback stays for
                // integrations that still send an empty `Paste`, and for a browser's Copy
                // Image, whose text is only the picture's link. Never insert twice.
                let wants_picture = text.is_empty() || super::clipboard::names_a_picture(&text, html.as_deref());
                let img = if wants_picture && !pasted_image_event { self.services.clipboard_image.as_mut().and_then(|f| f()) } else { None };
                let revision = self.session.active().map(|d| d.revision);
                let r = match img {
                    Some(png) => self
                        .session
                        .execute("insert.picture", &json!({"name": "Pasted image.png", "data": deckcraft_engine::cmd::base64_encode(&png)})),
                    None => {
                        let mut params = json!({"text": text});
                        if let Some(h) = html {
                            params["html"] = Value::String(h);
                        }
                        self.session.execute("edit.paste", &params)
                    }
                };
                if let Err(e) = r {
                    self.set_status(e.to_string());
                }
                if self.session.active().map(|d| d.revision) != revision {
                    self.note_application_edit(ctx);
                }
            }
            _ => return false,
        }
        true
    }
}

/// Engine key name for an egui key.
pub fn key_name(key: egui::Key) -> &'static str {
    use egui::Key::*;
    match key {
        Enter => "Enter",
        Escape => "Escape",
        Backspace => "Backspace",
        Delete => "Delete",
        Tab => "Tab",
        ArrowLeft => "Left",
        ArrowRight => "Right",
        ArrowUp => "Up",
        ArrowDown => "Down",
        Home => "Home",
        End => "End",
        PageUp => "PageUp",
        PageDown => "PageDown",
        Space => "Space",
        F2 => "F2",
        F5 => "F5",
        F7 => "F7",
        other => other.name(),
    }
}

/// Largest clipboard image accepted before allocating PNG and base64 copies.
const MAX_PASTE_IMAGE_PIXELS: usize = 16_000_000;

/// Checks the paste size before making another pixel buffer.
pub(super) fn paste_image_pixels([w, h]: [usize; 2]) -> Result<usize, String> {
    let pixels = w.checked_mul(h).ok_or_else(|| "the pasted image is too large".to_string())?;
    if pixels == 0 {
        return Err("the pasted image is empty".into());
    }
    if pixels > MAX_PASTE_IMAGE_PIXELS {
        return Err(format!("the pasted image is {w}×{h} pixels; the limit is 16 megapixels"));
    }
    Ok(pixels)
}

/// Encodes a clipboard image as the PNG bytes `insert.picture` stores.
pub(super) fn color_image_png(image: &egui::ColorImage) -> Result<Vec<u8>, String> {
    let pixels = paste_image_pixels(image.size)?;
    if image.pixels.len() != pixels {
        return Err("the pasted image has incomplete pixel data".into());
    }
    let [w, h] = image.size;
    let rgba: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    Ok(deckcraft_render::Image { width: w as u32, height: h as u32, pixels: rgba }.to_png())
}
