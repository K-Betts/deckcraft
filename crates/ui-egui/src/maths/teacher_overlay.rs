//! Teacher Mode: ephemeral annotation tools drawn over a running slide show (pen, highlighter,
//! shapes, eraser, revealer and countdown timers). Nothing here is ever written
//! to the presentation; it lives and dies with the [`crate::show::Show`] that owns it.

use egui::{Align2, Color32, CornerRadius, Id, LayerId, Margin, Order, Painter, Pos2, Rect, Response, Sense, Shape, Ui, pos2, vec2};

mod ink_store;
mod tidy;
pub use tidy::{TextMark, TidyReady};

/// How far from the eraser centre ink is rubbed out.
pub const ERASER_RADIUS: f32 = 20.0;
/// Fingers down at once that count as a flat hand: a palm wipe, whatever tool is selected.
pub const PALM_TOUCHES: usize = 4;
/// How far from the middle of the hand ink is rubbed out.
pub const PALM_RADIUS: f32 = 70.0;
pub const HIGHLIGHT_WIDTH: f32 = 20.0;
/// The slide height (points) at which pen widths and the eraser are the sizes above: a laptop
/// screen. On other screens they grow and shrink with the slide, so ink looks the same on a
/// laptop and on a big board whatever its pixel density.
pub const INK_REFERENCE_HEIGHT: f32 = 810.0;
/// The quick setting every new timer starts on.
const TIMER_DEFAULT_SECS: f64 = 300.0;
const TIMER_MAX_SECS: f64 = 23.0 * 3600.0 + 59.0 * 60.0 + 59.0;
/// One-tap durations offered while setting a timer, in minutes.
const TIMER_QUICK_MINS: [u32; 4] = [1, 2, 5, 10];
const REVEAL_GRAB: f32 = 24.0;
const PALETTE_MARGIN: f32 = 16.0;
/// The toolbar tucks itself away this long after the last time it was used, so the board has
/// the whole screen. Double-tapping its grip keeps it out.
pub const AUTO_HIDE_SECS: f64 = 4.0;
/// After a maths tool is picked the bar is gone within this long, whatever the pointer does.
pub const TOOL_PICK_HIDE_SECS: f64 = 2.0;
/// A timer's digits can be scaled between these multiples of the standard size.
pub const TIMER_SCALE_MIN: f32 = 0.25;
pub const TIMER_SCALE_MAX: f32 = 1.6;
const TIMER_SCALE_STEP: f32 = 1.2;
/// The smallest a control may be: a fingertip on a board or a tablet, not a mouse pointer.
pub const TOUCH_TARGET: f32 = 44.0;

/// The presenting surfaces (palette, timer) use the design system's ink, a little see-through, so
/// they sit on any slide; selected controls use the accent, danger and success are the status colours.
const INK: Color32 = Color32::from_rgba_premultiplied(18, 20, 25, 235);
const INK_LIGHT: Color32 = Color32::from_rgba_premultiplied(48, 51, 62, 240);
/// A button face lifted off the ink.
const RAISED: Color32 = Color32::from_rgb(47, 51, 62);
const RAISED_HOVER: Color32 = Color32::from_rgb(64, 69, 84);
const ACCENT: Color32 = Color32::from_rgb(0x2B, 0x59, 0xFF);
const DANGER: Color32 = Color32::from_rgb(0xE5, 0x48, 0x4D);
const DANGER_HOVER: Color32 = Color32::from_rgb(0xF2, 0x6B, 0x6F);
/// Darker than the mockup's green so white text on it stays above 4.5:1.
const SUCCESS: Color32 = Color32::from_rgb(0x11, 0x87, 0x5A);
const SURFACE_RADIUS: u8 = 28;

pub const PEN_COLOURS: [(&str, Color32); 5] = [
    ("Red", Color32::from_rgb(230, 40, 40)),
    ("Blue", Color32::from_rgb(30, 100, 230)),
    ("Green", Color32::from_rgb(30, 170, 70)),
    ("Black", Color32::BLACK),
    ("White", Color32::WHITE),
];
/// A standard slide is this many points tall (7.5 inches, PowerPoint's own unit).
pub const SLIDE_HEIGHT_PT: f32 = 540.0;
/// One point on the slide, in the points of [`INK_REFERENCE_HEIGHT`] that ink sizes are given in.
const SLIDE_PT: f32 = INK_REFERENCE_HEIGHT / SLIDE_HEIGHT_PT;
/// Pen widths in slide points (1, 1.75 and 3 points on a 540-point slide), so a line is the same
/// share of the slide on a laptop and a 100-inch board. Medium is about 4 mm on such a board.
pub const WIDTHS: [(&str, f32); 3] = [("Thin", 1.0 * SLIDE_PT), ("Medium", 1.75 * SLIDE_PT), ("Thick", 3.0 * SLIDE_PT)];
/// Pens that pupils with red-green colour blindness can still tell apart, from the Okabe–Ito
/// palette (vermilion, blue, bluish green), in the same order as [`PEN_COLOURS`].
pub const SAFE_PEN_COLOURS: [(&str, Color32); 5] = [
    ("Vermilion", Color32::from_rgb(0xD5, 0x5E, 0x00)),
    ("Blue", Color32::from_rgb(0x00, 0x72, 0xB2)),
    ("Bluish green", Color32::from_rgb(0x00, 0x9E, 0x73)),
    ("Black", Color32::BLACK),
    ("White", Color32::WHITE),
];
pub const HIGHLIGHT_COLOURS: [(&str, [u8; 3]); 3] = [("Yellow", [255, 235, 0]), ("Cyan", [0, 220, 255]), ("Pink", [255, 80, 200])];
/// Highlighters from the Okabe–Ito palette, in the same order as [`HIGHLIGHT_COLOURS`].
pub const SAFE_HIGHLIGHT_COLOURS: [(&str, [u8; 3]); 3] =
    [("Yellow", [0xF0, 0xE4, 0x42]), ("Sky blue", [0x56, 0xB4, 0xE9]), ("Reddish purple", [0xCC, 0x79, 0xA7])];
pub const HIGHLIGHT_ALPHA: u8 = 60;

/// The pen colours on offer: colour-blind safe ones when `safe`.
pub fn pen_colours(safe: bool) -> [(&'static str, Color32); 5] {
    if safe { SAFE_PEN_COLOURS } else { PEN_COLOURS }
}

/// The highlighter colours on offer: colour-blind safe ones when `safe`.
pub fn highlight_colours(safe: bool) -> [(&'static str, [u8; 3]); 3] {
    if safe { SAFE_HIGHLIGHT_COLOURS } else { HIGHLIGHT_COLOURS }
}

pub fn highlight_colour([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, HIGHLIGHT_ALPHA)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pointer,
    Pen,
    Highlighter,
    Shape,
    Eraser,
    Revealer,
}

/// What the eraser takes away.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EraseMode {
    /// Only the ink under the eraser; the rest of the stroke stays.
    Pixel,
    /// Any stroke or shape the eraser touches, whole.
    Stroke,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeKind {
    Rect,
    Ellipse,
    Line,
    Arrow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// The blank page the teacher can switch to, away from the slides.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Board {
    White,
    Black,
    /// White with a grid of squares.
    Squared,
}

/// What the palette asks the show to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Prev,
    Next,
    Exit,
    /// Open the handwriting training screen; the show waits behind it.
    TrainHandwriting,
    /// "Tidy writing" was pressed: it needs the handwriting profile, which the show holds.
    TidyWriting,
    /// The colour-blind-safe colours switch was pressed: turn the setting on or off.
    ColourSafe(bool),
}

/// A freehand stroke in screen points. `seq` orders marks so undo removes the newest one.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub points: Vec<Pos2>,
    pub colour: Color32,
    pub width: f32,
    pub is_highlight: bool,
    /// Part of a tidied or drawn shape, so never read as handwriting.
    from_shape: bool,
    seq: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DrawnShape {
    pub kind: ShapeKind,
    pub from: Pos2,
    pub to: Pos2,
    pub colour: Color32,
    pub width: f32,
    seq: u64,
}

/// A shade anchored to one screen edge. `cover` is the fraction of the screen it hides (0 to 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Revealer {
    pub from: Edge,
    pub cover: f32,
}

impl Revealer {
    pub fn shade(&self, full: Rect) -> Rect {
        let c = self.cover.clamp(0.0, 1.0);
        match self.from {
            Edge::Top => Rect::from_min_max(full.min, pos2(full.max.x, full.min.y + full.height() * c)),
            Edge::Bottom => Rect::from_min_max(pos2(full.min.x, full.max.y - full.height() * c), full.max),
            Edge::Left => Rect::from_min_max(full.min, pos2(full.min.x + full.width() * c, full.max.y)),
            Edge::Right => Rect::from_min_max(pos2(full.max.x - full.width() * c, full.min.y), full.max),
        }
    }

    /// The draggable edge of the shade, as a segment.
    pub fn edge_line(&self, full: Rect) -> [Pos2; 2] {
        let s = self.shade(full);
        match self.from {
            Edge::Top => [pos2(s.min.x, s.max.y), s.max],
            Edge::Bottom => [s.min, pos2(s.max.x, s.min.y)],
            Edge::Left => [pos2(s.max.x, s.min.y), s.max],
            Edge::Right => [s.min, pos2(s.min.x, s.max.y)],
        }
    }

    /// Move the edge to the pointer.
    pub fn drag_to(&mut self, full: Rect, p: Pos2) {
        let c = match self.from {
            Edge::Top => (p.y - full.min.y) / full.height().max(1.0),
            Edge::Bottom => (full.max.y - p.y) / full.height().max(1.0),
            Edge::Left => (p.x - full.min.x) / full.width().max(1.0),
            Edge::Right => (full.max.x - p.x) / full.width().max(1.0),
        };
        self.cover = c.clamp(0.0, 1.0);
    }

    pub fn near_edge(&self, full: Rect, p: Pos2) -> bool {
        let [a, b] = self.edge_line(full);
        dist_to_segment(p, a, b) <= REVEAL_GRAB
    }
}

/// A countdown. `tick` reports reaching zero once.
#[derive(Clone, Debug, PartialEq)]
pub struct Timer {
    pub id: u64,
    pub duration: f64,
    pub remaining: f64,
    pub running: bool,
    pub expired: bool,
    /// Hours, minutes and seconds on the dials while the timer is being set; `None` once started.
    pub setup: Option<[u32; 3]>,
    /// The size of the running digits as a multiple of the standard size, set by the teacher.
    pub scale: f32,
}

impl Timer {
    pub fn new(id: u64, duration: f64) -> Self {
        let duration = duration.clamp(1.0, TIMER_MAX_SECS);
        Timer { id, duration, remaining: duration, running: false, expired: false, setup: None, scale: 1.0 }
    }

    /// Make the digits bigger (`factor` above 1) or smaller, within the limits.
    pub fn resize(&mut self, factor: f32) {
        self.scale = (self.scale * factor).clamp(TIMER_SCALE_MIN, TIMER_SCALE_MAX);
    }

    /// Open the dials on the current duration.
    pub fn begin_setup(&mut self) {
        self.running = false;
        self.setup = Some(split_hms(self.duration));
    }

    /// Take the dialled time and start counting down. Does nothing at 00:00:00.
    pub fn start_from_setup(&mut self) {
        let Some([h, m, s]) = self.setup else { return };
        let secs = f64::from(h * 3600 + m * 60 + s);
        if secs < 1.0 {
            return;
        }
        self.set_duration(secs);
        self.setup = None;
        self.running = true;
    }

    /// Advance by `dt` seconds. `on_zero` runs once, on the tick that reaches zero.
    pub fn tick(&mut self, dt: f64, on_zero: impl FnOnce()) {
        if !self.running || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.remaining -= dt;
        if self.remaining <= 0.0 {
            self.remaining = 0.0;
            self.running = false;
            self.expired = true;
            on_zero();
        }
    }

    pub fn toggle(&mut self) {
        if self.expired {
            self.reset();
        }
        self.running = !self.running;
    }

    pub fn reset(&mut self) {
        self.remaining = self.duration;
        self.running = false;
        self.expired = false;
    }

    pub fn set_duration(&mut self, secs: f64) {
        self.duration = secs.clamp(1.0, TIMER_MAX_SECS);
        self.reset();
    }

    /// `MM:SS`, or `H:MM:SS` from an hour up; rounds up so a fresh 5:00 timer reads 05:00 until a
    /// full second has passed.
    pub fn label(&self) -> String {
        let s = self.remaining.max(0.0).ceil() as u64;
        if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
    }
}

fn split_hms(secs: f64) -> [u32; 3] {
    let s = secs.clamp(0.0, TIMER_MAX_SECS) as u32;
    [s / 3600, s / 60 % 60, s % 60]
}

/// Step one field of the set-up time by `delta`, wrapping within its range (hours 0–23,
/// minutes and seconds 0–59) like the up and down arrows on a board timer.
pub fn nudge(set: &mut [u32; 3], field: usize, delta: i32) {
    let range = if field == 0 { 24 } else { 60 };
    if let Some(v) = set.get_mut(field) {
        *v = (*v as i32 + delta).rem_euclid(range) as u32;
    }
}

enum Draft {
    Stroke(Stroke),
    Shape(DrawnShape),
}

/// How long the pen must stay still before the stroke snaps, and how far it may wobble meanwhile.
pub const SNAP_DWELL_SECS: f64 = 0.5;
const SNAP_STILL_RADIUS: f32 = 3.0;

/// How far the pen may wobble and still count as held still. Finger jitter is physical, so this
/// grows on big boards but never shrinks.
pub fn still_radius(ink_scale: f32) -> f32 {
    SNAP_STILL_RADIUS * if ink_scale.is_finite() { ink_scale.max(1.0) } else { 1.0 }
}

/// Tracks a pen stroke held still: where the pen rested, since when, and the tidied shape if it snapped.
struct Dwell {
    anchor: Pos2,
    since: f64,
    tried: bool,
    snapped: Option<Draft>,
}

/// What was drawn on a slide that is not showing.
#[derive(Default, Clone)]
struct Parked {
    strokes: Vec<Stroke>,
    shapes: Vec<DrawnShape>,
    texts: Vec<TextMark>,
    revealer: Option<Revealer>,
}

pub struct TeacherOverlay {
    pub tool: Tool,
    pub strokes: Vec<Stroke>,
    pub shapes: Vec<DrawnShape>,
    /// Typed text made from handwriting by "Tidy writing".
    pub texts: Vec<TextMark>,
    pub pen_colour: Color32,
    pub pen_width: f32,
    /// Hold the pen still to straighten a line or tidy a shape (the Pen only).
    pub snap_shapes: bool,
    pub highlight_colour: Color32,
    pub shape_kind: ShapeKind,
    pub revealer: Option<Revealer>,
    /// The edge the next revealer is anchored to.
    pub reveal_from: Edge,
    pub erase_mode: EraseMode,
    pub timers: Vec<Timer>,
    /// Keep marks and the revealer when the slide changes (the Preferences setting).
    pub keep_on_advance: bool,
    /// The slide the live marks belong to, and the marks of the slides left behind.
    slide: Option<usize>,
    parked: std::collections::HashMap<usize, Parked>,
    /// The deck this overlay belongs to (its session id): ink is only written to that deck.
    deck: Option<u64>,
    /// Where the slide is on screen; stored ink is placed and sized by it.
    slide_rect: Option<Rect>,
    /// Ink read from the deck's slides, waiting for the slide's place on screen.
    pending: std::collections::HashMap<usize, ink_store::Stored>,
    /// The ink each slide had when it was read, to tell which slides were changed.
    loaded: std::collections::HashMap<usize, Parked>,
    next_id: u64,
    seq: u64,
    /// Where the middle of the hand was last frame while wiping, so a fast rub leaves no gaps.
    palm_last: Option<Pos2>,
    palm_now: Option<Pos2>,
    draft: Option<Draft>,
    dwell: Option<Dwell>,
    revealer_drag: bool,
    edge: Edge,
    along: f32,
    palette_drag: Option<Pos2>,
    /// Whether the tool palette is out; the tab on the left edge toggles it.
    pub palette_open: bool,
    /// Whether the pens offer colour-blind-safe colours (the Preferences setting); change it with
    /// [`TeacherOverlay::set_colour_safe`] so the chosen colours follow.
    colour_safe: bool,
    /// The colour-blind-safe switch in the colours was pressed: the show changes the setting.
    colour_safe_requested: Option<bool>,
    /// Whether the colours and sizes of the chosen tool are showing. They pop out when the tool is
    /// chosen and tuck away again once a choice is made.
    pub options_open: bool,
    /// "Train my handwriting" was pressed in the pen's choices this frame.
    train_requested: bool,
    /// "Tidy writing" was pressed in the pen's choices this frame.
    tidy_requested: bool,
    /// Whether "Tidy writing" can be used (set by the show every frame).
    pub tidy_ready: TidyReady,
    /// A short message and when it goes.
    notice: Option<(String, f64)>,
    /// The maths tools chooser and its transient canvas widgets.
    pub maths_tools_panel: crate::maths::maths_tools::MathsToolsPanel,
    /// The Maths subject pack is on: show its tool group (set every frame by `ui`).
    pub maths: bool,
    palette_rect: Option<Rect>,
    last_tick: Option<f64>,
    hit_rects: Vec<Rect>,
    /// Keep the toolbar out however long it is left alone (double-tap its grip).
    pub pinned: bool,
    /// Seconds of being left alone before the toolbar tucks away; 0 turns that off.
    pub auto_hide_secs: f64,
    /// When the toolbar was last used. `None` until it has been drawn once since it came out.
    last_used: Option<f64>,
    /// The latest time the bar may stay out: set when a maths tool is picked.
    hide_at: Option<f64>,
    /// Where the button of the chosen tool is, so its choices open beside it.
    active_tool_rect: Option<Rect>,
    maths_button_rect: Option<Rect>,
    options_rect: Option<Rect>,
    /// The size the next timer starts at: whatever the teacher last chose.
    timer_scale: f32,
    /// A blank board is showing in place of the slide, and which kind.
    pub whiteboard: Option<Board>,
    /// The kind the whiteboard button brings out.
    pub board_kind: Board,
    /// The marks that are not showing: the slide's while on the board, the board's while on the slide.
    board_marks: Parked,
    /// The choices beside the whiteboard button are out (they share `options_open`).
    board_choice: bool,
    whiteboard_button_rect: Option<Rect>,
    /// Ink sizes are multiplied by this: the slide's height over [`INK_REFERENCE_HEIGHT`].
    ink_scale: f32,
    /// How long the toolbar is as one column (points), measured when it was last drawn that way.
    palette_len: f32,
    /// The toolbar is laid out as a block of columns (a short, high-density screen): groups start
    /// a new row instead of drawing a divider.
    block_layout: bool,
    /// The press that put the maths tools chooser away; it does nothing else until it lifts.
    swallow_press: bool,
}

impl Default for TeacherOverlay {
    fn default() -> Self {
        TeacherOverlay {
            tool: Tool::Pointer,
            strokes: vec![],
            shapes: vec![],
            texts: vec![],
            pen_colour: PEN_COLOURS[0].1,
            pen_width: WIDTHS[1].1,
            snap_shapes: true,
            highlight_colour: highlight_colour(HIGHLIGHT_COLOURS[0].1),
            shape_kind: ShapeKind::Rect,
            revealer: None,
            reveal_from: Edge::Bottom,
            erase_mode: EraseMode::Pixel,
            timers: vec![],
            keep_on_advance: false,
            slide: None,
            parked: Default::default(),
            deck: None,
            slide_rect: None,
            pending: Default::default(),
            loaded: Default::default(),
            next_id: 0,
            seq: 0,
            palm_last: None,
            palm_now: None,
            draft: None,
            dwell: None,
            revealer_drag: false,
            edge: Edge::Left,
            along: 0.5,
            palette_drag: None,
            palette_open: false,
            options_open: false,
            train_requested: false,
            colour_safe: false,
            colour_safe_requested: None,
            tidy_requested: false,
            tidy_ready: TidyReady::Untrained,
            notice: None,
            maths_tools_panel: crate::maths::maths_tools::MathsToolsPanel::default(),
            maths: false,
            palette_rect: None,
            last_tick: None,
            hit_rects: vec![],
            pinned: false,
            auto_hide_secs: AUTO_HIDE_SECS,
            last_used: None,
            hide_at: None,
            active_tool_rect: None,
            maths_button_rect: None,
            options_rect: None,
            timer_scale: 1.0,
            whiteboard: None,
            board_kind: Board::White,
            board_marks: Parked::default(),
            board_choice: false,
            whiteboard_button_rect: None,
            ink_scale: 1.0,
            palette_len: 0.0,
            block_layout: false,
            swallow_press: false,
        }
    }
}

impl TeacherOverlay {
    pub fn new() -> Self {
        Self::default()
    }

    /// Size new ink for a slide `height` points tall (see [`INK_REFERENCE_HEIGHT`]).
    pub fn set_slide_height(&mut self, height: f32) {
        self.ink_scale = if height.is_finite() && height > 0.0 { (height / INK_REFERENCE_HEIGHT).clamp(0.25, 6.0) } else { 1.0 };
    }

    /// How much bigger than the laptop sizes new ink is on this screen.
    pub fn ink_scale(&self) -> f32 {
        self.ink_scale
    }

    /// The eraser's radius on this screen.
    fn eraser_radius(&self) -> f32 {
        ERASER_RADIUS * self.ink_scale
    }

    /// Whether the stroke being drawn has snapped to a shape right now.
    #[cfg(test)]
    pub fn is_snapped_for_test(&self) -> bool {
        self.dwell.as_ref().is_some_and(|d| d.snapped.is_some())
    }

    /// Add a stroke as the current tool would draw it.
    #[cfg(test)]
    pub fn ink_for_test(&mut self, points: &[Pos2]) {
        let mut s = self.new_stroke(points.first().copied().unwrap_or_default());
        s.points = points.to_vec();
        self.strokes.push(s);
    }

    /// Treat every stroke as a piece of a shape.
    #[cfg(test)]
    pub fn ink_is_shape_for_test(&mut self) {
        for s in &mut self.strokes {
            s.from_shape = true;
        }
    }

    #[cfg(test)]
    pub fn notice_for_test(&self) -> Option<&str> {
        self.notice.as_ref().map(|(m, _)| m.as_str())
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Remove every stroke, shape and typed text (not timers or the revealer).
    pub fn clear(&mut self) {
        self.strokes.clear();
        self.shapes.clear();
        self.texts.clear();
        self.draft = None;
    }

    /// Remove the newest mark. If that is typed text, the handwriting it replaced comes back,
    /// along with everything else the same press of "Tidy writing" replaced.
    pub fn undo(&mut self) {
        let newest = self.strokes.iter().map(|s| s.seq).chain(self.shapes.iter().map(|s| s.seq)).chain(self.texts.iter().map(|t| t.seq)).max();
        let Some(newest) = newest else { return };
        if self.texts.iter().any(|t| t.seq == newest) {
            let (undone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.texts).into_iter().partition(|t| t.seq == newest);
            self.texts = kept;
            self.strokes.extend(undone.into_iter().flat_map(|t| t.strokes));
            // Back where they were in the order they were written.
            self.strokes.sort_by_key(|s| s.seq);
        } else if let Some(i) = self.strokes.iter().rposition(|s| s.seq == newest) {
            self.strokes.remove(i);
        } else if let Some(i) = self.shapes.iter().rposition(|s| s.seq == newest) {
            self.shapes.remove(i);
        }
    }

    /// The show moved to slide `to`. Marks stay with the slide they were drawn on: they are put
    /// away here and come back when the teacher returns. Unless the teacher chose to keep
    /// annotations, in which case they ride along. Timers always carry on.
    pub fn on_slide_change(&mut self, to: usize) {
        // The slide the marks belong to is the one being left: put the board away first.
        self.set_whiteboard(false);
        let from = self.slide.replace(to);
        if self.keep_on_advance || from == Some(to) {
            return;
        }
        if let Some(from) = from {
            let saved = Parked {
                strokes: std::mem::take(&mut self.strokes),
                shapes: std::mem::take(&mut self.shapes),
                texts: std::mem::take(&mut self.texts),
                revealer: self.revealer.take(),
            };
            self.parked.insert(from, saved);
        } else {
            self.clear();
            self.revealer = None;
        }
        self.draft = None;
        self.revealer_drag = false;
        self.notice = None;
        if let Some(back) = self.parked.remove(&to) {
            self.strokes = back.strokes;
            self.shapes = back.shapes;
            self.texts = back.texts;
            self.revealer = back.revealer;
        }
    }

    /// Show a blank board in place of the slide, or go back to it. Each keeps its own marks, so the
    /// teacher can go off the slides for a while and return to exactly what was there.
    pub fn set_whiteboard(&mut self, on: bool) {
        if on == self.whiteboard.is_some() {
            return;
        }
        self.draft = None;
        self.revealer_drag = false;
        let other = std::mem::take(&mut self.board_marks);
        self.board_marks = Parked {
            strokes: std::mem::replace(&mut self.strokes, other.strokes),
            shapes: std::mem::replace(&mut self.shapes, other.shapes),
            texts: std::mem::replace(&mut self.texts, other.texts),
            revealer: std::mem::replace(&mut self.revealer, other.revealer),
        };
        self.notice = None;
        self.whiteboard = on.then_some(self.board_kind);
        self.board_choice = on;
        self.options_open = on;
    }

    /// Whether the pens offer colour-blind-safe colours.
    pub fn colour_safe(&self) -> bool {
        self.colour_safe
    }

    /// Offer colour-blind-safe pens (or the usual ones). A pen or highlighter already chosen from
    /// one set moves to the matching colour of the other, so red becomes vermilion and back.
    pub fn set_colour_safe(&mut self, on: bool) {
        if on == self.colour_safe {
            return;
        }
        let (from, to) = (pen_colours(self.colour_safe), pen_colours(on));
        if let Some(i) = from.iter().position(|(_, c)| *c == self.pen_colour) {
            self.pen_colour = to[i].1;
        }
        let (from, to) = (highlight_colours(self.colour_safe), highlight_colours(on));
        if let Some(i) = from.iter().position(|(_, rgb)| highlight_colour(*rgb) == self.highlight_colour) {
            self.highlight_colour = highlight_colour(to[i].1);
        }
        self.colour_safe = on;
    }

    /// The switch beside the colours that asks for colour-blind-safe ones.
    fn colour_safe_switch(&mut self, ui: &mut Ui) {
        let on = self.colour_safe;
        let tip = if on { "Colour-blind-safe colours are on: press for the usual colours" } else { "Use colour-blind-safe colours" };
        let resp = icon_button(ui, on, tip, |p, r, _| {
            for (k, (_, c)) in SAFE_PEN_COLOURS.iter().take(3).enumerate() {
                let centre = r.center() + vec2((k as f32 - 1.0) * 9.0, if k == 1 { -5.0 } else { 4.0 });
                p.circle_filled(centre, 5.5, *c);
                p.circle_stroke(centre, 5.5, egui::Stroke::new(1.0, Color32::WHITE));
            }
        });
        if resp.clicked() {
            self.colour_safe_requested = Some(!on);
        }
    }

    pub fn set_board_kind(&mut self, kind: Board) {
        self.board_kind = kind;
        if self.whiteboard.is_some() {
            self.whiteboard = Some(kind);
        }
        // Keep the ink readable: no black pen on a black board, no white pen on white paper.
        if kind == Board::Black && self.pen_colour == Color32::BLACK {
            self.pen_colour = Color32::WHITE;
        } else if kind != Board::Black && self.pen_colour == Color32::WHITE {
            self.pen_colour = Color32::BLACK;
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        self.board_choice = false;
        self.draft = None;
        self.revealer_drag = false;
        // Choosing a tool opens its choices; choosing it again opens or closes them.
        self.options_open = if tool == self.tool { !self.options_open } else { true };
        if tool == Tool::Revealer {
            if self.tool == Tool::Revealer {
                // Choosing the revealer again puts it away.
                self.revealer = None;
                self.tool = Tool::Pointer;
                return;
            }
            self.revealer.get_or_insert(Revealer { from: self.reveal_from, cover: 1.0 });
        }
        self.tool = tool;
    }

    pub fn set_reveal_from(&mut self, edge: Edge) {
        self.reveal_from = edge;
        if let Some(r) = self.revealer.as_mut() {
            r.from = edge;
        }
    }

    pub fn add_timer(&mut self) {
        self.next_id += 1;
        let id = self.next_id;
        let mut t = Timer::new(id, TIMER_DEFAULT_SECS);
        t.scale = self.timer_scale;
        t.begin_setup();
        self.timers.push(t);
    }

    /// Advance the timers to `now`, calling `on_zero` for each that finishes.
    pub fn tick_timers(&mut self, now: f64, mut on_zero: impl FnMut()) {
        let dt = self.last_tick.map_or(0.0, |t| (now - t).max(0.0));
        self.last_tick = Some(now);
        for t in &mut self.timers {
            t.tick(dt, &mut on_zero);
        }
    }

    #[cfg(test)]
    pub fn press_colour_safe_for_test(&mut self) {
        self.colour_safe_requested = Some(!self.colour_safe);
    }

    #[cfg(test)]
    pub fn palette_rect_for_test(&self) -> Rect {
        self.palette_rect.expect("the toolbar is out")
    }

    /// Whether the overlay takes the pointer, so the show must not also act on the click.
    pub fn wants_pointer(&self, at: Option<Pos2>) -> bool {
        // A blank board is something to write on, not a slide to click past.
        self.tool != Tool::Pointer
            || self.whiteboard.is_some()
            || at.is_some_and(|p| self.hit_rects.iter().any(|r| r.expand(6.0).contains(p)) || (self.maths && self.maths_tools_panel.hits(p)))
            // A tap anywhere while the maths tools chooser is out only puts it away.
            || (self.maths && self.maths_tools_panel.open)
            || self.swallow_press
    }

    /// Typing goes to the on-screen calculator while the pointer is over it, so the digits and
    /// letters are not also show shortcuts.
    pub fn keyboard_captured(&self) -> bool {
        self.maths && self.maths_tools_panel.keyboard_captured()
    }

    /// With a tool on, the wheel belongs to the overlay rather than turning the page.
    pub fn owns_wheel(&self) -> bool {
        self.tool != Tool::Pointer || self.whiteboard.is_some() || self.maths_tools_panel.has_visible_widgets()
    }

    /// Rub out ink within `radius` of `p`. In pixel mode only the ink under the eraser goes and
    /// strokes are split around the gap; a touched shape becomes strokes first. In stroke mode
    /// whatever is touched goes whole.
    pub fn erase_with(&mut self, p: Pos2, radius: f32) {
        // Typed text goes a whole line at a touch, whichever eraser it is.
        self.texts.retain(|t| t.area.distance_to_pos(p) > radius);
        if self.erase_mode == EraseMode::Stroke {
            self.strokes.retain(|s| !near_polyline(&s.points, p, radius));
            self.shapes.retain(|s| !s.outlines().iter().any(|o| near_polyline(o, p, radius)));
            return;
        }
        let (touched, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.shapes).into_iter().partition(|s| s.outlines().iter().any(|o| near_polyline(o, p, radius)));
        self.shapes = kept;
        for s in touched {
            for o in s.outlines() {
                self.strokes.push(Stroke { points: o, colour: s.colour, width: s.width, is_highlight: false, from_shape: true, seq: s.seq });
            }
        }
        let mut out = Vec::with_capacity(self.strokes.len());
        for s in std::mem::take(&mut self.strokes) {
            if !near_polyline(&s.points, p, radius) {
                out.push(s);
                continue;
            }
            for points in split_outside(&s.points, p, radius) {
                out.push(Stroke { points, ..s.clone() });
            }
        }
        self.strokes = out;
    }

    /// Rub out under the eraser tool.
    pub fn erase_at(&mut self, p: Pos2) {
        self.erase_with(p, self.eraser_radius());
    }

    /// A flat hand on the screen: wipe along the path of its centre, whatever tool is on.
    /// `None` means the hand is up.
    pub fn palm_wipe(&mut self, centre: Option<Pos2>) {
        self.palm_now = centre;
        let Some(c) = centre else {
            self.palm_last = None;
            return;
        };
        let from = self.palm_last.unwrap_or(c);
        let steps = ((from.distance(c) / (PALM_RADIUS * 0.5)).ceil() as usize).max(1);
        for i in 1..=steps {
            self.erase_with(from.lerp(c, i as f32 / steps as f32), PALM_RADIUS);
        }
        self.palm_last = Some(c);
    }

    fn commit(&mut self, draft: Draft) {
        match draft {
            Draft::Stroke(s) => self.strokes.push(s),
            Draft::Shape(s) if s.from.distance(s.to) >= 3.0 => self.shapes.push(s),
            Draft::Shape(_) => {}
        }
    }

    fn new_stroke(&mut self, at: Pos2) -> Stroke {
        let seq = self.next_seq();
        let (colour, width, is_highlight) =
            if self.tool == Tool::Highlighter { (self.highlight_colour, HIGHLIGHT_WIDTH, true) } else { (self.pen_colour, self.pen_width, false) };
        let width = width * self.ink_scale;
        Stroke { points: vec![at], colour, width, is_highlight, from_shape: false, seq }
    }

    fn new_shape(&mut self, at: Pos2) -> DrawnShape {
        let seq = self.next_seq();
        DrawnShape { kind: self.shape_kind, from: at, to: at, colour: self.pen_colour, width: self.pen_width * self.ink_scale, seq }
    }

    /// One frame: timers, pointer tools, painting and the palette. Returns what the palette asked for.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        full: Rect,
        now: f64,
        settings: &mut crate::maths::maths_tools::MathsToolsSettings,
        maths: bool,
    ) -> Vec<Action> {
        self.maths = maths;
        let ctx = ui.ctx().clone();
        let mut actions = vec![];
        let mut beep_now = false;
        self.tick_timers(now, || beep_now = true);
        if beep_now {
            beep();
        }
        let (hover, origin) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.press_origin()));
        let resp =
            ui.interact(full, Id::unique("teacher_surface"), if self.tool == Tool::Pointer { Sense::hover() } else { Sense::click_and_drag() });
        let palm = ctx.multi_touch().filter(|m| m.num_touches >= PALM_TOUCHES).map(|m| m.center_pos);
        self.palm_wipe(palm);
        // A ruler or protractor under the pointer takes the gesture: dragging it must not also draw.
        let grabbed = palm.is_none() && self.maths && self.maths_tools_panel.instrument_input(&ctx, full);
        if grabbed {
            self.draft = None;
        }
        // A held-still snap belongs to a pen stroke in progress and to nothing else.
        if !matches!(self.draft, Some(Draft::Stroke(_))) {
            self.dwell = None;
        }
        self.dismiss_chooser_on_tap_outside(&ctx);
        if palm.is_none() && !grabbed && !self.swallow_press {
            self.pointer_tools(&ctx, &resp, full, hover, origin);
        }
        if matches!(self.tool, Tool::Pen | Tool::Highlighter | Tool::Shape) {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        } else if self.tool == Tool::Eraser {
            ctx.set_cursor_icon(egui::CursorIcon::None);
        }
        // The board and the instruments share one layer, the board painted first, so the instruments
        // are always on top of it.
        let board_layer = LayerId::new(Order::Middle, Id::unique("teacher_board"));
        if let Some(kind) = self.whiteboard {
            paint_board(&ctx.layer_painter(board_layer), full, kind);
        }
        self.maths_tools_panel.layer = self.whiteboard.map(|_| board_layer);
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("teacher_overlay")));
        self.paint(&painter, full, hover);
        if let Some(c) = self.palm_now {
            painter.circle_stroke(c, PALM_RADIUS, egui::Stroke::new(2.0, Color32::WHITE));
        }
        self.paint_notice(&ctx, &painter, full, now);
        self.hit_rects.clear();
        if self.palette_open {
            self.palette(&ctx, full, &mut actions);
            self.options_popover(&ctx, full);
            if let Some(on) = self.colour_safe_requested.take() {
                actions.push(Action::ColourSafe(on));
                ctx.request_repaint();
            }
            if std::mem::take(&mut self.train_requested) {
                self.options_open = false;
                actions.push(Action::TrainHandwriting);
                ctx.request_repaint();
            }
            if std::mem::take(&mut self.tidy_requested) {
                self.options_open = false;
                actions.push(Action::TidyWriting);
                ctx.request_repaint();
            }
        } else {
            self.palette_rect = None;
            self.options_rect = None;
        }
        self.palette_tab(&ctx, full, now);
        let mut dead = vec![];
        for (i, t) in self.timers.iter_mut().enumerate() {
            let scale = t.scale;
            let (remove, rect) = timer_widget(&ctx, t, i, full, now);
            if t.scale != scale {
                self.timer_scale = t.scale;
            }
            self.hit_rects.push(rect);
            if remove {
                dead.push(t.id);
            }
        }
        self.timers.retain(|t| !dead.contains(&t.id));
        if self.maths {
            // Clear of the tab beside a toolbar on the left, so the toolbar can always be put away.
            let gap = if self.edge == Edge::Left { 44.0 } else { 6.0 };
            self.maths_tools_panel.anchor = self.palette_rect.zip(self.maths_button_rect).map(|(pal, btn)| popover_anchor(self.edge, pal, btn, gap));
            self.hit_rects.extend(self.maths_tools_panel.ui(&ctx, full, settings));
        }
        if self.maths && self.maths_tools_panel.take_opened() {
            // A tool is on the board: the bar has nothing more to do, so it goes within a couple of
            // seconds whatever the pointer is doing.
            self.hide_at = Some(now + TOOL_PICK_HIDE_SECS);
            self.options_open = false;
        }
        self.auto_collapse(&ctx, now, hover);
        if self.timers.iter().any(|t| t.running || t.expired) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        actions
    }

    /// Tuck the toolbar (and the choices that opened from it) away once it has been left alone.
    /// Being over it, using it or dragging it counts as using it.
    fn auto_collapse(&mut self, ctx: &egui::Context, now: f64, hover: Option<Pos2>) {
        if !self.palette_open {
            self.last_used = None;
            return;
        }
        let near = |r: Option<Rect>| r.zip(hover).is_some_and(|(r, p)| r.expand(14.0).contains(p));
        let busy = self.palette_drag.is_some()
            || near(self.palette_rect)
            || near(self.options_rect)
            || (self.maths_tools_panel.open && near(self.maths_tools_panel.chooser_rect()));
        if let Some(at) = self.hide_at {
            if !self.pinned && now >= at {
                self.collapse_palette();
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let last = self.last_used.get_or_insert(now);
        if busy {
            *last = now;
        }
        if self.pinned || self.auto_hide_secs <= 0.0 {
            return;
        }
        if now - *last >= self.auto_hide_secs {
            self.collapse_palette();
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    /// A tap on the board while the maths tools chooser is out puts the chooser away, and does
    /// nothing else: no ink, no page turn. The press is held until the finger lifts.
    fn dismiss_chooser_on_tap_outside(&mut self, ctx: &egui::Context) {
        let (pressed, down, released) = ctx.input(|i| {
            (i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten(), i.pointer.primary_down(), i.pointer.primary_released())
        });
        // Held through the frame the finger lifts in, where a click would land.
        if self.swallow_press && !down && !released && pressed.is_none() {
            self.swallow_press = false;
        }
        let Some(p) = pressed else { return };
        if !(self.maths && self.maths_tools_panel.open) {
            return;
        }
        let ours = |r: Option<Rect>| r.is_some_and(|r| r.expand(6.0).contains(p));
        if ours(self.maths_tools_panel.chooser_rect()) || ours(self.palette_rect) || ours(self.options_rect) || self.maths_tools_panel.hits(p) {
            return;
        }
        if self.hit_rects.iter().any(|r| r.expand(6.0).contains(p)) {
            return;
        }
        self.maths_tools_panel.open = false;
        self.swallow_press = true;
    }

    /// Put the toolbar away: just its tab stays on the edge.
    pub fn collapse_palette(&mut self) {
        self.palette_open = false;
        self.options_open = false;
        self.maths_tools_panel.open = false;
        self.last_used = None;
        self.hide_at = None;
    }

    /// Bring the toolbar out and start the clock on tucking it away again.
    pub fn open_palette(&mut self) {
        self.hide_at = None;
        self.palette_open = true;
        self.last_used = None;
    }

    /// The small arrow on the left edge that puts the palette away or brings it out.
    fn palette_tab(&mut self, ctx: &egui::Context, full: Rect, now: f64) {
        // Beside the palette when that is docked on the left, so the two never overlap.
        let x = match (self.palette_open, self.edge, self.palette_rect) {
            (true, Edge::Left, Some(r)) => r.max.x + 2.0,
            _ => full.min.x,
        };
        let out = egui::Area::new(Id::unique("teacher_palette_tab"))
            .order(Order::Foreground)
            .fixed_pos(pos2(x, full.center().y))
            .pivot(Align2::LEFT_CENTER)
            .show(ctx, |ui| {
                // Out of the way while the toolbar is away: a narrow, see-through handle, full
                // strength once the pointer is on it.
                let away = !self.palette_open;
                let (r, resp) = ui.allocate_exact_size(if away { vec2(26.0, 64.0) } else { vec2(34.0, 72.0) }, Sense::click());
                let fill = if resp.hovered() {
                    INK_LIGHT
                } else if away {
                    INK.gamma_multiply(0.55)
                } else {
                    INK
                };
                ui.painter().rect_filled(r, CornerRadius { nw: 0, sw: 0, ne: 12, se: 12 }, fill);
                let arrow_y = if away && matches!(self.tool, Tool::Pen | Tool::Shape | Tool::Highlighter) { -9.0 } else { 0.0 };
                let (c, s) = (r.center() + vec2(0.0, arrow_y), 5.0);
                let dir = if self.palette_open { -1.0 } else { 1.0 };
                let pts = [pos2(c.x - s * dir * 0.6, c.y - s), pos2(c.x + s * dir * 0.6, c.y), pos2(c.x - s * dir * 0.6, c.y + s)];
                ui.painter().add(Shape::line(pts.to_vec(), egui::Stroke::new(2.5, Color32::WHITE)));
                // The ink in the pen, so a teacher can see it with the toolbar away.
                let dot = match self.tool {
                    Tool::Pen | Tool::Shape => Some(self.pen_colour),
                    Tool::Highlighter => Some(self.highlight_colour),
                    _ => None,
                };
                if away && let Some(d) = dot {
                    let shown = Color32::from_rgb(d.r(), d.g(), d.b());
                    ui.painter().circle_filled(r.center() + vec2(0.0, 17.0), 6.0, shown);
                    ui.painter().circle_stroke(r.center() + vec2(0.0, 17.0), 6.5, egui::Stroke::new(1.5, Color32::WHITE));
                }
                resp.on_hover_text(if self.palette_open { "Hide the tools" } else { "Show the tools" })
            });
        self.hit_rects.push(out.response.rect);
        if out.inner.clicked() {
            if self.palette_open {
                self.collapse_palette();
            } else {
                self.open_palette();
                self.last_used = Some(now);
            }
        }
    }

    /// Watch a pen stroke for the pen being held still. After `SNAP_DWELL_SECS` the freehand stroke is
    /// offered to the recogniser; if it is a shape, the tidy version replaces it on screen until the pen
    /// moves again (then the freehand stroke carries on) or lifts (then it is kept).
    fn update_dwell(&mut self, ctx: &egui::Context, at: Option<Pos2>, now: f64) {
        let (Some(dwell), Some(p)) = (self.dwell.as_mut(), at) else { return };
        if p.distance(dwell.anchor) > still_radius(self.ink_scale) {
            *dwell = Dwell { anchor: p, since: now, tried: false, snapped: None };
        }
        if dwell.snapped.is_some() || dwell.tried {
            return;
        }
        let wait = dwell.since + SNAP_DWELL_SECS - now;
        if wait > 0.0 {
            // No pointer movement means no frames, so ask for the one that fires the timer.
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        dwell.tried = true;
        if let Some(Draft::Stroke(s)) = &self.draft
            && let Some(snap) = crate::maths::shape_snap::recognise_scaled(&s.points, self.ink_scale)
        {
            dwell.snapped = Some(snapped_draft(s, snap));
            ctx.request_repaint();
        }
    }

    fn pointer_tools(&mut self, ctx: &egui::Context, resp: &Response, full: Rect, hover: Option<Pos2>, origin: Option<Pos2>) {
        let dragging = resp.dragged();
        let at = resp.interact_pointer_pos().or(hover);
        match self.tool {
            Tool::Pointer => {}
            Tool::Pen | Tool::Highlighter => {
                let now = ctx.input(|i| i.time);
                if resp.drag_started() || resp.clicked() {
                    self.options_open = false;
                }
                if resp.drag_started() {
                    let s = self.new_stroke(origin.or(at).unwrap_or(Pos2::ZERO));
                    self.dwell = Some(Dwell { anchor: s.points[0], since: now, tried: false, snapped: None });
                    self.draft = Some(Draft::Stroke(s));
                }
                if dragging
                    && let (Some(Draft::Stroke(s)), Some(p)) = (self.draft.as_mut(), at)
                    && s.points.last().is_none_or(|l| l.distance(p) >= 1.0)
                {
                    s.points.push(p);
                }
                if dragging && self.tool == Tool::Pen && self.snap_shapes {
                    self.update_dwell(ctx, at, now);
                }
                if resp.drag_stopped() {
                    let snapped = self.dwell.take().and_then(|d| d.snapped);
                    if let Some(d) = self.draft.take() {
                        self.commit(snapped.unwrap_or(d));
                    }
                } else if resp.clicked()
                    && let Some(p) = at
                {
                    let mut s = self.new_stroke(p);
                    s.points.push(p);
                    self.strokes.push(s);
                }
            }
            Tool::Shape => {
                if resp.drag_started() {
                    self.options_open = false;
                    let s = self.new_shape(origin.or(at).unwrap_or(Pos2::ZERO));
                    self.draft = Some(Draft::Shape(s));
                }
                if dragging && let (Some(Draft::Shape(s)), Some(p)) = (self.draft.as_mut(), at) {
                    s.to = p;
                }
                if resp.drag_stopped()
                    && let Some(d) = self.draft.take()
                {
                    self.commit(d);
                }
            }
            Tool::Eraser => {
                if (dragging || resp.is_pointer_button_down_on())
                    && let Some(p) = at
                {
                    self.erase_at(p);
                }
            }
            Tool::Revealer => {
                if let Some(r) = self.revealer.as_mut() {
                    if resp.drag_started() {
                        self.revealer_drag = origin.is_some_and(|p| r.near_edge(full, p));
                    }
                    if dragging
                        && self.revealer_drag
                        && let Some(p) = at
                    {
                        r.drag_to(full, p);
                    }
                    if resp.drag_stopped() {
                        self.revealer_drag = false;
                    }
                }
            }
        }
    }

    fn paint(&self, p: &Painter, full: Rect, hover: Option<Pos2>) {
        for t in &self.texts {
            tidy::paint_text(p, t);
        }
        for s in &self.strokes {
            paint_stroke(p, s);
        }
        for s in &self.shapes {
            paint_shape(p, s);
        }
        let snapped = self.draft.as_ref().and(self.dwell.as_ref()).and_then(|d| d.snapped.as_ref());
        match snapped.or(self.draft.as_ref()) {
            Some(Draft::Stroke(s)) => paint_stroke(p, s),
            Some(Draft::Shape(s)) => paint_shape(p, s),
            None => {}
        }
        if let Some(r) = self.revealer {
            let shade = r.shade(full);
            p.rect_filled(shade, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(0, 0, 0, 200));
            let [a, b] = r.edge_line(full);
            // Keep the line on screen when the shade covers everything.
            let nudge = match r.from {
                Edge::Top => vec2(0.0, -1.0),
                Edge::Bottom => vec2(0.0, 1.0),
                Edge::Left => vec2(-1.0, 0.0),
                Edge::Right => vec2(1.0, 0.0),
            };
            let (a, b) = if full.contains(a) && full.contains(b) { (a, b) } else { (a + nudge, b + nudge) };
            p.line_segment([a, b], egui::Stroke::new(2.0, Color32::WHITE));
        }
        if self.tool == Tool::Eraser
            && let Some(h) = hover
        {
            p.circle_stroke(h, self.eraser_radius(), egui::Stroke::new(2.0, Color32::WHITE));
            p.circle_stroke(h, self.eraser_radius() + 1.0, egui::Stroke::new(1.0, Color32::from_black_alpha(160)));
        }
    }

    fn palette(&mut self, ctx: &egui::Context, full: Rect, actions: &mut Vec<Action>) {
        let horizontal = matches!(self.edge, Edge::Top | Edge::Bottom);
        let (pos, pivot) = match self.palette_drag {
            Some(p) => (p, Align2::CENTER_CENTER),
            None => palette_anchor(full, self.edge, self.along),
        };
        let out =
            egui::Area::new(Id::unique("teacher_palette")).order(Order::Foreground).fixed_pos(pos).pivot(pivot).constrain(true).show(ctx, |ui| {
                egui::Frame::new().fill(INK).corner_radius(CornerRadius::same(SURFACE_RADIUS)).inner_margin(Margin::symmetric(10, 6)).show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        // Room along the docked edge: the tools wrap onto a second line or column on a
                        // phone instead of running off the screen.
                        let limit = if horizontal { full.width() - 2.0 * PALETTE_MARGIN - 20.0 } else { full.height() - 2.0 * PALETTE_MARGIN - 12.0 }
                            .max(TOUCH_TARGET * 2.0);
                        if horizontal {
                            ui.vertical_centered(|ui| lay(ui, true, limit, |ui| self.main_row(ui, full, true, actions)));
                        } else if self.palette_len > limit {
                            // Taller than the screen (a big board at 2x is 540 points tall): a block of
                            // just enough columns. A wrapping column would spread across the whole
                            // screen and push the tab that closes it off the edge.
                            let cols = (self.palette_len / limit).ceil().max(2.0);
                            self.block_layout = true;
                            lay(ui, true, cols * (TOUCH_TARGET + 4.0), |ui| self.main_row(ui, full, true, actions));
                            self.block_layout = false;
                        } else {
                            let top = ui.cursor().min.y;
                            ui.vertical(|ui| self.main_row(ui, full, false, actions));
                            self.palette_len = ui.min_rect().max.y - top;
                        }
                    },
                );
            });
        let rect = out.response.rect;
        self.hit_rects.push(rect);
        self.palette_rect = Some(rect);
    }

    /// The colours and widths of the chosen tool, in a pill beside its button: out when the tool
    /// is chosen, away again as soon as a colour is picked or drawing begins.
    fn options_popover(&mut self, ctx: &egui::Context, full: Rect) {
        self.options_rect = None;
        let boards = self.board_choice && self.whiteboard.is_some();
        let has = self.options_open && (boards || matches!(self.tool, Tool::Pen | Tool::Highlighter | Tool::Shape | Tool::Revealer | Tool::Eraser));
        let Some(pal) = self.palette_rect.filter(|_| has) else { return };
        let button = if boards { self.whiteboard_button_rect } else { self.active_tool_rect }.unwrap_or(pal);
        let (pos, pivot) = popover_anchor(self.edge, pal, button, if self.edge == Edge::Left { 44.0 } else { 8.0 });
        let limit = (full.width() - 2.0 * PALETTE_MARGIN - 20.0).max(TOUCH_TARGET * 3.0);
        let out =
            egui::Area::new(Id::unique("teacher_options")).order(Order::Foreground).fixed_pos(pos).pivot(pivot).constrain(true).show(ctx, |ui| {
                egui::Frame::new().fill(INK).corner_radius(CornerRadius::same(SURFACE_RADIUS)).inner_margin(Margin::symmetric(12, 6)).show(
                    ui,
                    |ui| {
                        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                        lay(ui, true, limit, |ui| self.options(ui));
                    },
                );
            });
        self.hit_rects.push(out.response.rect);
        self.options_rect = Some(out.response.rect);
    }

    fn options(&mut self, ui: &mut Ui) {
        if self.board_choice && self.whiteboard.is_some() {
            for (kind, name) in [(Board::White, "White board"), (Board::Black, "Black board"), (Board::Squared, "Squared board")] {
                let on = self.whiteboard == Some(kind);
                let resp = icon_button(ui, on, name, |p, r, c| {
                    let fill = if kind == Board::Black { Color32::from_rgb(0x1E, 0x23, 0x2B) } else { Color32::WHITE };
                    p.rect_filled(r, CornerRadius::same(2), fill);
                    p.rect_stroke(r, CornerRadius::same(2), egui::Stroke::new(1.5, c), egui::StrokeKind::Inside);
                    if kind == Board::Squared {
                        let g = egui::Stroke::new(1.0, Color32::from_rgb(0x7A, 0x9C, 0xD6));
                        p.line_segment([r.center_top(), r.center_bottom()], g);
                        p.line_segment([r.left_center(), r.right_center()], g);
                    }
                });
                if resp.clicked() {
                    self.set_board_kind(kind);
                    self.options_open = false;
                }
            }
            return;
        }
        let swatch = |ui: &mut Ui, colour: Color32, on: bool, tip: &str| {
            let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::click());
            let shown = Color32::from_rgb(colour.r(), colour.g(), colour.b());
            ui.painter().circle_filled(r.center(), 13.0, shown);
            if on || resp.hovered() {
                ui.painter().circle_stroke(r.center(), 16.0, egui::Stroke::new(2.5, Color32::WHITE));
            }
            let name = tip.to_string();
            resp.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
            resp.on_hover_text(tip)
        };
        match self.tool {
            Tool::Pen | Tool::Shape => {
                for (name, c) in pen_colours(self.colour_safe) {
                    if swatch(ui, c, self.pen_colour == c, name).clicked() {
                        self.pen_colour = c;
                        self.options_open = false;
                    }
                }
                self.colour_safe_switch(ui);
                for (name, w) in WIDTHS {
                    let (r, resp) = ui.allocate_exact_size(vec2(40.0, 36.0), Sense::click());
                    let col = if self.pen_width == w { Color32::WHITE } else { Color32::from_gray(150) };
                    ui.painter().line_segment(
                        [r.left_center() + vec2(4.0, 0.0), r.right_center() - vec2(4.0, 0.0)],
                        egui::Stroke::new(w.min(12.0) * 0.8, col),
                    );
                    if resp.on_hover_text(name).clicked() {
                        self.pen_width = w;
                    }
                }
                if self.tool == Tool::Pen
                    && icon_button(ui, self.snap_shapes, "Snap shapes: hold the pen still to straighten lines and tidy shapes", paint_snap_icon)
                        .clicked()
                {
                    self.snap_shapes = !self.snap_shapes;
                }
                if self.tool == Tool::Pen {
                    let label = egui::RichText::new("Tidy writing").color(Color32::WHITE);
                    let button =
                        egui::Button::new(label).fill(RAISED).corner_radius(CornerRadius::same(12)).min_size(vec2(TOUCH_TARGET, TOUCH_TARGET));
                    let ready = self.tidy_ready;
                    let resp = ui.add_enabled(ready == TidyReady::Ready, button).on_hover_text(ready.tip()).on_disabled_hover_text(ready.tip());
                    if resp.clicked() {
                        self.tidy_requested = true;
                    }
                    let label = egui::RichText::new("Train my handwriting").color(Color32::WHITE);
                    let train =
                        egui::Button::new(label).fill(RAISED).corner_radius(CornerRadius::same(12)).min_size(vec2(TOUCH_TARGET, TOUCH_TARGET));
                    if ui.add(train).on_hover_text("Teach DeckCraft your writing, for Tidy writing").clicked() {
                        self.train_requested = true;
                    }
                }
                if self.tool == Tool::Shape {
                    for (kind, name) in
                        [(ShapeKind::Rect, "Rectangle"), (ShapeKind::Ellipse, "Circle"), (ShapeKind::Line, "Line"), (ShapeKind::Arrow, "Arrow")]
                    {
                        let on = self.shape_kind == kind;
                        let resp = icon_button(ui, on, name, |p, r, c| paint_shape_kind_icon(p, r, c, kind));
                        if resp.clicked() {
                            self.shape_kind = kind;
                        }
                    }
                }
            }
            Tool::Highlighter => {
                for (name, rgb) in highlight_colours(self.colour_safe) {
                    let c = highlight_colour(rgb);
                    if swatch(ui, c, self.highlight_colour == c, name).clicked() {
                        self.highlight_colour = c;
                        self.options_open = false;
                    }
                }
                self.colour_safe_switch(ui);
            }
            Tool::Revealer => {
                for (edge, name) in [
                    (Edge::Bottom, "Shade from the bottom"),
                    (Edge::Top, "Shade from the top"),
                    (Edge::Left, "Shade from the left"),
                    (Edge::Right, "Shade from the right"),
                ] {
                    let on = self.reveal_from == edge;
                    if icon_button(ui, on, name, |p, r, c| paint_edge_icon(p, r, c, edge)).clicked() {
                        self.set_reveal_from(edge);
                        self.options_open = false;
                    }
                }
            }
            Tool::Eraser => {
                if icon_button(ui, self.erase_mode == EraseMode::Pixel, "Pixel eraser: rubs out only what it touches", |p, r, c| {
                    p.circle_stroke(r.center(), r.width() * 0.3, egui::Stroke::new(2.0, c));
                })
                .clicked()
                {
                    self.erase_mode = EraseMode::Pixel;
                    self.options_open = false;
                }
                if icon_button(ui, self.erase_mode == EraseMode::Stroke, "Stroke eraser: removes a whole mark at a touch", |p, r, c| {
                    p.line_segment([r.left_bottom(), r.right_top()], egui::Stroke::new(2.0, c));
                })
                .clicked()
                {
                    self.erase_mode = EraseMode::Stroke;
                    self.options_open = false;
                }
            }
            _ => {}
        }
    }

    /// Between groups of tools: a divider, or in a block of columns a new row, so each group
    /// starts at the left and no divider lands at the end of a row.
    fn gap(&self, ui: &mut Ui, horizontal: bool) {
        if self.block_layout {
            ui.end_row();
        } else {
            group_gap(ui, horizontal);
        }
    }

    fn main_row(&mut self, ui: &mut Ui, full: Rect, horizontal: bool, actions: &mut Vec<Action>) {
        let grip = ui
            .allocate_response(if horizontal { vec2(24.0, TOUCH_TARGET) } else { vec2(TOUCH_TARGET, 24.0) }, Sense::drag())
            .on_hover_text("Drag to move the toolbar. Double-tap to keep it out.");
        for d in [-7.0, 0.0, 7.0] {
            let off = if horizontal { vec2(0.0, d) } else { vec2(d, 0.0) };
            ui.painter().circle_filled(grip.rect.center() + off, 2.0, Color32::from_gray(150));
        }
        if grip.double_clicked() {
            self.pinned = !self.pinned;
        }
        if self.pinned {
            // The dots go blue: the toolbar will stay where it is.
            for d in [-7.0, 0.0, 7.0] {
                let off = if horizontal { vec2(0.0, d) } else { vec2(d, 0.0) };
                ui.painter().circle_filled(grip.rect.center() + off, 2.4, ACCENT);
            }
        }
        if grip.dragged() {
            self.palette_drag = grip.interact_pointer_pos();
        }
        if grip.drag_stopped()
            && let Some(p) = self.palette_drag.take()
        {
            self.edge = nearest_edge(full, p);
            self.along = along_edge(full, self.edge, p);
        }
        let tool_btn = |this: &mut Self, ui: &mut Ui, tool: Tool, name: &str| {
            let resp = icon_button(ui, this.tool == tool, name, |p, r, c| paint_tool_icon(p, r, c, tool));
            if this.tool == tool {
                this.active_tool_rect = Some(resp.rect);
            }
            if resp.clicked() {
                this.set_tool(tool);
            }
        };
        // Four groups, each a different job: look, mark up, rub out, and run the lesson.
        tool_btn(self, ui, Tool::Pointer, "Pointer");
        self.gap(ui, horizontal);
        tool_btn(self, ui, Tool::Pen, "Pen");
        tool_btn(self, ui, Tool::Highlighter, "Highlighter");
        tool_btn(self, ui, Tool::Shape, "Shapes");
        self.gap(ui, horizontal);
        tool_btn(self, ui, Tool::Eraser, "Eraser");
        if icon_button(ui, false, "Clear all marks", paint_clear_icon).clicked() {
            self.clear();
        }
        self.gap(ui, horizontal);
        tool_btn(self, ui, Tool::Revealer, "Revealer (click again to put it away)");
        if icon_button(ui, false, "Add a countdown timer", paint_timer_icon).clicked() {
            self.add_timer();
        }
        {
            let on = self.whiteboard.is_some();
            let resp = icon_button(ui, on, if on { "Back to the slides" } else { "Blank whiteboard" }, paint_whiteboard_icon);
            self.whiteboard_button_rect = Some(resp.rect);
            if resp.clicked() {
                self.set_whiteboard(!on);
            }
        }
        if self.maths {
            let resp = icon_button(ui, self.maths_tools_panel.open, "Maths tools", paint_math_tools_icon);
            self.maths_button_rect = Some(resp.rect);
            if resp.clicked() {
                self.maths_tools_panel.toggle();
            }
        }
        self.gap(ui, horizontal);
        // On the whiteboard the arrows bring the slide back rather than leave it for another.
        if icon_button(ui, false, "Previous", |p, r, c| paint_arrow_icon(p, r, c, false)).clicked() {
            if self.whiteboard.is_some() {
                self.set_whiteboard(false);
            } else {
                actions.push(Action::Prev);
            }
        }
        if icon_button(ui, false, "Next", |p, r, c| paint_arrow_icon(p, r, c, true)).clicked() {
            if self.whiteboard.is_some() {
                self.set_whiteboard(false);
            } else {
                actions.push(Action::Next);
            }
        }
        let (r, resp) = ui.allocate_exact_size(vec2(TOUCH_TARGET, TOUCH_TARGET), Sense::click());
        let fill = if resp.hovered() { DANGER_HOVER } else { DANGER };
        ui.painter().circle_filled(r.center(), 16.0, fill);
        let c = r.center();
        let s = egui::Stroke::new(2.2, Color32::WHITE);
        ui.painter().line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], s);
        ui.painter().line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], s);
        if resp.on_hover_text("Exit Teacher Mode (Esc)").clicked() {
            actions.push(Action::Exit);
        }
    }
}

/// Where a pill of choices opens beside `button` on a toolbar docked to `edge`: just clear of it,
/// level with the button, on the side that faces the board.
fn popover_anchor(edge: Edge, bar: Rect, button: Rect, gap: f32) -> (Pos2, Align2) {
    let g = 10.0 + gap;
    match edge {
        Edge::Left => (pos2(bar.max.x + g, button.center().y), Align2::LEFT_CENTER),
        Edge::Right => (pos2(bar.min.x - g, button.center().y), Align2::RIGHT_CENTER),
        Edge::Top => (pos2(button.center().x, bar.max.y + g), Align2::CENTER_TOP),
        Edge::Bottom => (pos2(button.center().x, bar.min.y - g), Align2::CENTER_BOTTOM),
    }
}

fn paint_board(p: &Painter, full: Rect, kind: Board) {
    let (fill, line) = match kind {
        Board::Black => (Color32::from_rgb(0x1E, 0x23, 0x2B), Color32::TRANSPARENT),
        Board::White => (Color32::WHITE, Color32::TRANSPARENT),
        Board::Squared => (Color32::WHITE, Color32::from_rgb(0xC9, 0xD8, 0xEE)),
    };
    p.rect_filled(full, CornerRadius::ZERO, fill);
    if line != Color32::TRANSPARENT {
        let step = 32.0;
        let s = egui::Stroke::new(1.0, line);
        let mut x = full.min.x + step;
        while x < full.max.x {
            p.line_segment([pos2(x, full.min.y), pos2(x, full.max.y)], s);
            x += step;
        }
        let mut y = full.min.y + step;
        while y < full.max.y {
            p.line_segment([pos2(full.min.x, y), pos2(full.max.x, y)], s);
            y += step;
        }
    }
}

fn paint_whiteboard_icon(p: &Painter, r: Rect, c: Color32) {
    let s = egui::Stroke::new(2.0, c);
    p.rect_stroke(Rect::from_min_max(r.min + vec2(0.0, 1.0), r.max - vec2(0.0, 5.0)), CornerRadius::same(2), s, egui::StrokeKind::Middle);
    p.line_segment([pos2(r.min.x + 3.0, r.max.y - 1.0), pos2(r.max.x - 3.0, r.max.y - 1.0)], s);
    p.add(Shape::line(
        vec![
            pos2(r.min.x + 4.0, r.center().y),
            pos2(r.center().x - 1.0, r.min.y + 6.0),
            pos2(r.center().x + 2.0, r.center().y + 1.0),
            pos2(r.max.x - 4.0, r.min.y + 6.0),
        ],
        egui::Stroke::new(1.6, c),
    ));
}

/// A thin rule between groups of tools.
fn group_gap(ui: &mut Ui, horizontal: bool) {
    let (r, _) = ui.allocate_exact_size(if horizontal { vec2(9.0, TOUCH_TARGET) } else { vec2(TOUCH_TARGET, 9.0) }, Sense::hover());
    let s = egui::Stroke::new(1.0, Color32::from_white_alpha(60));
    if horizontal {
        ui.painter().line_segment([r.center_top() + vec2(0.0, 8.0), r.center_bottom() - vec2(0.0, 8.0)], s);
    } else {
        ui.painter().line_segment([r.left_center() + vec2(8.0, 0.0), r.right_center() - vec2(8.0, 0.0)], s);
    }
}

/// A row (or column) of at most `limit` points along the docked edge; more wraps onto another line.
fn lay(ui: &mut Ui, horizontal: bool, limit: f32, add: impl FnOnce(&mut Ui)) {
    if horizontal {
        ui.set_max_width(limit);
        ui.horizontal_wrapped(add);
    } else {
        ui.set_max_height(limit);
        ui.vertical(add);
    }
}

fn icon_button(ui: &mut Ui, selected: bool, tip: &str, paint: impl FnOnce(&Painter, Rect, Color32)) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(TOUCH_TARGET, TOUCH_TARGET), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(r, CornerRadius::same(12), ACCENT);
    } else if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(12), Color32::from_white_alpha(28));
    }
    paint(p, r.shrink(11.0), Color32::WHITE);
    let name = tip.to_string();
    resp.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
    resp.on_hover_text(tip)
}

/// A wobbly line settling into a straight one.
fn paint_snap_icon(p: &Painter, r: Rect, c: Color32) {
    let s = egui::Stroke::new(2.0, c);
    let (a, b) = (r.left_center(), r.right_center());
    p.add(Shape::line(vec![a, a.lerp(b, 0.2) + vec2(0.0, -4.0), a.lerp(b, 0.4) + vec2(0.0, 4.0), a.lerp(b, 0.55)], s));
    p.line_segment([a.lerp(b, 0.55), b], s);
    p.circle_filled(b, 2.5, c);
}

fn paint_tool_icon(p: &Painter, r: Rect, c: Color32, tool: Tool) {
    let s = egui::Stroke::new(2.0, c);
    let ctr = r.center();
    match tool {
        Tool::Pointer => {
            let pts = vec![
                r.left_top(),
                r.left_top() + vec2(0.0, r.height() * 0.85),
                ctr + vec2(-1.0, 2.0),
                ctr + vec2(3.0, 8.0),
                ctr + vec2(5.0, 7.0),
                ctr + vec2(1.5, 1.0),
                r.left_top() + vec2(r.width() * 0.7, r.height() * 0.58),
            ];
            p.add(Shape::convex_polygon(pts, c, egui::Stroke::NONE));
        }
        Tool::Pen => {
            p.line_segment([r.left_bottom(), r.right_top()], egui::Stroke::new(4.0, c));
            p.line_segment([r.left_bottom(), r.left_bottom() + vec2(3.0, -3.0)], egui::Stroke::new(4.0, Color32::from_rgb(255, 90, 90)));
        }
        Tool::Highlighter => {
            p.line_segment(
                [r.left_bottom() + vec2(0.0, -2.0), r.right_top() + vec2(0.0, 2.0)],
                egui::Stroke::new(8.0, Color32::from_rgba_unmultiplied(255, 230, 0, 200)),
            );
        }
        Tool::Shape => {
            let a = Rect::from_min_size(r.min, r.size() * 0.62);
            p.rect_stroke(a, CornerRadius::ZERO, s, egui::StrokeKind::Middle);
            p.circle_stroke(r.max - r.size() * 0.28, r.width() * 0.28, s);
        }
        Tool::Eraser => {
            let e = Rect::from_center_size(ctr, vec2(r.width(), r.height() * 0.6));
            p.rect_filled(e, CornerRadius::same(3), c);
            p.rect_filled(
                Rect::from_min_max(e.min, pos2(e.min.x + e.width() * 0.35, e.max.y)),
                CornerRadius::same(3),
                Color32::from_rgb(235, 130, 130),
            );
        }
        Tool::Revealer => {
            p.rect_stroke(r, CornerRadius::same(2), s, egui::StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(pos2(r.min.x, ctr.y), r.max), CornerRadius::same(2), c);
        }
    }
}

fn paint_clear_icon(p: &Painter, r: Rect, c: Color32) {
    let ctr = r.center();
    let s = egui::Stroke::new(2.0, c);
    p.circle_stroke(ctr, r.width() * 0.5, s);
    p.line_segment([ctr + vec2(-4.0, -4.0), ctr + vec2(4.0, 4.0)], s);
}

fn paint_timer_icon(p: &Painter, r: Rect, c: Color32) {
    let ctr = r.center();
    let s = egui::Stroke::new(2.0, c);
    p.circle_stroke(ctr, r.width() * 0.5, s);
    p.line_segment([ctr, ctr + vec2(0.0, -r.width() * 0.32)], s);
    p.line_segment([ctr, ctr + vec2(r.width() * 0.25, 0.0)], s);
}

fn paint_math_tools_icon(p: &Painter, r: Rect, c: Color32) {
    let s = egui::Stroke::new(1.8, c);
    let left = r.left() + 2.0;
    let right = r.right() - 2.0;
    let top = r.top() + 3.0;
    let base = r.bottom() - 3.0;
    p.line_segment([pos2(left, top), pos2(right, top)], s);
    p.line_segment([pos2(left, base), pos2(right, base)], s);
    for i in 0..=10 {
        let x = egui::lerp(left..=right, i as f32 / 10.0);
        let height = if i % 5 == 0 {
            7.0
        } else if i % 2 == 0 {
            4.0
        } else {
            2.0
        };
        p.line_segment([pos2(x, top), pos2(x, top + height)], s);
    }
}

fn paint_arrow_icon(p: &Painter, r: Rect, c: Color32, right: bool) {
    let (x0, x1) = if right { (r.min.x + 2.0, r.max.x - 2.0) } else { (r.max.x - 2.0, r.min.x + 2.0) };
    p.add(Shape::convex_polygon(vec![pos2(x0, r.min.y), pos2(x1, r.center().y), pos2(x0, r.max.y)], c, egui::Stroke::NONE));
}

fn paint_edge_icon(p: &Painter, r: Rect, c: Color32, edge: Edge) {
    p.rect_stroke(r, CornerRadius::same(2), egui::Stroke::new(1.5, c), egui::StrokeKind::Middle);
    let h = Revealer { from: edge, cover: 0.55 }.shade(r);
    p.rect_filled(h, CornerRadius::same(2), c);
}

fn paint_shape_kind_icon(p: &Painter, r: Rect, c: Color32, kind: ShapeKind) {
    let s = egui::Stroke::new(2.0, c);
    match kind {
        ShapeKind::Rect => {
            p.rect_stroke(r, CornerRadius::ZERO, s, egui::StrokeKind::Middle);
        }
        ShapeKind::Ellipse => {
            p.circle_stroke(r.center(), r.width() * 0.5, s);
        }
        ShapeKind::Line => {
            p.line_segment([r.left_bottom(), r.right_top()], s);
        }
        ShapeKind::Arrow => {
            let d = DrawnShape { kind, from: r.left_bottom(), to: r.right_top(), colour: c, width: 2.0, seq: 0 };
            paint_shape(p, &d);
        }
    }
}

/// The tidy version of a freehand stroke: same colour, width and place in the undo order.
fn snapped_draft(s: &Stroke, snap: crate::maths::shape_snap::Snap) -> Draft {
    use crate::maths::shape_snap::Snap;
    let shape = |kind, from, to| Draft::Shape(DrawnShape { kind, from, to, colour: s.colour, width: s.width, seq: s.seq });
    match snap {
        Snap::Line(a, b) => shape(ShapeKind::Line, a, b),
        Snap::Ellipse { from, to } => shape(ShapeKind::Ellipse, from, to),
        Snap::Rect { from, to } => shape(ShapeKind::Rect, from, to),
        Snap::Polygon(corners) => {
            // Closed, and filled in along the edges so painting the stroke does not round the corners off.
            let mut points = vec![];
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                let steps = ((a.distance(b) / 6.0).ceil() as usize).max(1);
                points.extend((0..steps).map(|k| a.lerp(b, k as f32 / steps as f32)));
            }
            points.extend(corners.first().copied());
            Draft::Stroke(Stroke { points, colour: s.colour, width: s.width, is_highlight: false, from_shape: true, seq: s.seq })
        }
    }
}

fn paint_stroke(p: &Painter, s: &Stroke) {
    match s.points.as_slice() {
        [] => {}
        [only] => {
            p.circle_filled(*only, s.width * 0.5, s.colour);
        }
        [a, b] if a == b => {
            p.circle_filled(*a, s.width * 0.5, s.colour);
        }
        pts => {
            // Hand-drawn input arrives as a few straight pieces; round it off, and give the ends
            // and the sharp turns a round cap so a thick line has no notches. (A highlighter is
            // see-through, so overlapping caps would darken it: it keeps a plain line.)
            let line = smooth(pts);
            if !s.is_highlight && s.width >= 2.0 {
                let r = s.width * 0.5;
                p.circle_filled(line[0], r, s.colour);
                p.circle_filled(line[line.len() - 1], r, s.colour);
                for w in line.windows(3) {
                    let (a, b) = (w[1] - w[0], w[2] - w[1]);
                    if a.length() > 0.01 && b.length() > 0.01 && a.normalized().dot(b.normalized()) < 0.96 {
                        p.circle_filled(w[1], r, s.colour);
                    }
                }
            }
            p.add(Shape::line(line, egui::Stroke::new(s.width, s.colour)));
        }
    }
}

/// Chaikin's corner cutting, twice: the same shape with its corners rounded, ends kept. Long
/// strokes are thinned first so a page of writing stays cheap to draw.
fn smooth(points: &[Pos2]) -> Vec<Pos2> {
    let mut line: Vec<Pos2> = if points.len() > 600 { points.iter().step_by(points.len() / 600 + 1).copied().collect() } else { points.to_vec() };
    if let (Some(last), Some(end)) = (line.last(), points.last())
        && last != end
    {
        line.push(*end);
    }
    for _ in 0..2 {
        if line.len() < 3 {
            break;
        }
        let mut next = Vec::with_capacity(line.len() * 2);
        next.push(line[0]);
        for w in line.windows(2) {
            next.push(w[0] + (w[1] - w[0]) * 0.25);
            next.push(w[0] + (w[1] - w[0]) * 0.75);
        }
        next.push(line[line.len() - 1]);
        line = next;
    }
    line
}

fn paint_shape(p: &Painter, s: &DrawnShape) {
    let stroke = egui::Stroke::new(s.width, s.colour);
    let r = Rect::from_two_pos(s.from, s.to);
    match s.kind {
        ShapeKind::Rect => {
            p.rect_stroke(r, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
        }
        ShapeKind::Ellipse => {
            p.add(Shape::ellipse_stroke(r.center(), r.size() * 0.5, stroke));
        }
        ShapeKind::Line | ShapeKind::Arrow => {
            for o in s.outlines() {
                p.add(Shape::line(o, stroke));
            }
        }
    }
}

impl DrawnShape {
    /// The polylines the shape is drawn along (also what the eraser tests against).
    pub fn outlines(&self) -> Vec<Vec<Pos2>> {
        let r = Rect::from_two_pos(self.from, self.to);
        match self.kind {
            ShapeKind::Rect => vec![vec![r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()]],
            ShapeKind::Ellipse => {
                let (c, h) = (r.center(), r.size() * 0.5);
                let n = ((h.x.max(h.y) * 0.5) as usize).clamp(48, 160);
                vec![
                    (0..=n)
                        .map(|i| {
                            let t = i as f32 / n as f32 * std::f32::consts::TAU;
                            c + vec2(h.x * t.cos(), h.y * t.sin())
                        })
                        .collect(),
                ]
            }
            ShapeKind::Line => vec![vec![self.from, self.to]],
            ShapeKind::Arrow => {
                let v = self.to - self.from;
                let len = v.length();
                if len < 1.0 {
                    return vec![vec![self.from, self.to]];
                }
                let dir = v / len;
                let head = (self.width * 3.0 + 8.0).min(len * 0.5);
                let wing = |a: f32| self.to - egui::emath::Rot2::from_angle(a) * dir * head;
                vec![vec![self.from, self.to], vec![wing(0.5), self.to, wing(-0.5)]]
            }
        }
    }
}

fn dist_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let l2 = ab.length_sq();
    if l2 <= f32::EPSILON {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

/// The parts of a polyline outside the circle (centre `c`, radius `r`), each a separate run.
/// Long segments are subdivided so a gap is cut even when no sampled point fell inside.
fn split_outside(points: &[Pos2], c: Pos2, r: f32) -> Vec<Vec<Pos2>> {
    let mut dense: Vec<Pos2> = vec![];
    for (i, &a) in points.iter().enumerate() {
        dense.push(a);
        if let Some(&b) = points.get(i + 1) {
            let n = (a.distance(b) / 3.0).ceil() as usize;
            for k in 1..n {
                dense.push(a.lerp(b, k as f32 / n as f32));
            }
        }
    }
    let mut runs: Vec<Vec<Pos2>> = vec![];
    let mut cur: Vec<Pos2> = vec![];
    for q in dense {
        if q.distance(c) > r {
            cur.push(q);
        } else if !cur.is_empty() {
            runs.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        runs.push(cur);
    }
    runs
}

fn near_polyline(points: &[Pos2], p: Pos2, r: f32) -> bool {
    match points {
        [] => false,
        [only] => only.distance(p) <= r,
        _ => points.windows(2).any(|w| dist_to_segment(p, w[0], w[1]) <= r),
    }
}

fn nearest_edge(full: Rect, p: Pos2) -> Edge {
    let d = [(p.y - full.min.y, Edge::Top), (full.max.y - p.y, Edge::Bottom), (p.x - full.min.x, Edge::Left), (full.max.x - p.x, Edge::Right)];
    d.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Edge::Bottom, |e| e.1)
}

fn along_edge(full: Rect, edge: Edge, p: Pos2) -> f32 {
    let f = match edge {
        Edge::Top | Edge::Bottom => (p.x - full.min.x) / full.width().max(1.0),
        Edge::Left | Edge::Right => (p.y - full.min.y) / full.height().max(1.0),
    };
    f.clamp(0.08, 0.92)
}

fn palette_anchor(full: Rect, edge: Edge, along: f32) -> (Pos2, Align2) {
    let x = full.min.x + full.width() * along;
    let y = full.min.y + full.height() * along;
    match edge {
        Edge::Bottom => (pos2(x, full.max.y - PALETTE_MARGIN), Align2::CENTER_BOTTOM),
        Edge::Top => (pos2(x, full.min.y + PALETTE_MARGIN), Align2::CENTER_TOP),
        Edge::Left => (pos2(full.min.x + PALETTE_MARGIN, y), Align2::LEFT_CENTER),
        Edge::Right => (pos2(full.max.x - PALETTE_MARGIN, y), Align2::RIGHT_CENTER),
    }
}

/// A digit takes this fraction of the type size across, so the numbers never shift as they change.
const DIGIT_CELL: f32 = 0.62;
const COLON_CELL: f32 = 0.34;
/// With this long left the digits turn amber, and red from `TIMER_RED_SECS`.
const TIMER_AMBER_SECS: f64 = 30.0;
const TIMER_RED_SECS: f64 = 10.0;

fn cell_width(c: char, size: f32) -> f32 {
    if c == ':' { size * COLON_CELL } else { size * DIGIT_CELL }
}

fn run_width(text: &str, size: f32) -> f32 {
    text.chars().map(|c| cell_width(c, size)).sum()
}

/// Draw `text` with every character in a fixed-width cell, so `:` and `1` take their place and
/// the line cannot wrap or wobble.
fn paint_cells(p: &Painter, left_top: Pos2, text: &str, size: f32, colour: Color32) {
    let mut x = left_top.x;
    for c in text.chars() {
        let w = cell_width(c, size);
        p.text(pos2(x + w / 2.0, left_top.y + size / 2.0), Align2::CENTER_CENTER, c.to_string(), crate::theme::bold(size), colour);
        x += w;
    }
}

/// The digits' colour: white, then amber for the last half minute, then red for the last ten
/// seconds, so a class sees time running out without reading the numbers.
pub fn timer_ink(remaining: f64, running: bool) -> Color32 {
    if !running {
        Color32::WHITE
    } else if remaining <= TIMER_RED_SECS {
        Color32::from_rgb(255, 99, 99)
    } else if remaining <= TIMER_AMBER_SECS {
        Color32::from_rgb(255, 196, 64)
    } else {
        Color32::WHITE
    }
}

/// How big the running digits are for a screen of this height: readable from the back of a room.
pub fn timer_digit_size(screen_height: f32) -> f32 {
    (screen_height * 0.16).clamp(72.0, 200.0)
}

/// The digit size for `label` on this screen: as large as `timer_digit_size` allows, but never wider
/// than the screen (a phone held upright is far narrower than it is tall).
fn timer_digit_fit(full: Rect, label: &str) -> f32 {
    let beside = if crate::maths::app::is_compact(full.width()) { 90.0 } else { 0.0 };
    let room = (full.width() - beside - 2.0 * 26.0 - 2.0 * PALETTE_MARGIN).max(100.0);
    timer_digit_size(full.height()).min(room / run_width(label, 1.0).max(1.0)).max(28.0)
}

/// A drawn cross: the ✕ glyph is missing from the bundled fonts and shows as an empty box.
fn close_button(ui: &mut Ui) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(TOUCH_TARGET, TOUCH_TARGET), Sense::click());
    let fill = if resp.hovered() { RAISED_HOVER } else { RAISED };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    let (c, k) = (r.center(), 8.0);
    let s = egui::Stroke::new(2.5, Color32::WHITE);
    ui.painter().line_segment([c + vec2(-k, -k), c + vec2(k, k)], s);
    ui.painter().line_segment([c + vec2(-k, k), c + vec2(k, -k)], s);
    resp
}

/// A small `−` or `+` button that makes the running digits smaller or bigger.
fn size_button(ui: &mut Ui, grow: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(TOUCH_TARGET, TOUCH_TARGET), Sense::click());
    let fill = if resp.hovered() { RAISED_HOVER } else { RAISED };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    let (c, k, s) = (r.center(), 7.0, egui::Stroke::new(2.5, Color32::WHITE));
    ui.painter().line_segment([c + vec2(-k, 0.0), c + vec2(k, 0.0)], s);
    if grow {
        ui.painter().line_segment([c + vec2(0.0, -k), c + vec2(0.0, k)], s);
    }
    let name = if grow { "Bigger digits" } else { "Smaller digits" };
    resp.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp
}

fn timer_button(ui: &mut Ui, text: &str, fill: Color32, width: f32) -> Response {
    ui.add(egui::Button::new(egui::RichText::new(text).size(18.0).strong().color(Color32::WHITE)).fill(fill).min_size(vec2(width, TOUCH_TARGET)))
}

/// A floating timer. Returns whether it was dismissed, and where it is.
///
/// Setting: `HH:MM:SS` with an arrow above and below each pair, 1/2/5/10 minute shortcuts and a
/// big Start. Running: nearly only digits, as large as the screen allows; tap them to pause. The
/// buttons recede while it runs and come back when the pointer is over it or it is paused.
fn timer_widget(ctx: &egui::Context, t: &mut Timer, index: usize, full: Rect, now: f64) -> (bool, Rect) {
    let mut remove = false;
    let mut start = false;
    let flash = t.expired && (now * 2.0) as i64 % 2 == 0;
    let fill = if flash { Color32::from_rgb(214, 48, 52) } else { INK };
    let setting = t.setup.is_some();
    let compact = crate::maths::app::is_compact(full.width());
    // On a phone the toolbar takes the left edge, so the card opens beside it and fits what is left.
    let beside_palette = if compact { 90.0 } else { 0.0 };
    let pad_x: i8 = if compact { 12 } else { 26 };
    let dial_room = (full.width() - beside_palette - 2.0 * f32::from(pad_x) - 8.0).max(120.0);
    let size = if setting { 52.0f32.min(dial_room / run_width("00:00:00", 1.0)) } else { (timer_digit_fit(full, &t.label()) * t.scale).max(18.0) };
    // A small timer gets a snug card.
    let pad_y = (16.0 * t.scale.clamp(0.5, 1.0)) as i8;
    let small = !setting && t.scale < 0.6;
    let id = Id::unique(("teacher_timer", t.id));
    let last_rect: Option<Rect> = ctx.data(|d| d.get_temp(id.with("rect")));
    let hovered = last_rect.zip(ctx.pointer_hover_pos()).is_some_and(|(r, p)| r.expand(8.0).contains(p));
    let digits_w = run_width("00:00:00", size.min(52.0)).max(run_width("00:00", size));
    let out = egui::Area::new(id)
        .order(Order::Foreground)
        .default_pos(pos2(
            if compact { full.min.x + beside_palette } else { full.center().x - digits_w / 2.0 - 24.0 },
            full.min.y + 24.0 + index as f32 * 90.0,
        ))
        .movable(true)
        .constrain(true)
        .show(ctx, |ui| {
            let framed = egui::Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(if small { 18 } else { SURFACE_RADIUS }))
                .inner_margin(Margin::symmetric(pad_x, pad_y))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if setting {
                        let mut set = t.setup.unwrap_or_default();
                        timer_dials(ui, &mut set, size);
                        ui.horizontal(|ui| {
                            for mins in TIMER_QUICK_MINS {
                                let on = set == [0, mins, 0];
                                let fill = if on { ACCENT } else { RAISED };
                                if timer_button(ui, &format!("{mins}"), fill, if compact { TOUCH_TARGET - 4.0 } else { TOUCH_TARGET + 6.0 })
                                    .on_hover_text(format!("{mins} minute(s)"))
                                    .clicked()
                                {
                                    set = [0, mins, 0];
                                }
                            }
                            ui.label(egui::RichText::new("min").size(16.0).color(Color32::from_gray(200)));
                        });
                        t.setup = Some(set);
                        ui.horizontal(|ui| {
                            let go = egui::Button::new(egui::RichText::new("Start").size(22.0).strong().color(Color32::WHITE))
                                .fill(SUCCESS)
                                .min_size(vec2(if compact { 120.0 } else { 150.0 }, 52.0));
                            if ui.add_enabled(set != [0, 0, 0], go).clicked() {
                                start = true;
                            }
                            if close_button(ui).on_hover_text("Dismiss").clicked() {
                                remove = true;
                            }
                        });
                    } else {
                        let text = t.label();
                        let (r, resp) = ui.allocate_exact_size(vec2(run_width(&text, size), size * 1.15), Sense::click());
                        paint_cells(ui.painter(), r.left_top(), &text, size, timer_ink(t.remaining, t.running));
                        if resp.on_hover_text("Tap to pause or resume").clicked() {
                            t.toggle();
                        }
                        if !t.running || hovered {
                            ui.horizontal(|ui| {
                                let (label, fill) = if t.running { ("Pause", RAISED) } else { ("Resume", SUCCESS) };
                                if timer_button(ui, label, fill, if small { 84.0 } else { 110.0 }).clicked() {
                                    t.toggle();
                                }
                                if timer_button(ui, "Reset", RAISED, if small { 72.0 } else { 96.0 })
                                    .on_hover_text("Back to setting the time")
                                    .clicked()
                                {
                                    t.reset();
                                    t.begin_setup();
                                }
                                if size_button(ui, false).on_hover_text("Smaller digits").clicked() {
                                    t.resize(1.0 / TIMER_SCALE_STEP);
                                }
                                if size_button(ui, true).on_hover_text("Bigger digits").clicked() {
                                    t.resize(TIMER_SCALE_STEP);
                                }
                                if close_button(ui).on_hover_text("Dismiss").clicked() {
                                    remove = true;
                                }
                            });
                        }
                    }
                });
            // Drag the corner to size the digits to the room; it shows with the buttons.
            if !setting && (hovered || !t.running) {
                let rect = framed.response.rect;
                let corner = Rect::from_min_size(rect.max - vec2(34.0, 34.0), vec2(34.0, 34.0));
                let grab = ui.interact(corner, id.with("grow"), Sense::drag()).on_hover_text("Drag to resize the timer");
                let ink = if grab.hovered() || grab.dragged() { Color32::WHITE } else { Color32::from_white_alpha(120) };
                for k in [8.0, 14.0, 20.0] {
                    ui.painter().line_segment([rect.max - vec2(k, 8.0), rect.max - vec2(8.0, k)], egui::Stroke::new(2.0, ink));
                }
                if grab.dragged() {
                    let d = grab.drag_delta();
                    t.resize(1.0 + (d.x + d.y) * 0.5 / rect.width().max(80.0));
                }
            }
        });
    ctx.data_mut(|d| d.insert_temp(id.with("rect"), out.response.rect));
    if start {
        t.start_from_setup();
    }
    (remove, out.response.rect)
}

/// `HH:MM:SS` for setting: each pair has a large up arrow above and down arrow below.
fn timer_dials(ui: &mut Ui, set: &mut [u32; 3], size: f32) {
    let pair_w = size * DIGIT_CELL * 2.0;
    let arrow = |ui: &mut Ui, up: bool| -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(pair_w, 34.0), Sense::click());
        let col = if resp.hovered() { Color32::WHITE } else { Color32::from_gray(190) };
        let (c, s) = (r.center(), 8.0);
        let d = if up { -1.0 } else { 1.0 };
        ui.painter().add(Shape::line(
            vec![pos2(c.x - s, c.y - s * 0.5 * d), pos2(c.x, c.y + s * 0.5 * d), pos2(c.x + s, c.y - s * 0.5 * d)],
            egui::Stroke::new(3.0, col),
        ));
        resp.clicked()
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for i in 0..3 {
            if i > 0 {
                let (r, _) = ui.allocate_exact_size(vec2(size * COLON_CELL, 34.0 + size * 1.15 + 34.0), Sense::hover());
                let y = r.min.y + 34.0;
                paint_cells(ui.painter(), pos2(r.min.x, y), ":", size, Color32::WHITE);
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if arrow(ui, true) {
                    nudge(set, i, 1);
                }
                let (r, _) = ui.allocate_exact_size(vec2(pair_w, size * 1.15), Sense::hover());
                paint_cells(ui.painter(), r.left_top(), &format!("{:02}", set.get(i).copied().unwrap_or(0)), size, Color32::WHITE);
                if arrow(ui, false) {
                    nudge(set, i, -1);
                }
            });
        }
    });
}

/// A short system sound when a timer ends. macOS only (no audio dependency); elsewhere the
/// timer's red flash is the signal.
fn beep() {
    #[cfg(target_os = "macos")]
    if let Ok(mut child) = std::process::Command::new("afplay").arg("/System/Library/Sounds/Glass.aiff").spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn stroke(o: &mut TeacherOverlay, pts: &[(f32, f32)]) {
        let mut s = o.new_stroke(pos2(pts[0].0, pts[0].1));
        s.points = pts.iter().map(|p| pos2(p.0, p.1)).collect();
        o.strokes.push(s);
    }

    fn shape(o: &mut TeacherOverlay, kind: ShapeKind, a: (f32, f32), b: (f32, f32)) {
        o.shape_kind = kind;
        let mut s = o.new_shape(pos2(a.0, a.1));
        s.to = pos2(b.0, b.1);
        o.shapes.push(s);
    }

    #[test]
    fn clear_removes_all_strokes_and_shapes() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 0.0), (10.0, 10.0)]);
        shape(&mut o, ShapeKind::Rect, (0.0, 0.0), (50.0, 50.0));
        o.add_timer();
        o.clear();
        assert!(o.strokes.is_empty() && o.shapes.is_empty());
        assert_eq!(o.timers.len(), 1, "clear leaves timers alone");
    }

    #[test]
    fn undo_removes_only_the_last_stroke() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 0.0), (1.0, 1.0)]);
        stroke(&mut o, &[(5.0, 5.0), (6.0, 6.0)]);
        stroke(&mut o, &[(9.0, 9.0), (9.5, 9.5)]);
        o.undo();
        assert_eq!(o.strokes.len(), 2);
        assert_eq!(o.strokes[1].points[0], pos2(5.0, 5.0));
        o.undo();
        o.undo();
        o.undo();
        assert!(o.strokes.is_empty(), "undo on nothing is harmless");
    }

    #[test]
    fn undo_takes_the_newest_of_strokes_and_shapes() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 0.0), (1.0, 1.0)]);
        shape(&mut o, ShapeKind::Line, (0.0, 0.0), (30.0, 30.0));
        o.undo();
        assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
        shape(&mut o, ShapeKind::Line, (0.0, 0.0), (30.0, 30.0));
        stroke(&mut o, &[(2.0, 2.0), (3.0, 3.0)]);
        o.undo();
        assert_eq!((o.strokes.len(), o.shapes.len()), (1, 1));
    }

    #[test]
    fn timer_digits_fit_a_phone_held_upright_and_stay_big_on_a_wide_screen() {
        let phone = Rect::from_min_size(Pos2::ZERO, vec2(390.0, 700.0));
        let wide = Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0));
        for label in ["00:09", "04:04", "1:02:03"] {
            let size = timer_digit_fit(phone, label);
            assert!(run_width(label, size) + 52.0 + 90.0 <= phone.width(), "{label} fits a 390 pt wide screen");
        }
        assert_eq!(timer_digit_fit(wide, "04:04"), timer_digit_size(1080.0));
    }

    #[test]
    fn timer_counts_down_and_fires_once_at_zero() {
        let mut t = Timer::new(1, 3.0);
        let fired = Cell::new(0);
        t.tick(1.0, || fired.set(fired.get() + 1));
        assert_eq!(t.label(), "00:03", "a stopped timer does not run");
        t.toggle();
        t.tick(1.0, || fired.set(fired.get() + 1));
        assert_eq!(t.label(), "00:02");
        t.tick(2.5, || fired.set(fired.get() + 1));
        assert_eq!((t.remaining, t.expired, t.running, fired.get()), (0.0, true, false, 1));
        t.tick(5.0, || fired.set(fired.get() + 1));
        assert_eq!(fired.get(), 1, "fires once");
        t.toggle();
        assert_eq!((t.remaining, t.expired, t.running), (3.0, false, true), "starting an expired timer restarts it");
    }

    #[test]
    fn overlay_ticks_every_timer_from_the_clock() {
        let mut o = TeacherOverlay::new();
        o.add_timer();
        o.add_timer();
        o.timers[0].set_duration(2.0);
        o.timers[0].toggle();
        let n = Cell::new(0);
        o.tick_timers(10.0, || n.set(n.get() + 1));
        o.tick_timers(12.5, || n.set(n.get() + 1));
        assert_eq!(n.get(), 1);
        assert!(o.timers[0].expired && !o.timers[1].expired);
    }

    #[test]
    fn a_new_timer_opens_its_dials_on_the_five_minute_quick_setting() {
        let mut o = TeacherOverlay::new();
        o.add_timer();
        assert_eq!(o.timers[0].setup, Some([0, 5, 0]));
        assert!(!o.timers[0].running);
    }

    #[test]
    fn starting_from_the_dials_sets_the_time_and_runs() {
        let mut t = Timer::new(1, 300.0);
        t.setup = Some([1, 2, 3]);
        t.start_from_setup();
        assert_eq!((t.duration, t.running, t.setup), (3723.0, true, None));
        assert_eq!(t.label(), "1:02:03");
    }

    #[test]
    fn dials_at_zero_do_not_start() {
        let mut t = Timer::new(1, 300.0);
        t.setup = Some([0, 0, 0]);
        t.start_from_setup();
        assert!(!t.running && t.setup.is_some());
    }

    #[test]
    fn clicking_the_time_reopens_the_dials_on_the_current_duration() {
        let mut t = Timer::new(1, 90.0);
        t.begin_setup();
        assert_eq!(t.setup, Some([0, 1, 30]));
    }

    #[test]
    fn the_arrows_step_a_field_and_wrap_without_carrying() {
        let mut set = [0, 59, 0];
        nudge(&mut set, 1, 1);
        assert_eq!(set, [0, 0, 0], "59 minutes up is 00, hours untouched");
        nudge(&mut set, 2, -1);
        assert_eq!(set, [0, 0, 59]);
        nudge(&mut set, 0, -1);
        assert_eq!(set, [23, 0, 59]);
        nudge(&mut set, 0, 1);
        assert_eq!(set, [0, 0, 59]);
    }

    #[test]
    fn reset_goes_back_to_the_dials_on_the_full_time() {
        let mut t = Timer::new(1, 120.0);
        t.setup = None;
        t.running = true;
        t.remaining = 30.0;
        t.reset();
        t.begin_setup();
        assert_eq!((t.running, t.remaining, t.setup), (false, 120.0, Some([0, 2, 0])));
    }

    #[test]
    fn the_palette_starts_put_away() {
        assert!(!TeacherOverlay::new().palette_open);
    }

    #[test]
    fn eraser_removes_what_it_touches_and_keeps_the_rest() {
        let mut o = TeacherOverlay::new();
        o.erase_mode = EraseMode::Stroke;
        stroke(&mut o, &[(100.0, 100.0), (200.0, 100.0)]);
        stroke(&mut o, &[(100.0, 400.0), (200.0, 400.0)]);
        shape(&mut o, ShapeKind::Rect, (500.0, 500.0), (600.0, 600.0));
        o.erase_at(pos2(150.0, 115.0));
        assert_eq!(o.strokes.len(), 1);
        assert_eq!(o.strokes[0].points[0].y, 400.0);
        o.erase_at(pos2(550.0, 500.0));
        assert!(o.shapes.is_empty());
        o.erase_at(pos2(150.0, 430.0));
        assert!(o.strokes.len() == 1, "more than 20 points away is safe");
    }

    #[test]
    fn the_eraser_defaults_to_pixel_mode() {
        assert_eq!(TeacherOverlay::new().erase_mode, EraseMode::Pixel);
    }

    #[test]
    fn pixel_eraser_cuts_a_gap_and_leaves_the_rest_of_the_stroke() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 100.0), (300.0, 100.0)]);
        o.erase_at(pos2(150.0, 100.0));
        assert_eq!(o.strokes.len(), 2, "split in two, even though no sampled point was under the eraser");
        let (a, b) = (&o.strokes[0].points, &o.strokes[1].points);
        assert!(a.iter().all(|p| p.x < 150.0 - ERASER_RADIUS + 0.5));
        assert!(b.iter().all(|p| p.x > 150.0 + ERASER_RADIUS - 0.5));
        assert!(a.first().is_some_and(|p| p.x == 0.0) && b.last().is_some_and(|p| p.x == 300.0));
    }

    #[test]
    fn pixel_eraser_takes_a_bite_out_of_a_shape() {
        let mut o = TeacherOverlay::new();
        shape(&mut o, ShapeKind::Rect, (100.0, 100.0), (300.0, 300.0));
        o.erase_at(pos2(200.0, 100.0));
        assert!(o.shapes.is_empty());
        assert!(!o.strokes.is_empty());
        assert!(o.strokes.iter().all(|s| s.points.iter().all(|p| p.distance(pos2(200.0, 100.0)) > ERASER_RADIUS)));
        assert!(o.strokes.iter().any(|s| s.points.iter().any(|p| p.y == 300.0)), "the far side is untouched");
    }

    #[test]
    fn a_palm_wipe_rubs_out_ink_along_its_path_with_any_tool() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 100.0), (600.0, 100.0)]);
        stroke(&mut o, &[(0.0, 500.0), (600.0, 500.0)]);
        o.palm_wipe(Some(pos2(100.0, 100.0)));
        o.palm_wipe(Some(pos2(500.0, 100.0)));
        o.palm_wipe(None);
        assert!(o.strokes.iter().all(|s| s.points.iter().all(|p| p.y == 500.0 || p.x < 31.0 || p.x > 569.0)));
        assert!(o.strokes.iter().any(|s| s.points.iter().any(|p| p.y == 500.0)), "ink away from the hand stays");
    }

    #[test]
    fn slide_change_clears_marks_but_keeps_timers() {
        let mut o = TeacherOverlay::new();
        stroke(&mut o, &[(0.0, 0.0), (1.0, 1.0)]);
        o.add_timer();
        o.set_tool(Tool::Revealer);
        o.on_slide_change(0);
        o.on_slide_change(1);
        assert!(o.strokes.is_empty() && o.revealer.is_none());
        assert_eq!(o.timers.len(), 1);
    }

    #[test]
    fn marks_stay_on_their_slide_and_return_when_you_go_back() {
        let mut o = TeacherOverlay::new();
        o.on_slide_change(0);
        stroke(&mut o, &[(0.0, 0.0), (1.0, 1.0)]);
        o.on_slide_change(1);
        assert!(o.strokes.is_empty());
        stroke(&mut o, &[(2.0, 2.0), (3.0, 3.0)]);
        stroke(&mut o, &[(4.0, 4.0), (5.0, 5.0)]);
        o.on_slide_change(0);
        assert_eq!(o.strokes.len(), 1);
        o.on_slide_change(1);
        assert_eq!(o.strokes.len(), 2);
    }

    #[test]
    fn keep_setting_holds_marks_and_revealer_across_slides() {
        let mut o = TeacherOverlay::new();
        o.keep_on_advance = true;
        stroke(&mut o, &[(0.0, 0.0), (1.0, 1.0)]);
        o.set_tool(Tool::Revealer);
        o.on_slide_change(0);
        o.on_slide_change(1);
        assert_eq!(o.strokes.len(), 1);
        assert!(o.revealer.is_some());
    }

    #[test]
    fn revealer_edge_follows_the_pointer_from_each_side() {
        let full = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 500.0));
        let mut r = Revealer { from: Edge::Bottom, cover: 1.0 };
        r.drag_to(full, pos2(10.0, 125.0));
        assert!((r.cover - 0.75).abs() < 1e-6);
        assert_eq!(r.shade(full), Rect::from_min_max(pos2(0.0, 125.0), pos2(1000.0, 500.0)));
        let mut r = Revealer { from: Edge::Left, cover: 0.0 };
        r.drag_to(full, pos2(250.0, 0.0));
        assert!((r.cover - 0.25).abs() < 1e-6);
        r.drag_to(full, pos2(5000.0, 0.0));
        assert_eq!(r.cover, 1.0);
        r.drag_to(full, pos2(-50.0, 0.0));
        assert_eq!(r.cover, 0.0);
    }

    #[test]
    fn revealer_tool_toggles_and_remembers_the_side() {
        let mut o = TeacherOverlay::new();
        o.set_reveal_from(Edge::Top);
        o.set_tool(Tool::Revealer);
        assert_eq!(o.revealer, Some(Revealer { from: Edge::Top, cover: 1.0 }));
        o.revealer.as_mut().unwrap().cover = 0.4;
        o.set_reveal_from(Edge::Left);
        assert_eq!(o.revealer, Some(Revealer { from: Edge::Left, cover: 0.4 }));
        o.set_tool(Tool::Revealer);
        assert!(o.revealer.is_none() && o.tool == Tool::Pointer);
    }

    #[test]
    fn palette_snaps_to_the_nearest_edge() {
        let full = Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 600.0));
        assert_eq!(nearest_edge(full, pos2(500.0, 590.0)), Edge::Bottom);
        assert_eq!(nearest_edge(full, pos2(500.0, 10.0)), Edge::Top);
        assert_eq!(nearest_edge(full, pos2(8.0, 300.0)), Edge::Left);
        assert_eq!(nearest_edge(full, pos2(990.0, 300.0)), Edge::Right);
        assert_eq!(along_edge(full, Edge::Left, pos2(0.0, 300.0)), 0.5);
        assert_eq!(along_edge(full, Edge::Bottom, pos2(0.0, 0.0)), 0.08);
    }

    #[test]
    fn arrow_has_a_head_and_a_shaft() {
        let mut o = TeacherOverlay::new();
        shape(&mut o, ShapeKind::Arrow, (0.0, 0.0), (100.0, 0.0));
        let out = o.shapes[0].outlines();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1][1], pos2(100.0, 0.0));
        assert!(out[1][0].x < 100.0 && out[1][2].x < 100.0 && out[1][0].y * out[1][2].y < 0.0);
    }

    #[test]
    fn the_wheel_and_pointer_belong_to_the_overlay_only_when_a_tool_is_on() {
        let mut o = TeacherOverlay::new();
        assert!(!o.wants_pointer(Some(pos2(5.0, 5.0))) && !o.owns_wheel());
        o.set_tool(Tool::Pen);
        assert!(o.wants_pointer(None) && o.owns_wheel());
        assert_eq!(o.strokes.len(), 0);
    }

    #[test]
    fn smoothing_keeps_the_ends_and_rounds_the_corners() {
        let corner = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0)];
        let line = smooth(&corner);
        assert_eq!((line[0], line[line.len() - 1]), (corner[0], corner[2]));
        assert!(line.len() > corner.len());
        // The sharp corner point itself is cut off.
        assert!(!line.contains(&pos2(100.0, 0.0)));
        // Few points and a very long stroke are both fine.
        assert_eq!(smooth(&corner[..2]).len(), 2);
        let long: Vec<Pos2> = (0..5000).map(|i| pos2(i as f32, (i % 7) as f32)).collect();
        let s = smooth(&long);
        assert!(s.len() < 3000 && s[s.len() - 1] == long[4999]);
    }

    #[test]
    fn pen_widths_are_thin_enough_for_a_big_board() {
        // "Medium" is under 0.4% of the slide's height: about 4 mm on a 100-inch board (1.25 m of
        // picture), a pen rather than a marker. It was 0.62% (7.7 mm) before.
        let share = |w: f32| w / INK_REFERENCE_HEIGHT;
        assert!(share(WIDTHS[1].1) < 0.004, "medium is {:.4} of the slide", share(WIDTHS[1].1));
        assert!((share(WIDTHS[1].1) * SLIDE_HEIGHT_PT - 1.75).abs() < 1e-4, "medium is 1.75 points on a 540-point slide");
        assert!(WIDTHS[0].1 < WIDTHS[1].1 && WIDTHS[1].1 < WIDTHS[2].1);
    }

    #[test]
    fn highlighter_strokes_are_translucent_and_wide() {
        let mut o = TeacherOverlay::new();
        o.set_tool(Tool::Highlighter);
        let s = o.new_stroke(pos2(0.0, 0.0));
        assert!(s.is_highlight && s.width == HIGHLIGHT_WIDTH && s.colour.a() == 60);
        o.set_tool(Tool::Pen);
        let s = o.new_stroke(pos2(0.0, 0.0));
        assert!(!s.is_highlight && s.width == WIDTHS[1].1 && s.colour == PEN_COLOURS[0].1);
    }
}
