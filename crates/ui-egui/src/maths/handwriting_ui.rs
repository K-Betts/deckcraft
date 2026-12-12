//! "Train my handwriting": a full-window screen that asks for one symbol at a time on a large
//! writing box with fixed guide lines, saving after every sample. It takes the place of the
//! editor or of a running show (which stays as it was, ink and all) until Done is pressed.
//!
//! Where training has got to is worked out from how many samples each symbol has, so leaving and
//! coming back later carries on without storing a cursor.

use std::collections::BTreeSet;

use egui::{Align, Align2, Color32, Event, Layout, PointerButton, Pos2, Rect, RichText, Sense, Shape, Stroke, Ui, UiBuilder, pos2, vec2};

use super::handwriting::{counts, locked_message};
use super::ink_profile::{DIGITS, Guide, LOWERCASE, Profile, SIGNS, UPPERCASE};
use super::ink_recogniser::{Accuracy, leave_one_out};
use crate::SlideApp;
use crate::theme::{self, Tokens, radius};

/// Samples asked for each symbol.
pub const SAMPLES_WANTED: usize = 5;
/// Where the guide lines sit, as fractions of the writing box's height.
const CAP_LINE: f32 = 0.22;
const BASELINE: f32 = 0.67;
/// The tallest the writing box gets (points): beyond this a finger has too far to travel.
const BOX_MAX: f32 = 440.0;
/// With less height than this (and room across) the words go beside the writing box.
const SHORT: f32 = 520.0;
const BESIDE_WIDTH: f32 = 680.0;
const COLUMN: f32 = 280.0;
/// Ink smaller than this (in cap heights) is a stray touch unless a dot was asked for.
const STRAY: f32 = 0.12;
const BUTTON_HEIGHT: f32 = 48.0;
/// Room for two lines of guidance or a message.
const NOTE_HEIGHT: f32 = 36.0;
const CELL: f32 = 56.0;
/// Confused pairs listed after an accuracy check.
const CONFUSIONS_SHOWN: usize = 6;
const DANGER: Color32 = Color32::from_rgb(0xC4, 0x2B, 0x1C);
const DANGER_TEXT_DARK: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x7A);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Write,
    /// Every symbol, the accuracy check, export, import and delete.
    Symbols,
}

enum Confirm {
    Delete,
    Import(Profile),
}

#[derive(Default)]
enum Check {
    #[default]
    None,
    /// "Checking…" has to be on the screen before the (slow) check starts.
    Asked {
        painted: bool,
    },
    Done {
        revision: u64,
        result: Accuracy,
    },
}

/// The training screen's state, from opening it to pressing Done.
#[derive(Default)]
pub struct Training {
    pub page: Page,
    /// The symbol chosen by hand; otherwise the first one still short of samples is asked for.
    chosen: Option<char>,
    /// A symbol being written again: its old samples go when the first new one is saved.
    replacing: Option<char>,
    skipped: BTreeSet<char>,
    capitals: bool,
    /// The ink in the box, relative to its top left corner.
    strokes: Vec<Vec<Pos2>>,
    writing: bool,
    /// The writing box as last drawn.
    pub(crate) box_rect: Option<Rect>,
    /// The symbols saved since the screen opened, newest last, for Redo last.
    saved: Vec<char>,
    pub(crate) message: Option<(String, bool)>,
    confirm: Option<Confirm>,
    check: Check,
}

/// The symbols in the order they are asked for.
pub(crate) fn order(capitals: bool) -> impl Iterator<Item = char> {
    DIGITS.chars().chain(SIGNS.chars()).chain(LOWERCASE.chars()).chain(UPPERCASE.chars().filter(move |_| capitals))
}

/// What to call a symbol in a prompt.
pub(crate) fn name(symbol: char) -> String {
    let fixed = match symbol {
        '+' => "the plus sign",
        '-' => "the minus sign",
        '×' => "the times sign",
        '÷' => "the divide sign",
        '=' => "the equals sign",
        '(' => "an open bracket",
        ')' => "a close bracket",
        '.' => "a decimal point",
        ',' => "a comma",
        '<' => "the less than sign",
        '>' => "the greater than sign",
        '?' => "a question mark",
        '%' => "the per cent sign",
        'x' => "the letter x (not times)",
        c if c.is_ascii_digit() => return format!("the number {c}"),
        c if c.is_lowercase() => return format!("a small {c}"),
        c if c.is_uppercase() => return format!("a capital {c}"),
        c => return format!("the symbol {c}"),
    };
    fixed.to_string()
}

impl Training {
    pub(crate) fn new(profile: &Profile) -> Training {
        Training { capitals: UPPERCASE.chars().any(|c| !profile.samples(c).is_empty()), ..Training::default() }
    }

    /// The symbol being asked for; `None` when every one has been written or skipped.
    pub(crate) fn current(&self, profile: &Profile) -> Option<char> {
        self.chosen.or_else(|| order(self.capitals).find(|&c| profile.samples(c).len() < SAMPLES_WANTED && !self.skipped.contains(&c)))
    }

    /// Samples written so far for `symbol`, counting a retrain from nothing.
    fn written(&self, profile: &Profile, symbol: char) -> usize {
        if self.replacing == Some(symbol) { 0 } else { profile.samples(symbol).len() }
    }

    /// Write `symbol` again from nothing, however many samples it has.
    pub(crate) fn retrain(&mut self, profile: &Profile, symbol: char) {
        self.choose(profile, symbol);
        self.replacing = Some(symbol);
    }

    /// Ask for `symbol` next; one that already has its samples is written afresh.
    pub(crate) fn choose(&mut self, profile: &Profile, symbol: char) {
        self.chosen = Some(symbol);
        self.replacing = (profile.samples(symbol).len() >= SAMPLES_WANTED).then_some(symbol);
        self.skipped.remove(&symbol);
        self.strokes.clear();
        self.message = None;
        self.page = Page::Write;
    }

    pub(crate) fn ask_to_import(&mut self, profile: Profile) {
        self.confirm = Some(Confirm::Import(profile));
    }

    /// The profile was imported over or deleted: nothing remembered about the old one applies.
    pub(crate) fn profile_replaced(&mut self, profile: &Profile) {
        *self = Training { page: self.page, ..Training::new(profile) };
    }
}

fn guide(size: egui::Vec2) -> Guide {
    Guide { baseline: size.y * BASELINE, cap_height: size.y * (BASELINE - CAP_LINE) }
}

#[derive(Clone, Copy)]
enum Look {
    Main,
    Quiet,
    Danger,
    Chosen,
}

fn button(ui: &mut Ui, label: &str, look: Look, enabled: bool, width: f32) -> egui::Response {
    let t = Tokens::get(ui.ctx());
    let (fill, text) = match look {
        Look::Main => (t.accent, t.accent_text),
        Look::Quiet => (t.card, t.text),
        Look::Danger => (DANGER, Color32::WHITE),
        Look::Chosen => (t.selected, t.text),
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).color(text).font(theme::bold(15.0)))
            .fill(fill)
            .stroke(Stroke::new(1.0, t.card_border))
            .corner_radius(radius::CONTROL)
            .min_size(vec2(width, BUTTON_HEIGHT)),
    )
}

fn error_colour(t: &Tokens) -> Color32 {
    if t.dark { DANGER_TEXT_DARK } else { DANGER }
}

/// Draw the training screen over the whole window, when it is open. Returns whether it did, so
/// that nothing underneath is drawn or sees the pointer and keys.
pub fn show(app: &mut SlideApp, ui: &mut Ui) -> bool {
    // A dialog that has to be answered (unsaved changes on quitting) takes the window back.
    if app.maths.dialog.is_some() {
        app.maths.training = None;
    }
    if app.maths.training.is_none() {
        return false;
    }
    app.poll_handwriting_import();
    app.keep_handwriting();
    let ctx = ui.ctx().clone();
    let t = Tokens::get(&ctx);
    // Escape reaches us as the window's Cancel when upstream's input pass has taken the key.
    let escape = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        || craft::ui::runtime::keys::with_window_intents(&ctx, false, |intents| intents.take(craft::ui::runtime::keys::Intent::Cancel));
    if escape
        && let Some(training) = app.maths.training.as_mut()
        && training.confirm.take().is_none()
    {
        app.maths.training = None;
        ctx.request_repaint();
        return true;
    }
    egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        let full = ui.max_rect();
        let compact = crate::maths::app::is_compact(full.width());
        let area = full.shrink(if compact { 12.0 } else { 20.0 });
        let Some(mut training) = app.maths.training.take() else { return };
        let mut open = true;
        let header = Rect::from_min_size(area.min, vec2(area.width(), BUTTON_HEIGHT));
        ui.scope_builder(UiBuilder::new().max_rect(header).layout(Layout::left_to_right(Align::Center)), |ui| {
            if !compact {
                ui.label(RichText::new("My handwriting").font(theme::bold(22.0)).color(t.text));
                ui.add_space(16.0);
            }
            for (page, label) in [(Page::Write, "Write"), (Page::Symbols, "My symbols")] {
                let look = if training.page == page { Look::Chosen } else { Look::Quiet };
                if button(ui, label, look, true, 88.0).clicked() {
                    training.page = page;
                    training.strokes.clear();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Done", Look::Main, true, 80.0).clicked() {
                    open = false;
                }
            });
        });
        let body = Rect::from_min_max(pos2(area.min.x, header.max.y + 10.0), area.max);
        let mut after = After::Nothing;
        ui.scope_builder(UiBuilder::new().max_rect(body).layout(Layout::top_down(Align::Min)), |ui| {
            if training.confirm.is_some() {
                after = confirm(ui, &mut training, app.maths.handwriting.profile());
            } else if app.maths.handwriting.is_locked() {
                ui.label(RichText::new(locked_message()).color(t.text).size(16.0));
                ui.add_space(12.0);
                if button(ui, "Delete profile", Look::Danger, true, 140.0).clicked() {
                    training.confirm = Some(Confirm::Delete);
                }
            } else {
                if let Some(e) = app.maths.handwriting.save_error() {
                    ui.label(RichText::new(format!("Not saved: {e}. Export your handwriting to keep a copy.")).color(error_colour(&t)));
                }
                match training.page {
                    Page::Write => write_page(ui, app, &mut training, compact),
                    Page::Symbols => after = symbols_page(ui, app, &mut training),
                }
            }
        });
        if open {
            app.maths.training = Some(training);
        }
        match after {
            After::Nothing => {}
            After::Export => {
                if let Err(e) = app.export_handwriting() {
                    app.handwriting_says(e, true);
                }
            }
            After::PickImport => {
                if let Err(e) = app.pick_handwriting_import() {
                    app.handwriting_says(e, true);
                }
            }
            After::Import(profile) => app.import_handwriting(profile),
            After::Delete => app.delete_handwriting(),
        }
    });
    app.keep_handwriting();
    true
}

/// Work that needs the training state back inside the app.
enum After {
    Nothing,
    Export,
    PickImport,
    Import(Profile),
    Delete,
}

fn confirm(ui: &mut Ui, training: &mut Training, profile: &Profile) -> After {
    let t = Tokens::get(ui.ctx());
    let (symbols, samples) = counts(profile);
    let (title, detail, yes) = match &training.confirm {
        Some(Confirm::Import(new)) => {
            let (s, n) = counts(new);
            (
                "Replace your handwriting?",
                format!("The file holds {n} samples of {s} symbols. It replaces the {samples} samples of {symbols} symbols here."),
                "Replace",
            )
        }
        _ => (
            "Delete your handwriting?",
            format!("This removes {samples} samples of {symbols} symbols from this computer. It cannot be undone."),
            "Delete",
        ),
    };
    ui.add_space(24.0);
    ui.label(RichText::new(title).font(theme::bold(22.0)).color(t.text));
    ui.add_space(8.0);
    ui.label(RichText::new(detail).color(t.text).size(16.0));
    ui.add_space(20.0);
    let mut after = After::Nothing;
    ui.horizontal(|ui| {
        if button(ui, "Cancel", Look::Quiet, true, 110.0).clicked() {
            training.confirm = None;
        }
        if button(ui, yes, Look::Danger, training.confirm.is_some(), 110.0).clicked() {
            after = match training.confirm.take() {
                Some(Confirm::Import(new)) => After::Import(new),
                Some(Confirm::Delete) => After::Delete,
                None => After::Nothing,
            };
        }
    });
    after
}

/// What was asked of the writing page's buttons this frame.
#[derive(Default)]
struct Pressed {
    next: bool,
    clear: bool,
    redo: bool,
    skip: bool,
}

/// How the buttons under (or beside) the writing box are arranged.
#[derive(Clone, Copy, PartialEq)]
enum Buttons {
    /// One row, with Next at the far end.
    Row,
    /// Two rows: a narrow screen.
    Narrow,
    /// Two rows of two: the column beside the box on a short, wide screen.
    Column,
}

impl Buttons {
    fn height(self, gap: f32) -> f32 {
        let rows = match self {
            Buttons::Row => 1.0,
            Buttons::Narrow | Buttons::Column => 2.0,
        };
        rows * (BUTTON_HEIGHT + gap) + 8.0
    }
}

fn write_page(ui: &mut Ui, app: &mut SlideApp, training: &mut Training, compact: bool) {
    let profile = app.maths.handwriting.profile();
    let wanted = order(training.capitals).count();
    let done = order(training.capitals).filter(|&c| profile.samples(c).len() >= SAMPLES_WANTED).count();
    let Some(symbol) = training.current(profile) else {
        finished(ui, training, done, wanted, !app.maths.handwriting.is_unsaved());
        return;
    };
    let ask = Ask { symbol, have: training.written(profile, symbol), done, wanted };
    let can_redo = !training.saved.is_empty() || ask.have > 0;
    // A board held sideways is short: the words go beside the box, so that the box can be tall.
    let area = ui.available_rect_before_wrap();
    let beside = !compact && area.height() < SHORT && area.width() >= BESIDE_WIDTH;
    let (pressed, size) = if beside {
        let column = Rect::from_min_size(area.min, vec2(COLUMN, area.height()));
        let room = Rect::from_min_max(pos2(column.max.x + 16.0, area.min.y), area.max);
        let height = room.height().min(BOX_MAX);
        let pad = Rect::from_center_size(room.center(), vec2(room.width().min(height * 1.8), height));
        writing_box(ui, training, pad);
        let under = Buttons::Column.height(ui.spacing().item_spacing.y);
        let words = Rect::from_min_max(column.min, pos2(column.max.x, column.max.y - under));
        ui.scope_builder(UiBuilder::new().max_rect(words).layout(Layout::top_down(Align::Min)), |ui| {
            ui.set_clip_rect(words.intersect(ui.clip_rect()));
            prompt(ui, training, &ask, true);
        });
        let foot = Rect::from_min_max(pos2(column.min.x, words.max.y + 8.0), column.max);
        let pressed = ui.scope_builder(UiBuilder::new().max_rect(foot).layout(Layout::top_down(Align::Min)), |ui| {
            buttons(ui, training, Buttons::Column, can_redo)
        });
        (pressed.inner, pad.size())
    } else {
        prompt(ui, training, &ask, compact);
        let arrangement = if compact { Buttons::Narrow } else { Buttons::Row };
        let height = (ui.available_height() - arrangement.height(ui.spacing().item_spacing.y)).clamp(120.0, BOX_MAX);
        let width = ui.available_width().min(height * 1.8);
        let (slot, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let pad = Rect::from_center_size(slot.center(), vec2(width, height));
        writing_box(ui, training, pad);
        ui.add_space(8.0);
        (buttons(ui, training, arrangement, can_redo), pad.size())
    };
    let Pressed { next, clear, redo, skip } = pressed;
    if clear {
        training.strokes.clear();
        training.writing = false;
        training.message = None;
    }
    if redo {
        redo_last(app, training, symbol);
    }
    if skip {
        training.skipped.insert(symbol);
        training.chosen = None;
        training.replacing = None;
        training.strokes.clear();
        training.message = None;
    }
    if next {
        save_sample(app, training, symbol, guide(size));
    }
    if clear || redo || skip || next {
        ui.ctx().request_repaint();
    }
}

/// The symbol being asked for, and how far training has got.
struct Ask {
    symbol: char,
    have: usize,
    done: usize,
    wanted: usize,
}

/// What to write, progress, and guidance or the latest message.
fn prompt(ui: &mut Ui, training: &Training, ask: &Ask, small: bool) {
    let t = Tokens::get(ui.ctx());
    let &Ask { symbol, have, done, wanted } = ask;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
        ui.painter().rect_filled(r, radius::CARD, t.card);
        ui.painter().text(r.center(), Align2::CENTER_CENTER, symbol, theme::bold(48.0), t.text);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            let words = RichText::new(format!("Write {}", name(symbol))).font(theme::bold(if small { 17.0 } else { 22.0 })).color(t.text);
            ui.add(egui::Label::new(words).wrap());
            let sample = (have + 1).min(SAMPLES_WANTED);
            ui.label(RichText::new(format!("Sample {sample} of {SAMPLES_WANTED}")).color(t.text_dim).size(15.0));
            ui.horizontal(|ui| {
                for i in 0..SAMPLES_WANTED {
                    let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    if i < have {
                        ui.painter().circle_filled(dot.center(), 6.0, t.accent);
                    } else {
                        ui.painter().circle_stroke(dot.center(), 5.0, Stroke::new(1.5, t.text_faint));
                    }
                }
            });
        });
    });
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{done} of {wanted} symbols done")).color(t.text_dim));
    ui.add(egui::ProgressBar::new(done as f32 / wanted.max(1) as f32).desired_height(6.0));
    let (text, colour) = match &training.message {
        Some((m, true)) => (m.as_str(), error_colour(&t)),
        Some((m, false)) => (m.as_str(), t.text_dim),
        None => ("Write it as you would on the board, sitting on the solid line.", t.text_dim),
    };
    // Always the same height, however the words wrap: the box below must not move or change size
    // when a message gives way to the hint, which happens as the finger goes down.
    let (note, _) = ui.allocate_exact_size(vec2(ui.available_width(), NOTE_HEIGHT), Sense::hover());
    // A child that takes no room of its own: only the fixed slot above counts.
    let mut slot = ui.new_child(UiBuilder::new().max_rect(note).layout(Layout::top_down(Align::Min)));
    slot.set_clip_rect(note.intersect(ui.clip_rect()));
    slot.add(egui::Label::new(RichText::new(text).color(colour)).wrap());
}

fn buttons(ui: &mut Ui, training: &Training, arrangement: Buttons, can_redo: bool) -> Pressed {
    let inked = !training.strokes.is_empty();
    let mut p = Pressed { next: inked && ui.input(|i| i.key_pressed(egui::Key::Enter)), ..Pressed::default() };
    let gap = ui.spacing().item_spacing.x;
    match arrangement {
        Buttons::Row => {
            ui.horizontal(|ui| {
                p.clear = button(ui, "Clear", Look::Quiet, inked, 100.0).clicked();
                p.redo = button(ui, "Redo last", Look::Quiet, can_redo, 120.0).clicked();
                p.skip = button(ui, "Skip symbol", Look::Quiet, true, 130.0).clicked();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    p.next |= button(ui, "Next", Look::Main, inked, 180.0).clicked();
                });
            });
        }
        Buttons::Narrow => {
            let third = (ui.available_width() - 2.0 * gap) / 3.0 - 2.0;
            ui.horizontal(|ui| {
                p.clear = button(ui, "Clear", Look::Quiet, inked, third).clicked();
                p.redo = button(ui, "Redo last", Look::Quiet, can_redo, third).clicked();
                p.skip = button(ui, "Skip symbol", Look::Quiet, true, third).clicked();
            });
            // In a row of its own, so the label sits in the middle of the button.
            ui.horizontal(|ui| p.next |= button(ui, "Next", Look::Main, inked, ui.available_width()).clicked());
        }
        Buttons::Column => {
            let half = (ui.available_width() - gap) / 2.0 - 2.0;
            ui.horizontal(|ui| {
                p.clear = button(ui, "Clear", Look::Quiet, inked, half).clicked();
                p.redo = button(ui, "Redo last", Look::Quiet, can_redo, half).clicked();
            });
            ui.horizontal(|ui| {
                p.skip = button(ui, "Skip symbol", Look::Quiet, true, half).clicked();
                p.next |= button(ui, "Next", Look::Main, inked, half).clicked();
            });
        }
    }
    p
}

fn save_sample(app: &mut SlideApp, training: &mut Training, symbol: char, guide: Guide) {
    if training.strokes.is_empty() {
        return;
    }
    let ink = Rect::from_points(&training.strokes.concat());
    if !".,".contains(symbol) && ink.width().max(ink.height()) < guide.cap_height * STRAY {
        training.strokes.clear();
        training.message = Some((format!("That was only a touch. Write {} again.", name(symbol)), true));
        return;
    }
    let hw = &mut app.maths.handwriting;
    let added = if training.replacing == Some(symbol) {
        hw.retrain(symbol, &training.strokes, guide)
    } else {
        hw.add_sample(symbol, &training.strokes, guide)
    };
    training.strokes.clear();
    training.writing = false;
    if !added {
        training.message = Some(("That could not be used (more than 8 strokes?). Write it again.".into(), true));
        return;
    }
    training.replacing = None;
    training.saved.push(symbol);
    training.message = None;
    if hw.profile().samples(symbol).len() >= SAMPLES_WANTED {
        training.chosen = None;
        training.message = Some((format!("Saved {symbol}."), false));
    }
    app.keep_handwriting();
}

/// Take back the newest sample and ask for it again.
fn redo_last(app: &mut SlideApp, training: &mut Training, current: char) {
    let symbol = training.saved.pop().unwrap_or(current);
    if app.maths.handwriting.remove_last_sample(symbol) {
        training.chosen = Some(symbol);
        training.replacing = None;
        training.strokes.clear();
        training.message = Some((format!("Took back the last {symbol}."), false));
        app.keep_handwriting();
    }
}

/// The box with its guide lines, and the pen in it. The guides never move with the ink: how high
/// a symbol sits is part of what is learnt.
fn writing_box(ui: &mut Ui, training: &mut Training, pad: Rect) {
    let t = Tokens::get(ui.ctx());
    if training.box_rect.is_some_and(|old| (old.size() - pad.size()).length() > 0.5) {
        // The window changed shape: the ink was measured against other guides.
        training.strokes.clear();
        training.writing = false;
    }
    training.box_rect = Some(pad);
    // Claims the pointer, so nothing behind scrolls or drags under a finger writing here.
    let response = ui.interact(pad, ui.scope_id().with("handwriting_box"), Sense::click_and_drag());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Writing box"));
    let local = |p: Pos2| (p.clamp(pad.min, pad.max) - pad.min).to_pos2();
    for event in ui.input(|i| i.events.clone()) {
        match event {
            Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, .. } if pad.contains(pos) => {
                training.writing = true;
                training.strokes.push(vec![local(pos)]);
                training.message = None;
            }
            Event::PointerMoved(pos) if training.writing => {
                if let Some(stroke) = training.strokes.last_mut() {
                    let p = local(pos);
                    if stroke.last() != Some(&p) {
                        stroke.push(p);
                    }
                }
            }
            Event::PointerButton { button: PointerButton::Primary, pressed: false, .. } | Event::PointerGone => training.writing = false,
            _ => {}
        }
    }
    let p = ui.painter_at(pad);
    p.rect_filled(pad, radius::CARD, t.card);
    p.rect_stroke(pad, radius::CARD, Stroke::new(1.0, t.card_border), egui::StrokeKind::Inside);
    let g = guide(pad.size());
    let base = pad.min.y + g.baseline;
    let line = |y: f32| [pos2(pad.min.x + 16.0, y), pos2(pad.max.x - 16.0, y)];
    for y in [base - g.cap_height, base - g.cap_height * 0.62] {
        p.extend(Shape::dashed_line(&line(y), Stroke::new(1.0, t.text_faint), 8.0, 8.0));
    }
    p.line_segment(line(base), Stroke::new(2.0, t.accent));
    let width = (g.cap_height * 0.045).clamp(3.0, 9.0);
    for stroke in &training.strokes {
        let points: Vec<Pos2> = stroke.iter().map(|q| pad.min + q.to_vec2()).collect();
        for end in [points.first(), points.last()].into_iter().flatten() {
            p.circle_filled(*end, width * 0.5, t.text);
        }
        p.add(Shape::line(points, Stroke::new(width, t.text)));
    }
}

fn finished(ui: &mut Ui, training: &mut Training, done: usize, wanted: usize, saved: bool) {
    let t = Tokens::get(ui.ctx());
    ui.add_space(24.0);
    ui.label(RichText::new("That is every symbol").font(theme::bold(22.0)).color(t.text));
    let kept = if saved { " Everything is saved." } else { "" };
    ui.label(RichText::new(format!("{done} of {wanted} symbols have {SAMPLES_WANTED} samples.{kept}")).color(t.text).size(16.0));
    ui.add_space(16.0);
    if button(ui, "See how well it reads", Look::Main, true, 220.0).clicked() {
        training.page = Page::Symbols;
        training.check = Check::Asked { painted: false };
    }
    if !training.skipped.is_empty() && button(ui, "Go back to skipped symbols", Look::Quiet, true, 220.0).clicked() {
        training.skipped.clear();
    }
    if !training.capitals && button(ui, "Add capital letters (optional)", Look::Quiet, true, 220.0).clicked() {
        training.capitals = true;
    }
}

fn symbols_page(ui: &mut Ui, app: &mut SlideApp, training: &mut Training) -> After {
    let t = Tokens::get(ui.ctx());
    let mut after = After::Nothing;
    let revision = app.maths.handwriting.revision();
    if let Check::Asked { painted: true } = training.check {
        training.check = Check::Done { revision, result: leave_one_out(app.maths.handwriting.profile(), CONFUSIONS_SHOWN) };
    }
    let mut chosen = None;
    let mut afresh = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let profile = app.maths.handwriting.profile();
        if let Some((m, error)) = &training.message {
            ui.label(RichText::new(m).color(if *error { error_colour(&t) } else { t.text }).size(15.0));
        }
        ui.label(RichText::new("How well it reads").font(theme::bold(18.0)).color(t.text));
        match &mut training.check {
            Check::Asked { painted } => {
                *painted = true;
                ui.label(RichText::new("Checking…").color(t.text).size(16.0));
                ui.ctx().request_repaint();
            }
            Check::Done { revision: at, result } if *at == revision => {
                match result.fraction() {
                    None => {
                        ui.label(RichText::new("Write at least two samples of a symbol first.").color(t.text));
                    }
                    Some(f) => {
                        let percent = (f * 100.0).floor();
                        ui.label(RichText::new(format!("Estimated accuracy: about {percent:.0}%")).font(theme::bold(16.0)).color(t.text));
                        ui.label(RichText::new("An estimate from your own samples; writing on a slide may do worse.").color(t.text_dim));
                    }
                }
                for c in &result.confusions {
                    ui.horizontal_wrapped(|ui| {
                        let of = profile.samples(c.written).len();
                        ui.label(
                            RichText::new(format!("Your {} is sometimes read as {} ({} of {of})", c.written, c.read_as, c.count))
                                .color(t.text)
                                .size(15.0),
                        );
                        if button(ui, &format!("Retrain {}", c.written), Look::Quiet, true, 110.0).clicked() {
                            afresh = Some(c.written);
                        }
                    });
                }
            }
            _ => {
                if button(ui, "Check accuracy", Look::Main, !profile.is_empty(), 180.0).clicked() {
                    training.check = Check::Asked { painted: false };
                    ui.ctx().request_repaint();
                }
            }
        }
        ui.add_space(12.0);
        ui.label(RichText::new("Your symbols").font(theme::bold(18.0)).color(t.text));
        ui.label(RichText::new("Tap one to write it, or to write it again.").color(t.text_dim));
        ui.horizontal_wrapped(|ui| {
            for symbol in order(true) {
                let n = profile.samples(symbol).len();
                let (r, resp) = ui.allocate_exact_size(vec2(CELL, CELL), Sense::click());
                let fill = if resp.hovered() { t.hover } else { t.card };
                ui.painter().rect_filled(r, radius::CONTROL, fill);
                let border = if n >= SAMPLES_WANTED { t.accent } else { t.card_border };
                ui.painter().rect_stroke(r, radius::CONTROL, Stroke::new(1.5, border), egui::StrokeKind::Inside);
                ui.painter().text(r.center() - vec2(0.0, 8.0), Align2::CENTER_CENTER, symbol, theme::bold(22.0), t.text);
                let count = format!("{n}/{SAMPLES_WANTED}");
                ui.painter().text(r.center() + vec2(0.0, 17.0), Align2::CENTER_CENTER, &count, theme::font(11.0), t.text_dim);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Symbol {symbol}, {n} samples")));
                if resp.clicked() {
                    chosen = Some(symbol);
                }
            }
        });
        ui.add_space(12.0);
        ui.label(RichText::new("Use it on another computer").font(theme::bold(18.0)).color(t.text));
        ui.label(RichText::new("Export a file here and import it there: the Mac app and the web app read the same file.").color(t.text_dim));
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Export…", Look::Quiet, !profile.is_empty(), 110.0).clicked() {
                after = After::Export;
            }
            if button(ui, "Import…", Look::Quiet, true, 110.0).clicked() {
                after = After::PickImport;
            }
            if button(ui, "Delete profile…", Look::Danger, !profile.is_empty(), 150.0).clicked() {
                training.confirm = Some(Confirm::Delete);
                ui.ctx().request_repaint();
            }
        });
    });
    if let Some(symbol) = afresh.or(chosen) {
        if UPPERCASE.contains(symbol) {
            training.capitals = true;
        }
        let profile = app.maths.handwriting.profile();
        if afresh.is_some() {
            training.retrain(profile, symbol);
        } else {
            training.choose(profile, symbol);
        }
        ui.ctx().request_repaint();
    }
    after
}
