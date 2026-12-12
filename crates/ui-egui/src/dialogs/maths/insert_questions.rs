//! Insert › Practice Questions: type a skill as you would say it ("add fractions with the same
//! denominator", or an example such as "1/3 and 1/6"), or pick one from the list; choose how many
//! questions, or one worked example, and the slide goes in, each answer after its question
//! appearing on a click. All from the keyboard: type, ↑/↓, Enter. A set of questions has a Reroll
//! button on the slide, and the Questions pane beside it fine-tunes it.

use deckcraft_engine::cmd::question_set::{self, SetSkill};
use deckcraft_engine::latex::{Segment, segments};
use deckcraft_engine::questions::LEVEL_NAMES;
use egui::{Color32, Key, RichText, Sense, Stroke, Ui, vec2};
use serde_json::json;

use super::Dialog;
use super::get_ready::fresh_seed;
use super::question_pane::{skills, with_bank};
use crate::SlideApp;
use crate::theme::{self, Tokens};

/// The dialog's id for `app.dialog`.
pub(crate) const ID: &str = "insertQuestions";
/// How many questions can be chosen, and the one chosen first.
pub(crate) const COUNTS: [usize; 5] = [4, 6, 8, 10, 12];
const SHOWN: usize = 6;
const WIDTH: f32 = 460.0;
/// The height of one skill in the list (its name, and its example with stacked fractions).
const ROW_H: f32 = 56.0;

/// The skills that fit what was typed, worked out again only when the words change; with nothing
/// typed, every skill (of `strand`, when one is chosen), to browse.
fn matches(app: &mut SlideApp, query: &str, strand: &str) -> Vec<SetSkill> {
    let query = query.trim();
    if query.is_empty() {
        return skills(app).into_iter().filter(|s| strand.is_empty() || s.strand == strand).collect();
    }
    if let Some((q, found)) = &app.maths.qpane.found
        && q == query
    {
        return found.clone();
    }
    let found: Vec<SetSkill> = question_set::search_in(&skills(app), query, SHOWN).into_iter().map(|h| h.skill).collect();
    app.maths.qpane.found = Some((query.to_string(), found.clone()));
    found
}

/// A question as it will look: words, and fractions stacked as on the slide. A whole number
/// before a fraction (a mixed number) stays beside it.
pub(crate) fn example(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for seg in segments(text) {
            match seg {
                Segment::Text(t) => {
                    if !t.trim().is_empty() {
                        ui.label(RichText::new(t.trim()).size(size).color(color));
                    }
                }
                Segment::Math(m) => maths(ui, &m, size, color),
            }
        }
    });
}

/// Draws maths in its linear form (`1/2 + 3/4`, `(a+1)/2`) with each fraction stacked.
fn maths(ui: &mut Ui, m: &str, size: f32, color: Color32) {
    let atoms = atoms(m);
    let mut i = 0;
    let mut run = String::new();
    while i < atoms.len() {
        if i + 2 < atoms.len() && atoms.get(i + 1).map(String::as_str) == Some("/") && is_operand(&atoms[i]) && is_operand(&atoms[i + 2]) {
            plain(ui, &run, size, color);
            run.clear();
            fraction(ui, unwrap(&atoms[i]), unwrap(&atoms[i + 2]), size, color);
            i += 3;
        } else {
            run.push_str(&atoms[i]);
            i += 1;
        }
    }
    plain(ui, &run, size, color);
}

/// Splits linear maths into bracketed groups, runs of letters and digits, and single symbols.
fn atoms(m: &str) -> Vec<String> {
    let chars: Vec<char> = m.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '(' {
            let mut depth = 0;
            let start = i;
            while i < chars.len() {
                match chars[i] {
                    '(' => depth += 1,
                    ')' => depth -= 1,
                    _ => {}
                }
                i += 1;
                if depth == 0 {
                    break;
                }
            }
            out.push(chars[start..i].iter().collect());
        } else if c.is_alphanumeric() || c == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '.') {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            out.push(c.to_string());
            i += 1;
        }
    }
    out
}

fn is_operand(a: &str) -> bool {
    a.starts_with('(') || a.chars().next().is_some_and(|c| c.is_alphanumeric())
}

fn unwrap(a: &str) -> &str {
    a.strip_prefix('(').and_then(|x| x.strip_suffix(')')).unwrap_or(a)
}

fn plain(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    if !text.trim().is_empty() {
        ui.label(RichText::new(text.trim()).size(size).color(color));
    }
}

fn fraction(ui: &mut Ui, num: &str, den: &str, size: f32, color: Color32) {
    let small = size * 0.78;
    let (n, d) = (num.to_string(), den.to_string());
    let font = egui::FontId::proportional(small);
    let galley = |t: &str| ui.painter().layout_no_wrap(t.trim().to_string(), font.clone(), color);
    let (gn, gd) = (galley(&n), galley(&d));
    let w = gn.size().x.max(gd.size().x) + 4.0;
    let h = gn.size().y + gd.size().y + 3.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let mid = rect.top() + gn.size().y + 1.5;
    let p = ui.painter();
    p.galley(egui::pos2(rect.center().x - gn.size().x / 2.0, rect.top()), gn, color);
    p.hline(rect.x_range(), mid, Stroke::new(1.2, color));
    p.galley(egui::pos2(rect.center().x - gd.size().x / 2.0, mid + 1.5), gd, color);
}

fn field_num(d: &mut Dialog, key: &str, default: usize) -> usize {
    d.get(key, &default.to_string()).parse().unwrap_or(default)
}

/// Draws the dialog; true when it should close.
pub(crate) fn dialog(app: &mut SlideApp, ui: &mut Ui, d: &mut Dialog) -> bool {
    let t = Tokens::get(ui.ctx());
    ui.set_width(WIDTH);
    let mut query = d.get("q", "");
    let mut sel = field_num(d, "sel", 0);
    let count = field_num(d, "count", question_set::DEFAULT_COUNT);

    let mut strand = d.get("strand", "");
    let found = matches(app, &query, &strand);
    // ↑ and ↓ move through the matches while the words keep the focus.
    let (up, down, enter) = ui.input_mut(|i| {
        (i.consume_key(egui::Modifiers::NONE, Key::ArrowUp), i.consume_key(egui::Modifiers::NONE, Key::ArrowDown), i.key_pressed(Key::Enter))
    });
    if down && sel + 1 < found.len() {
        sel += 1;
    }
    if up {
        sel = sel.saturating_sub(1);
    }
    // Keep the chosen row in sight when the keys move it (a mouse scroll is left alone).
    let follow = down || up;

    // While browsing nothing is chosen until the teacher picks a row (a click or ↑/↓), so Enter
    // on the empty box cannot insert whichever skill happens to come first.
    let mut picked = d.fields.contains_key("picked");
    if (down || up) && query.trim().is_empty() {
        if !picked {
            sel = 0;
        }
        picked = true;
    }

    let edit = ui.add(
        egui::TextEdit::singleline(&mut query)
            .hint_text("Type a skill, e.g. add fractions with the same denominator")
            .desired_width(f32::INFINITY)
            .font(egui::FontId::proportional(15.0))
            .margin(vec2(10.0, 8.0)),
    );
    if !d.fields.contains_key("focused") {
        edit.request_focus();
        d.fields.insert("focused".into(), "1".into());
    }
    if edit.changed() {
        picked = false;
        sel = 0;
        d.fields.remove("level");
    }
    let mut found = if edit.changed() { matches(app, &query, &strand) } else { found };
    let mut sel = sel.min(found.len().saturating_sub(1));

    ui.add_space(6.0);
    let mut clicked_go = false;
    let browsing = query.trim().is_empty();
    if browsing {
        ui.label(RichText::new("Type a skill (“expand brackets”, or an example like “1/3 + 1/6”), or pick one below.").size(12.0).color(t.text_dim));
        let mut strands: Vec<String> = vec![];
        for k in skills(app) {
            if !strands.contains(&k.strand) {
                strands.push(k.strand);
            }
        }
        let before = strand.clone();
        let r = egui::ComboBox::from_id_salt("practice-strand")
            .selected_text(if strand.is_empty() { "Every strand" } else { strand.as_str() })
            .width(260.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut strand, String::new(), "Every strand");
                for s in &strands {
                    ui.selectable_value(&mut strand, s.clone(), s);
                }
            });
        r.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Strand"));
        if strand != before {
            sel = 0;
            picked = false;
            d.fields.remove("level");
            found = matches(app, &query, &strand);
        }
        if found.is_empty() {
            ui.label(RichText::new("There are no practice questions in this copy of DeckCraft.").size(12.0).color(t.text_dim));
        }
    } else if found.is_empty() {
        ui.label(RichText::new("No skill matches those words. Try fewer, or other words for it.").size(12.0).color(t.text_dim));
    }
    let mut chosen = sel;
    egui::ScrollArea::vertical().id_salt("practice-skills").max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
        // Browsing lists hundreds of skills: only the ones in sight are laid out.
        for (i, sk) in found.iter().enumerate() {
            let on = i == sel && (picked || !browsing);
            let row = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), ROW_H));
            if !(ui.is_rect_visible(row) || (on && follow)) {
                ui.allocate_exact_size(row.size(), Sense::hover());
                continue;
            }
            let frame = egui::Frame::new()
                .fill(if on { t.selected } else { Color32::TRANSPARENT })
                .corner_radius(theme::radius::CONTROL)
                .inner_margin(egui::Margin::symmetric(10, 6));
            let r = frame
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(ROW_H - 12.0);
                    // A long name or example is cut off, never allowed to widen the window.
                    ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    ui.label(RichText::new(&sk.name).size(13.5).strong().color(t.text));
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(
                                [sk.strand.as_str(), sk.year.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · "),
                            )
                            .size(11.0)
                            .color(t.text_faint),
                        );
                        ui.add_space(6.0);
                        example(ui, &sk.example, 12.5, t.text_dim);
                    });
                })
                .response
                .interact(Sense::click());
            let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListItem, true, on, &sk.name));
            if on && follow {
                r.scroll_to_me(None);
            }
            if r.clicked() {
                chosen = i;
                picked = true;
            }
            if r.double_clicked() {
                chosen = i;
                picked = true;
                clicked_go = true;
            }
        }
    });
    let sk = found.get(chosen).filter(|_| picked || !browsing).cloned();

    let mut level = d.get("level", "").parse::<u8>().ok();
    let mut count = count;
    let mut worked = d.get("example", "") == "1";
    if let Some(sk) = &sk {
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("How many").size(12.5).color(t.text_dim));
            ui.add_space(4.0);
            for n in COUNTS {
                if ui
                    .add(egui::Button::selectable(!worked && count == n, RichText::new(n.to_string()).size(13.0)).min_size(vec2(34.0, 28.0)))
                    .clicked()
                {
                    count = n;
                    worked = false;
                }
            }
            ui.add_space(6.0);
            if ui.add(egui::Button::selectable(worked, RichText::new("One worked example").size(13.0)).min_size(vec2(0.0, 28.0))).clicked() {
                worked = true;
            }
        });
        let levels: Vec<u8> = (1u8..=4).filter(|l| sk.levels[usize::from(*l) - 1] > 0).collect();
        if levels.len() > 1 {
            let current = level.filter(|l| levels.contains(l)).unwrap_or_else(|| sk.default_level());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Level").size(12.5).color(t.text_dim));
                ui.add_space(26.0);
                for l in &levels {
                    if ui.add(egui::Button::selectable(current == *l, LEVEL_NAMES[usize::from(*l) - 1]).min_size(vec2(64.0, 28.0))).clicked() {
                        level = Some(*l);
                    }
                }
            });
        }
    }
    if let Some(e) = d.fields.get("error") {
        ui.label(RichText::new(e).size(12.0).color(Color32::from_rgb(0xC2, 0x41, 0x0C)));
    }

    ui.add_space(8.0);
    let mut close = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let go = ui.add_enabled(
            sk.is_some(),
            egui::Button::new(RichText::new("Insert").color(t.accent_text).font(theme::bold(13.0)))
                .fill(t.accent)
                .corner_radius(theme::radius::CONTROL)
                .min_size(vec2(96.0, 32.0)),
        );
        if ui.add(egui::Button::new(RichText::new("Cancel").color(t.text_dim)).fill(Color32::TRANSPARENT).min_size(vec2(80.0, 32.0))).clicked() {
            close = true;
        }
        ui.label(RichText::new("↑↓ to choose · Enter to insert").size(11.0).color(t.text_faint));
        if go.clicked() {
            clicked_go = true;
        }
    });

    d.fields.insert("q".into(), query);
    d.fields.insert("sel".into(), chosen.to_string());
    d.fields.insert("count".into(), count.to_string());
    if let Some(l) = level {
        d.fields.insert("level".into(), l.to_string());
    }
    d.fields.insert("strand".into(), strand);
    if picked {
        d.fields.insert("picked".into(), "1".into());
    } else {
        d.fields.remove("picked");
    }
    d.fields.insert("example".into(), if worked { "1".into() } else { String::new() });
    // Enter with nothing chosen does nothing; the box keeps the keys, so ↑/↓ still work.
    if enter && sk.is_none() {
        edit.request_focus();
    }
    if let Some(sk) = sk
        && (clicked_go || enter)
    {
        let difficulty =
            level.filter(|l| sk.levels.get(usize::from(*l).wrapping_sub(1)).is_some_and(|n| *n > 0)).unwrap_or_else(|| sk.default_level());
        let (command, params) = if worked {
            ("slide.practice", json!({"mode": "example", "skill": sk.key, "difficulty": difficulty, "seed": fresh_seed()}))
        } else {
            ("questions.insertSet", json!({"skill": sk.key, "difficulty": difficulty, "count": count, "seed": fresh_seed()}))
        };
        match with_bank(app, params).and_then(|p| app.run(command, p)) {
            Ok(_) => return true,
            Err(e) => {
                d.fields.insert("error".into(), e);
            }
        }
    }
    close
}
