//! Teacher Mode ink as text, so it can be kept on the slide it was drawn on.
//!
//! Marks are drawn in screen points, which differ from one screen to the next. They are stored
//! relative to the slide (0 to 1 across and down, widths and sizes as a fraction of the slide's
//! height) so ink lands in the same place on a laptop and a projector. Text that cannot be read
//! gives no ink, never a panic. Undo history of a mark (the strokes a typed line replaced) is not
//! kept.

use std::collections::BTreeSet;

use egui::{Color32, Pos2, Rect, pos2};
use serde::{Deserialize, Serialize};

use super::{DrawnShape, Parked, ShapeKind, Stroke, TeacherOverlay, TextMark};

const VERSION: u32 = 1;
/// A stroke keeps at most this many points when stored.
const MAX_POINTS: usize = 300;
/// A slide's ink is read back up to this many marks of each kind.
const MAX_MARKS: usize = 2000;

#[derive(Serialize, Deserialize, Default)]
pub(super) struct Stored {
    v: u32,
    #[serde(default)]
    strokes: Vec<StoredStroke>,
    #[serde(default)]
    shapes: Vec<StoredShape>,
    #[serde(default)]
    texts: Vec<StoredText>,
}

#[derive(Serialize, Deserialize)]
struct StoredStroke {
    p: Vec<[f32; 2]>,
    c: [u8; 4],
    w: f32,
    #[serde(default)]
    h: bool,
    #[serde(default)]
    s: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredShape {
    k: String,
    a: [f32; 2],
    b: [f32; 2],
    c: [u8; 4],
    w: f32,
}

#[derive(Serialize, Deserialize)]
struct StoredText {
    t: String,
    c: [u8; 4],
    area: [f32; 4],
    pos: [f32; 2],
    size: f32,
}

fn round(v: f32) -> f32 {
    (v * 10_000.0).round() / 10_000.0
}

fn rgba(c: Color32) -> [u8; 4] {
    c.to_srgba_unmultiplied()
}

fn colour(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn kind_name(k: ShapeKind) -> &'static str {
    match k {
        ShapeKind::Rect => "rect",
        ShapeKind::Ellipse => "ellipse",
        ShapeKind::Line => "line",
        ShapeKind::Arrow => "arrow",
    }
}

fn kind_of(name: &str) -> Option<ShapeKind> {
    Some(match name {
        "rect" => ShapeKind::Rect,
        "ellipse" => ShapeKind::Ellipse,
        "line" => ShapeKind::Line,
        "arrow" => ShapeKind::Arrow,
        _ => return None,
    })
}

/// Whether two sets of marks are the same drawing (the order marks were made in does not count).
fn same_marks(a: &Parked, b: &Parked) -> bool {
    a.strokes.len() == b.strokes.len()
        && a.shapes.len() == b.shapes.len()
        && a.texts.len() == b.texts.len()
        && a.strokes
            .iter()
            .zip(&b.strokes)
            .all(|(x, y)| x.points == y.points && x.colour == y.colour && x.width == y.width && x.is_highlight == y.is_highlight)
        && a.shapes
            .iter()
            .zip(&b.shapes)
            .all(|(x, y)| x.kind == y.kind && x.from == y.from && x.to == y.to && x.colour == y.colour && x.width == y.width)
        && a.texts
            .iter()
            .zip(&b.texts)
            .all(|(x, y)| x.text == y.text && x.pos == y.pos && x.area == y.area && x.size == y.size && x.colour == y.colour)
}

fn is_empty(m: &Parked) -> bool {
    m.strokes.is_empty() && m.shapes.is_empty() && m.texts.is_empty()
}

fn to_text(m: &Parked, r: Rect) -> String {
    let (w, h) = (r.width().max(1.0), r.height().max(1.0));
    let n = |p: Pos2| [round((p.x - r.min.x) / w), round((p.y - r.min.y) / h)];
    let mut s = Stored { v: VERSION, ..Default::default() };
    for k in &m.strokes {
        let step = k.points.len().div_ceil(MAX_POINTS).max(1);
        let mut p: Vec<[f32; 2]> = k.points.iter().step_by(step).map(|&q| n(q)).collect();
        if let Some(&last) = k.points.last() {
            let last = n(last);
            if p.last() != Some(&last) {
                p.push(last);
            }
        }
        s.strokes.push(StoredStroke { p, c: rgba(k.colour), w: round(k.width / h), h: k.is_highlight, s: k.from_shape });
    }
    for d in &m.shapes {
        s.shapes.push(StoredShape { k: kind_name(d.kind).into(), a: n(d.from), b: n(d.to), c: rgba(d.colour), w: round(d.width / h) });
    }
    for t in &m.texts {
        let (a, b) = (n(t.area.min), n(t.area.max));
        s.texts.push(StoredText { t: t.text.clone(), c: rgba(t.colour), area: [a[0], a[1], b[0], b[1]], pos: n(t.pos), size: round(t.size / h) });
    }
    serde_json::to_string(&s).unwrap_or_default()
}

impl TeacherOverlay {
    /// This overlay belongs to the deck with this id: ink is only ever written to that deck.
    pub fn bind_deck(&mut self, uid: u64) {
        self.deck = Some(uid);
    }

    /// The deck this overlay was made for.
    pub fn deck(&self) -> Option<u64> {
        self.deck
    }

    /// The ink a slide of this deck was saved with. Text that does not read as ink is ignored.
    pub fn load_stored(&mut self, slide: usize, text: &str) {
        match serde_json::from_str::<Stored>(text) {
            Ok(s) if s.v == VERSION => {
                self.pending.insert(slide, s);
            }
            _ => {}
        }
        self.apply_pending();
    }

    #[cfg(test)]
    pub fn slide_rect_for_test(&self) -> Option<Rect> {
        self.slide_rect
    }

    /// The show is on slide `index` (a document index). Marks drawn before the first slide change
    /// belong to it.
    pub fn start_on_slide(&mut self, index: usize) {
        if self.slide.is_none() {
            self.slide = Some(index);
            self.apply_pending();
        }
    }

    /// Where the slide is on screen, so ink can be sized and placed by it.
    pub fn set_slide_rect(&mut self, rect: Rect) {
        self.set_slide_height(rect.height());
        if rect.is_positive() && rect.is_finite() {
            self.slide_rect = Some(rect);
            self.apply_pending();
        }
    }

    /// Turn the stored ink into marks, once the slide's place on screen is known.
    fn apply_pending(&mut self) {
        let Some(r) = self.slide_rect else { return };
        let pending = std::mem::take(&mut self.pending);
        for (idx, s) in pending {
            let marks = self.marks_from(&s, r);
            self.loaded
                .insert(idx, Parked { strokes: marks.strokes.clone(), shapes: marks.shapes.clone(), texts: marks.texts.clone(), revealer: None });
            if is_empty(&marks) {
                continue;
            }
            if Some(idx) == self.slide
                && self.whiteboard.is_none()
                && is_empty(&Parked { strokes: self.strokes.clone(), shapes: self.shapes.clone(), texts: self.texts.clone(), revealer: None })
            {
                self.strokes = marks.strokes;
                self.shapes = marks.shapes;
                self.texts = marks.texts;
            } else {
                self.parked.insert(idx, marks);
            }
        }
    }

    fn marks_from(&mut self, s: &Stored, r: Rect) -> Parked {
        let (w, h) = (r.width(), r.height());
        let at = |p: [f32; 2]| pos2(r.min.x + p[0].clamp(-1.0, 2.0) * w, r.min.y + p[1].clamp(-1.0, 2.0) * h);
        let mut out = Parked::default();
        for k in s.strokes.iter().take(MAX_MARKS) {
            if k.p.is_empty() {
                continue;
            }
            let seq = self.next_seq();
            out.strokes.push(Stroke {
                points: k.p.iter().map(|&p| at(p)).collect(),
                colour: colour(k.c),
                width: k.w.clamp(0.0, 1.0) * h,
                is_highlight: k.h,
                from_shape: k.s,
                seq,
            });
        }
        for d in s.shapes.iter().take(MAX_MARKS) {
            let Some(kind) = kind_of(&d.k) else { continue };
            let seq = self.next_seq();
            out.shapes.push(DrawnShape { kind, from: at(d.a), to: at(d.b), colour: colour(d.c), width: d.w.clamp(0.0, 1.0) * h, seq });
        }
        for t in s.texts.iter().take(MAX_MARKS) {
            let seq = self.next_seq();
            out.texts.push(TextMark {
                text: t.t.clone(),
                colour: colour(t.c),
                area: Rect::from_min_max(at([t.area[0], t.area[1]]), at([t.area[2], t.area[3]])),
                pos: at(t.pos),
                size: t.size.clamp(0.0, 1.0) * h,
                strokes: vec![],
                seq,
            });
        }
        out
    }

    /// The slides whose ink differs from what was loaded, as `(slide index, text)`; no text means
    /// the slide has no ink now. Slides nobody touched are left out, so entering and leaving
    /// Teacher Mode without drawing changes nothing. The board's marks are never included.
    pub fn ink_to_store(&self) -> Vec<(usize, Option<String>)> {
        let Some(r) = self.slide_rect else { return vec![] };
        let mut now: std::collections::BTreeMap<usize, Parked> = Default::default();
        for (&i, p) in &self.parked {
            now.insert(i, Parked { strokes: p.strokes.clone(), shapes: p.shapes.clone(), texts: p.texts.clone(), revealer: None });
        }
        if let (Some(i), None) = (self.slide, self.whiteboard) {
            let e = now.entry(i).or_default();
            e.strokes.extend(self.strokes.iter().cloned());
            e.shapes.extend(self.shapes.iter().cloned());
            e.texts.extend(self.texts.iter().cloned());
        }
        let ids: BTreeSet<usize> = now.keys().chain(self.loaded.keys()).copied().collect();
        let empty = Parked::default();
        ids.into_iter()
            .filter_map(|i| {
                let cur = now.get(&i).unwrap_or(&empty);
                let was = self.loaded.get(&i).unwrap_or(&empty);
                if same_marks(cur, was) {
                    None
                } else if is_empty(cur) {
                    Some((i, None))
                } else {
                    Some((i, Some(to_text(cur, r))))
                }
            })
            .collect()
    }

    /// The show is over and the ink is on the slides: drop it from the overlay, keeping its
    /// settings and the board's drawing.
    pub fn forget_slide_marks(&mut self) {
        self.set_whiteboard(false);
        self.strokes.clear();
        self.shapes.clear();
        self.texts.clear();
        self.revealer = None;
        self.parked.clear();
        self.loaded.clear();
        self.pending.clear();
        self.slide = None;
        self.slide_rect = None;
        self.draft = None;
    }
}
