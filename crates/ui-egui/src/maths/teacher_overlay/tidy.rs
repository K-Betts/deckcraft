//! "Tidy writing" on the board: pen handwriting the recogniser is sure of becomes typed text.
//! Nothing is thrown away: each [`TextMark`] keeps the strokes it replaced, so one Undo puts the
//! handwriting back exactly as it was. Anything doubtful stays as ink.

use std::collections::BTreeSet;

use egui::{Align2, Color32, Context, CornerRadius, FontId, LayerId, Painter, Pos2, Rect, pos2, vec2};

use super::{INK, ShapeKind, Stroke, TeacherOverlay};
use crate::maths::ink_layout::{self as layout, Piece};
use crate::maths::ink_profile::{Profile, clean_stroke};
use crate::maths::ink_recogniser::{MAX_INK_STROKES, Tidied, tidy};

/// How long the message after a tidy stays up.
const NOTICE_SECS: f64 = 3.5;
/// The font size glyphs are measured at.
const PROBE_SIZE: f32 = 100.0;
/// Type sizes are kept within what the font atlas can draw.
const TEXT_SIZE: (f32, f32) = (6.0, 600.0);
/// Typed text may run this much wider or taller than the writing it replaces before it is made
/// smaller (a font's small letters are taller than most handwritten ones), and is never made
/// smaller than this share of the writing's height.
const WIDTH_SLACK: f32 = 1.15;
const HEIGHT_SLACK: f32 = 1.1;
const MIN_SHRINK: f32 = 0.75;
/// A drawn line this flat (rise over run) may be the bar of a fraction.
const FLAT_LINE: f32 = 0.3;

/// Whether "Tidy writing" can be used.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum TidyReady {
    Ready,
    /// There is no handwriting profile yet.
    #[default]
    Untrained,
    /// The stored profile cannot be read.
    Locked,
}

impl TidyReady {
    pub(crate) fn of(handwriting: &crate::maths::handwriting::Handwriting) -> Self {
        if handwriting.is_locked() {
            TidyReady::Locked
        } else if handwriting.profile().is_empty() {
            TidyReady::Untrained
        } else {
            TidyReady::Ready
        }
    }

    pub(super) fn tip(self) -> &'static str {
        match self {
            TidyReady::Ready => "Turn pen writing into typed text. Undo brings your writing back.",
            TidyReady::Untrained => "Train my handwriting first, then this turns your writing into typed text.",
            TidyReady::Locked => "The saved handwriting can't be read. See Train my handwriting.",
        }
    }
}

/// A line of typed text standing in for handwriting.
#[derive(Clone, Debug, PartialEq)]
pub struct TextMark {
    pub text: String,
    pub colour: Color32,
    /// What the text covers, with the writing it replaced: the eraser tests against this.
    pub area: Rect,
    /// Where the laid-out text is drawn from, and its font size.
    pub pos: Pos2,
    pub size: f32,
    /// The handwriting this replaced, for Undo.
    pub(super) strokes: Vec<Stroke>,
    /// Shared by everything one press of the button made, so one Undo takes it all back.
    pub(super) seq: u64,
}

fn is_writing(s: &Stroke) -> bool {
    !s.is_highlight && !s.from_shape
}

fn counted(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl TeacherOverlay {
    /// Replace the pen writing on this board that can be read with confidence by typed text.
    /// Highlighter and tidied shapes are never touched, and text already made is left alone.
    pub fn tidy_writing(&mut self, ctx: &Context, profile: &Profile, now: f64) {
        if self.draft.is_some() || profile.is_empty() {
            return;
        }
        let message = self.tidy_now(ctx, profile);
        self.notice = Some((message, now + NOTICE_SECS));
        ctx.request_repaint();
    }

    fn tidy_now(&mut self, ctx: &Context, profile: &Profile) -> String {
        // Positions in `self.strokes` of the strokes handed to the recogniser.
        let places: Vec<usize> = self.strokes.iter().enumerate().filter(|(_, s)| is_writing(s)).map(|(i, _)| i).collect();
        if places.is_empty() {
            return "No pen writing to tidy".into();
        }
        if places.len() > MAX_INK_STROKES {
            return "Too much writing to tidy at once: rub some out first".into();
        }
        let ink: Vec<Vec<Pos2>> = places.iter().filter_map(|&i| self.strokes.get(i)).map(|s| s.points.clone()).collect();
        let found = tidy(&ink, profile, self.ink_scale).lines;
        let found = self.veto(found, &ink, profile);

        let painter = ctx.layer_painter(LayerId::background());
        let seq = self.seq + 1;
        let mut gone = BTreeSet::new();
        let mut made = vec![];
        for line in &found {
            let strokes: Vec<(usize, &Stroke)> =
                line.stroke_indices.iter().filter_map(|&i| places.get(i)).filter_map(|&at| Some((at, self.strokes.get(at)?))).collect();
            // Two colours in one line mean something; typed text in one would lose it.
            let Some(colour) = strokes.first().map(|(_, s)| s.colour) else { continue };
            if strokes.len() != line.stroke_indices.len() || strokes.iter().any(|(_, s)| s.colour != colour) {
                continue;
            }
            gone.extend(strokes.iter().map(|(at, _)| *at));
            made.push(typed(&painter, line, colour, strokes.iter().map(|(_, s)| (*s).clone()).collect(), seq));
        }
        let left = places.len() - gone.len();
        if made.is_empty() {
            return format!("Nothing to tidy: left {} as written", counted(left, "stroke"));
        }
        self.seq = seq;
        let mut at = 0;
        self.strokes.retain(|_| {
            let keep = !gone.contains(&at);
            at += 1;
            keep
        });
        let lines = counted(made.len(), "line");
        self.texts.extend(made);
        if left == 0 { format!("Tidied {lines}") } else { format!("Tidied {lines}, left {} as written", counted(left, "stroke")) }
    }

    /// Drop lines that only look safe because of what the recogniser was not shown: writing
    /// raised beside (or stacked under) text already tidied, and either side of a drawn
    /// fraction bar.
    fn veto(&self, mut found: Vec<Tidied>, ink: &[Vec<Pos2>], profile: &Profile) -> Vec<Tidied> {
        if found.is_empty() {
            return found;
        }
        if !self.texts.is_empty() {
            // Read again with the replaced writing back in place; newest first if it won't all fit.
            let mut all = ink.to_vec();
            let old = self.texts.iter().rev().flat_map(|t| t.strokes.iter()).map(|s| s.points.clone());
            all.extend(old.take(MAX_INK_STROKES.saturating_sub(ink.len())));
            let safe: BTreeSet<usize> = tidy(&all, profile, self.ink_scale).lines.into_iter().flat_map(|l| l.stroke_indices).collect();
            found.retain(|l| l.stroke_indices.iter().all(|i| safe.contains(i)));
        }
        let bars: Vec<Vec<Pos2>> = self
            .shapes
            .iter()
            .filter(|s| s.kind == ShapeKind::Line && (s.to.y - s.from.y).abs() <= FLAT_LINE * (s.to.x - s.from.x).abs())
            .map(|s| vec![s.from, s.from.lerp(s.to, 0.5), s.to])
            .collect();
        if !bars.is_empty() {
            let mut pieces: Vec<Piece> = ink.iter().enumerate().filter_map(|(i, s)| Piece::new(i, &clean_stroke(s))).collect();
            let height = layout::writing_height(&pieces, self.ink_scale);
            pieces.extend(bars.iter().enumerate().filter_map(|(i, s)| Piece::new(ink.len() + i, s)));
            let stacked: BTreeSet<usize> = layout::stacked_strokes(&pieces, height).into_iter().collect();
            found.retain(|l| l.stroke_indices.iter().all(|i| !stacked.contains(i)));
        }
        found
    }

    /// The message after a tidy, near the top of the screen. It takes no touches.
    pub(super) fn paint_notice(&mut self, ctx: &Context, p: &Painter, full: Rect, now: f64) {
        let Some((message, until)) = self.notice.as_ref() else { return };
        if now >= *until {
            self.notice = None;
            return;
        }
        let galley = p.layout(message.clone(), FontId::proportional(18.0), Color32::WHITE, (full.width() - 64.0).max(80.0));
        let card = Align2::CENTER_TOP.anchor_size(pos2(full.center().x, full.min.y + 20.0), galley.size() + vec2(32.0, 20.0));
        p.rect_filled(card, CornerRadius::same(18), INK);
        p.galley(card.min + vec2(16.0, 10.0), galley, Color32::WHITE);
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((until - now).clamp(0.0, NOTICE_SECS)));
    }
}

/// Typed text the height of the writing, sitting on its line and starting where it started.
fn typed(p: &Painter, line: &Tidied, colour: Color32, strokes: Vec<Stroke>, seq: u64) -> TextMark {
    let lay = |text: &str, size: f32| p.layout_no_wrap(text.to_string(), FontId::proportional(size), colour);
    // How tall a capital is, and how far down its foot sits, at the probe size.
    let probe = lay("H", PROBE_SIZE).mesh_bounds;
    let (cap, foot) = if probe.height() > 1.0 && probe.is_finite() { (probe.height(), probe.max.y) } else { (PROBE_SIZE * 0.7, PROBE_SIZE * 0.9) };
    let mut size = (PROBE_SIZE * line.height / cap).clamp(TEXT_SIZE.0, TEXT_SIZE.1);
    let first = lay(&line.text, size).mesh_bounds;
    let fits = |room: f32, drawn: f32| if drawn > room && drawn > 0.0 { room / drawn } else { 1.0 };
    let shrink = fits(line.bbox.width() * WIDTH_SLACK, first.width()).min(fits(line.bbox.height() * HEIGHT_SLACK, first.height()));
    if shrink < 1.0 {
        size = (size * shrink.max(MIN_SHRINK)).max(TEXT_SIZE.0);
    }
    let drawn = lay(&line.text, size).mesh_bounds;
    let pos = pos2(line.bbox.min.x - drawn.min.x, line.baseline - foot * size / PROBE_SIZE);
    TextMark { text: line.text.clone(), colour, area: line.bbox.union(drawn.translate(pos.to_vec2())), pos, size, strokes, seq }
}

pub(super) fn paint_text(p: &Painter, t: &TextMark) {
    let galley = p.layout_no_wrap(t.text.clone(), FontId::proportional(t.size), t.colour);
    p.galley(t.pos, galley, t.colour);
}
