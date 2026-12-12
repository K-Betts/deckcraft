//! The Ask AI task pane: where the deck goes, the chat, and the message box. Every button runs an
//! `ai.*` command (see [`super::ask_ai`]).

use egui::{Align, Color32, Frame, Layout, Margin, RichText, Stroke, Ui, vec2};
use serde_json::json;

use super::ask_ai::{ChatKind, PROVIDERS, STARTERS, is_local, provider_name};
use crate::SlideApp;
use crate::theme::{self, Tokens};

const WARN_LIGHT: Color32 = Color32::from_rgb(196, 64, 52);
const WARN_DARK: Color32 = Color32::from_rgb(255, 128, 112);

fn warn(t: &Tokens) -> Color32 {
    if t.dark { WARN_DARK } else { WARN_LIGHT }
}
const LOCAL: Color32 = Color32::from_rgb(52, 150, 96);
const CLOUD: Color32 = Color32::from_rgb(206, 140, 36);

fn run(app: &mut SlideApp, id: &str, p: serde_json::Value) {
    if let Err(e) = app.run(id, p) {
        app.maths.ask_ai.chat.push(super::ask_ai::ChatItem { kind: ChatKind::Error, text: e });
        app.maths.ask_ai.scroll = true;
    }
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn show(app: &mut SlideApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
    ui.set_max_width(ui.available_width());
    if !app.ask_ai_available() {
        ui.label(RichText::new("Ask AI is in the DeckCraft app for Mac, not the web version.").color(t.text_dim));
        return;
    }
    if !app.ui.maths.ask_ai.enabled {
        off_card(app, ui, &t);
        return;
    }
    provider_row(app, ui, &t);
    if app.maths.ask_ai.show_settings {
        settings(app, ui, &t);
    }
    ui.add_space(4.0);
    ui.separator();
    // The pane's body may scroll as a whole: size the chat to what is visible so the message box stays on screen.
    let input_height = 96.0;
    let visible = ui.clip_rect().bottom().min(ui.max_rect().bottom()) - ui.cursor().top();
    let chat_height = (visible - input_height).max(80.0);
    egui::ScrollArea::vertical().id_salt("askAiChat").max_height(chat_height).auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        chat(app, ui, &t);
        if app.maths.ask_ai.scroll {
            app.maths.ask_ai.scroll = false;
            ui.scroll_to_cursor(Some(Align::BOTTOM));
        }
    });
    ui.separator();
    input(app, ui, &t);
}

fn off_card(app: &mut SlideApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(8.0);
    ui.label(
        RichText::new(
            "Ask for slides in your own words: a starter, practice questions, an answers slide or a worked example. The AI makes them with DeckCraft's maths tools, and Undo takes back each change.",
        )
        .color(t.text),
    );
    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "It starts with a model on this Mac (LM Studio or Ollama), so nothing leaves the computer. Gemini and Claude are optional and need your own key. Nothing is sent until you switch this on and send a message.",
        )
        .size(12.0)
        .color(t.text_dim),
    );
    ui.add_space(10.0);
    if ui.button("Switch on Ask AI").clicked() {
        run(app, "ai.enable", json!({"on": true}));
    }
}

fn provider_row(app: &mut SlideApp, ui: &mut Ui, t: &Tokens) {
    let current = app.ui.maths.ask_ai.provider.clone();
    ui.horizontal(|ui| {
        let mut picked = current.clone();
        egui::ComboBox::from_id_salt("askAiProvider").selected_text(provider_name(&current)).width(120.0).show_ui(ui, |ui| {
            for (id, name, place) in PROVIDERS {
                ui.selectable_value(&mut picked, id.to_string(), format!("{name} ({place})"));
            }
        });
        if picked != current {
            run(app, "ai.provider", json!({"provider": picked}));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = if app.maths.ask_ai.show_settings { "Done" } else { "Settings" };
            if ui.small_button(label).on_hover_text("Model, address and API key").clicked() {
                app.maths.ask_ai.show_settings = !app.maths.ask_ai.show_settings;
            }
            if !app.maths.ask_ai.chat.is_empty() && !app.maths.ask_ai.busy && ui.small_button("New chat").clicked() {
                run(app, "ai.clear", json!({}));
            }
        });
    });
    let provider = app.ui.maths.ask_ai.provider.clone();
    let (color, place) = PROVIDERS.iter().find(|p| p.0 == provider).map_or((LOCAL, ""), |p| (if is_local(p.0) { LOCAL } else { CLOUD }, p.2));
    ui.horizontal(|ui| {
        dot(ui, color);
        ui.label(RichText::new(place).size(12.0).color(t.text_dim));
    });
    // A cloud provider's key: read the keychain once, when it is picked.
    if !is_local(&provider_name_id(app)) && !app.maths.ask_ai.has_key.contains_key(&provider_name_id(app)) {
        let id = provider_name_id(app);
        let has = app.services.maths.ask_ai.as_ref().and_then(|b| b.has_key(&id).ok()).unwrap_or(false);
        app.maths.ask_ai.has_key.insert(id.clone(), has);
        if !has {
            app.maths.ask_ai.show_settings = true;
        }
    }
}

fn provider_name_id(app: &SlideApp) -> String {
    app.ui.maths.ask_ai.provider.clone()
}

fn settings(app: &mut SlideApp, ui: &mut Ui, t: &Tokens) {
    let provider = provider_name_id(app);
    Frame::new().fill(t.card).stroke(Stroke::new(1.0, t.card_border)).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut model = app.ui.maths.ask_ai.model();
        ui.label(RichText::new("Model").size(12.0).color(t.text_dim));
        let hint = match provider.as_str() {
            "gemini" => "gemini-3.5-flash-lite",
            "claude" => "claude-sonnet-5-5",
            _ => "The model loaded in the app",
        };
        let r = ui.add(egui::TextEdit::singleline(&mut model).hint_text(hint).desired_width(f32::INFINITY));
        if r.changed() {
            app.ui.maths.ask_ai.models.insert(provider.clone(), model.clone());
        }
        if r.lost_focus() {
            run(app, "ai.provider", json!({"model": model}));
        }
        ui.add_space(6.0);
        if is_local(&provider) {
            let mut url = app.ui.maths.ask_ai.url();
            ui.label(RichText::new("Address on this Mac").size(12.0).color(t.text_dim));
            let default = if provider == "ollama" { "http://localhost:11434/v1" } else { "http://localhost:1234/v1" };
            let r = ui.add(egui::TextEdit::singleline(&mut url).hint_text(default).desired_width(f32::INFINITY));
            if r.changed() {
                app.ui.maths.ask_ai.urls.insert(provider.clone(), url.clone());
            }
            if r.lost_focus() {
                run(app, "ai.provider", json!({"url": url}));
            }
            ui.add_space(4.0);
            let how = if provider == "ollama" {
                "Open the Ollama app, or run `ollama serve`. Pull a model that can use tools, such as qwen3."
            } else {
                "In LM Studio: load a model, then Developer › Start server (or `lms server start`). Qwen and Gemma models can use DeckCraft's tools."
            };
            ui.label(RichText::new(how).size(12.0).color(t.text_dim));
        } else {
            let saved = app.maths.ask_ai.has_key.get(&provider).copied().unwrap_or(false);
            ui.label(RichText::new(format!("{} API key", provider_name(&provider))).size(12.0).color(t.text_dim));
            ui.horizontal(|ui| {
                let hint = if saved { "Saved in your Keychain" } else { "Paste your key" };
                ui.add(egui::TextEdit::singleline(&mut app.maths.ask_ai.key_draft).password(true).hint_text(hint).desired_width(ui.available_width() - 70.0));
                let draft = app.maths.ask_ai.key_draft.trim().to_string();
                if ui.add_enabled(!draft.is_empty(), egui::Button::new("Save")).clicked() {
                    run(app, "ai.setKey", json!({"provider": provider, "key": draft}));
                }
            });
            if saved && ui.small_button("Remove key").clicked() {
                run(app, "ai.forgetKey", json!({"provider": provider}));
            }
            let note = if provider == "claude" {
                "Claude costs money for each request, billed to your Anthropic account. Get a key at console.anthropic.com. Never send pupil data to Claude."
            } else {
                "Gemini's free tier needs a key from aistudio.google.com. Use it only for school documents your school allows on Google."
            };
            ui.label(RichText::new(note).size(12.0).color(t.text_dim));
        }
        ui.add_space(4.0);
        if ui.small_button("Switch off Ask AI").clicked() {
            run(app, "ai.enable", json!({"on": false}));
        }
    });
}

fn chat(app: &mut SlideApp, ui: &mut Ui, t: &Tokens) {
    ui.add_space(6.0);
    if app.maths.ask_ai.chat.is_empty() && app.maths.ask_ai.pending.is_none() {
        ui.label(RichText::new("Ask for something on the open presentation, or start from one of these:").color(t.text_dim));
        ui.add_space(4.0);
        for s in STARTERS {
            if ui.add(egui::Button::new(RichText::new(s).color(t.text)).frame(false)).on_hover_text("Put this in the message box").clicked() {
                app.maths.ask_ai.input = s.to_string();
            }
        }
    }
    let width = ui.available_width();
    for item in &app.maths.ask_ai.chat {
        match item.kind {
            ChatKind::You => {
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    Frame::new().fill(t.accent.gamma_multiply(0.16)).corner_radius(10).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                        ui.set_max_width(width * 0.82);
                        ui.with_layout(Layout::top_down(Align::Min), |ui| ui.label(RichText::new(&item.text).color(t.text)));
                    });
                });
            }
            ChatKind::Ai => {
                ui.label(RichText::new(&item.text).color(t.text));
            }
            ChatKind::Activity { ok } => {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(vec2(3.0, 16.0), egui::Sense::hover());
                    ui.painter().rect_filled(rect, 1.5, if ok { t.accent } else { warn(t) });
                    let text = RichText::new(&item.text).size(12.5);
                    ui.label(if ok { text.color(t.text) } else { text.color(warn(t)) });
                });
            }
            ChatKind::Note => {
                ui.label(RichText::new(&item.text).size(12.0).italics().color(t.text_dim));
            }
            ChatKind::Error => {
                Frame::new().fill(warn(t).gamma_multiply(0.12)).corner_radius(8).inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&item.text).color(t.text));
                });
            }
        }
        ui.add_space(6.0);
    }
    if app.maths.ask_ai.busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Working…").color(t.text_dim));
        });
    }
    if let Some(p) = app.maths.ask_ai.pending.clone() {
        confirm_card(app, ui, t, &p);
    }
}

fn confirm_card(app: &mut SlideApp, ui: &mut Ui, t: &Tokens, p: &super::ask_ai::Pending) {
    let name = provider_name(&p.provider);
    let (fill, stroke) = if p.warning.is_some() { (warn(t).gamma_multiply(0.14), warn(t)) } else { (t.card, t.card_border) };
    Frame::new().fill(fill).stroke(Stroke::new(1.0, stroke)).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(format!("Send this presentation to {name}?")).font(theme::bold(13.5)).color(t.text));
        ui.add_space(2.0);
        ui.label(
            RichText::new(format!(
                "{name} will get the slide titles and the current slide's text, and can read any slide while it works. You're asked once for each presentation."
            ))
            .size(12.5)
            .color(t.text),
        );
        if let Some(why) = &p.warning {
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "This presentation may hold pupil data: {why}. Pupil names, marks and photos must not go to a cloud AI. Use the model on this Mac instead."
                ))
                .strong()
                .color(warn(t)),
            );
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button("Use LM Studio instead").clicked() {
                run(app, "ai.cancel", json!({}));
                run(app, "ai.provider", json!({"provider": "lmstudio"}));
            }
            let send = if p.warning.is_some() { format!("Send to {name} anyway") } else { format!("Send to {name}") };
            if ui.button(send).clicked() {
                run(app, "ai.confirm", json!({}));
            }
            if ui.button("Cancel").clicked() {
                run(app, "ai.cancel", json!({}));
            }
        });
    });
}

fn input(app: &mut SlideApp, ui: &mut Ui, t: &Tokens) {
    let busy = app.maths.ask_ai.busy;
    let waiting = app.maths.ask_ai.pending.is_some();
    let edit = egui::TextEdit::multiline(&mut app.maths.ask_ai.input)
        .hint_text("Ask for a slide, e.g. 12 questions on subtracting negatives")
        .desired_rows(2)
        .desired_width(f32::INFINITY)
        .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter)));
    let r = ui.add_enabled(!waiting, edit);
    let enter = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Enter to send, Shift+Enter for a new line").size(11.0).color(t.text_faint));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if busy {
                if ui.button("Stop").clicked() {
                    run(app, "ai.stop", json!({}));
                }
            } else {
                let text = app.maths.ask_ai.input.trim().to_string();
                if (ui.add_enabled(!text.is_empty() && !waiting, egui::Button::new("Send")).clicked() || (enter && !text.is_empty() && !waiting))
                    && !text.is_empty()
                {
                    run(app, "ai.send", json!({"text": text}));
                }
            }
        });
    });
}
