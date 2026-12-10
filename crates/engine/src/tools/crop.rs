//! Crop mode: PowerPoint's Picture Format › Crop. The picture's frame gets black crop handles;
//! dragging one moves that edge while the picture stays put, dragging inside moves the picture
//! under the frame, and the picture's own corner handles scale it. The crop is stored as the
//! picture's `srcRect` (fractions of the whole picture, negative where the frame reaches past it),
//! so it can be changed or taken off later. A whole crop session is one undo step.

use super::{Arc, Drag, HistoryEntry, Hit, Mods, Point, Rect, Result, Session, ShapeId, ShapeKind, Value, Vec2, Xfrm, json, xfrm_of};

/// The smallest frame (points) a crop handle can make.
const MIN_FRAME: f64 = 2.0;
/// Crop values the renderer and file format keep: a frame can reach ten pictures past the
/// picture, and must keep at least 1% of it.
const MOST_OUT: f64 = -10.0;
const MOST_IN: f64 = 0.99;

/// Which part of the crop a drag moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum CropPart {
    /// A crop handle on the frame (0..8: NW, N, NE, E, SE, S, SW, W).
    Edge(u8),
    /// A corner of the whole picture (0..4: NW, NE, SE, SW): scales the picture.
    Scale(u8),
    /// Inside: moves the picture under the frame.
    Pan,
}

/// An open crop session: the picture, and the document before it (its one undo step).
#[derive(Clone, Debug)]
pub struct CropSession {
    pub uid: u64,
    pub id: ShapeId,
    before: Arc<deckcraft_model::Presentation>,
    selection: crate::Selection,
}

impl super::ToolState {
    /// The picture in crop mode, while it is still the one selected picture on this document.
    pub fn cropping(&self, st: &crate::DocState) -> Option<ShapeId> {
        let c = self.crop.as_ref()?;
        (c.uid == st.uid && st.selection.shapes.as_slice() == [c.id] && st.selection.text.is_none() && croppable(st, c.id)).then_some(c.id)
    }
}

/// A top-level, unlocked picture with a frame.
fn croppable(st: &crate::DocState, id: ShapeId) -> bool {
    st.shapes().iter().any(|s| s.id == id && !s.locked && matches!(s.kind, ShapeKind::Picture { .. }))
}

/// The crop frame (the picture's box on the slide) and the whole picture's rectangle in the
/// frame's own coordinates (`0,0` to `w,h` is the frame).
pub fn crop_geometry(doc: &deckcraft_model::Presentation, sel: &crate::Selection, sh: &deckcraft_model::Shape) -> Option<(Xfrm, Rect)> {
    let ShapeKind::Picture { fill } = &sh.kind else { return None };
    let x = xfrm_of(doc, sel, sh);
    if !(x.w > 0.0 && x.h > 0.0 && x.w.is_finite() && x.h.is_finite()) {
        return None;
    }
    Some((x, deckcraft_render::crop_dest(Rect::new(0.0, 0.0, x.w, x.h), fill.crop)))
}

/// The frame and crop for a new frame `frame` and picture `full`, both in `orig`'s coordinates.
/// `None` when the crop would leave the range PowerPoint and the renderer keep.
pub fn crop_apply(orig: &Xfrm, frame: Rect, full: Rect) -> Option<(Xfrm, [f64; 4])> {
    let (fw, fh) = (full.width(), full.height());
    if !(fw > 1e-6 && fh > 1e-6 && frame.width() >= MIN_FRAME * 0.5 && frame.height() >= MIN_FRAME * 0.5) {
        return None;
    }
    let crop = [(frame.x0 - full.x0) / fw, (frame.y0 - full.y0) / fh, (full.x1 - frame.x1) / fw, (full.y1 - frame.y1) / fh];
    if !crop.iter().all(|v| v.is_finite() && (MOST_OUT - 1e-9..=MOST_IN + 1e-9).contains(v)) {
        return None;
    }
    // Snap values that are zero but for rounding, so an uncropped edge writes no `srcRect` value.
    let crop = crop.map(|v| if v.abs() < 1e-9 { 0.0 } else { v });
    let c = orig.affine() * frame.center();
    let x = Xfrm { x: c.x - frame.width() / 2.0, y: c.y - frame.height() / 2.0, w: frame.width(), h: frame.height(), ..*orig };
    Some((x, crop))
}

/// Moves the frame edges `handle` picks to follow `d` (frame coordinates), the picture staying
/// still. Shift keeps the frame's shape on a corner; Alt moves the opposite edges too.
pub(super) fn drag_edge(frame: Rect, full: Rect, handle: u8, d: Vec2, mods: Mods) -> Rect {
    let (hx, hy): (f64, f64) = match handle {
        0 => (-1.0, -1.0),
        1 => (0.0, -1.0),
        2 => (1.0, -1.0),
        3 => (1.0, 0.0),
        4 => (1.0, 1.0),
        5 => (0.0, 1.0),
        6 => (-1.0, 1.0),
        _ => (-1.0, 0.0),
    };
    // How much each moving edge grows the frame (outwards positive).
    let (mut gx, mut gy) = (hx * d.x, hy * d.y);
    if mods.shift && hx != 0.0 && hy != 0.0 && frame.height() > 1e-9 {
        let aspect = frame.width() / frame.height();
        if (gx / frame.width()).abs() >= (gy / frame.height()).abs() {
            gy = gx / aspect;
        } else {
            gx = gy * aspect;
        }
    }
    let mut r = frame;
    let both = mods.alt;
    if hx < 0.0 || (both && hx != 0.0) {
        r.x0 -= gx;
    }
    if hx > 0.0 || (both && hx != 0.0) {
        r.x1 += gx;
    }
    if hy < 0.0 || (both && hy != 0.0) {
        r.y0 -= gy;
    }
    if hy > 0.0 || (both && hy != 0.0) {
        r.y1 += gy;
    }
    clamp_frame(r, frame, full)
}

/// Keeps a dragged frame at least [`MIN_FRAME`] across and within the crop range, holding the
/// edges that did not move.
fn clamp_frame(mut r: Rect, was: Rect, full: Rect) -> Rect {
    let (fw, fh) = (full.width(), full.height());
    let lo_x = full.x0 + MOST_OUT * fw;
    let hi_x = full.x1 - MOST_OUT * fw;
    let lo_y = full.y0 + MOST_OUT * fh;
    let hi_y = full.y1 - MOST_OUT * fh;
    // An edge may not pass the far edge (less MIN_FRAME), nor go more than 99% into the picture.
    let fix = |v: f64, lo: f64, hi: f64| if v.is_finite() { v.clamp(lo, hi.max(lo)) } else { lo };
    let moved = |a: f64, b: f64| (a - b).abs() > 1e-12;
    if moved(r.x0, was.x0) {
        r.x0 = fix(r.x0, lo_x, (r.x1 - MIN_FRAME).min(full.x0 + MOST_IN * fw));
    }
    if moved(r.x1, was.x1) {
        r.x1 = fix(r.x1, (r.x0 + MIN_FRAME).max(full.x1 - MOST_IN * fw), hi_x);
    }
    if moved(r.y0, was.y0) {
        r.y0 = fix(r.y0, lo_y, (r.y1 - MIN_FRAME).min(full.y0 + MOST_IN * fh));
    }
    if moved(r.y1, was.y1) {
        r.y1 = fix(r.y1, (r.y0 + MIN_FRAME).max(full.y1 - MOST_IN * fh), hi_y);
    }
    r
}

/// Moves the picture by `d` under `frame`, stopping where the frame would leave the crop range.
pub(super) fn pan(frame: Rect, full: Rect, d: Vec2) -> Rect {
    let (fw, fh) = (full.width(), full.height());
    // l = (frame.x0 - full.x0 - dx) / fw within [MOST_OUT, MOST_IN]; likewise r with +dx.
    // After moving by d the left (top) value is (frame.x0 - full.x0 - d) / size and the right
    // (bottom) one (full.x1 + d - frame.x1) / size; both stay within [MOST_OUT, MOST_IN].
    let range = |f0: f64, r0: f64, r1: f64, f1: f64, size: f64| {
        let lo = (r0 - f0 - MOST_IN * size).max(r1 - f1 + MOST_OUT * size);
        let hi = (r0 - f0 - MOST_OUT * size).min(r1 - f1 + MOST_IN * size);
        (lo, hi.max(lo))
    };
    let (lx, hx) = range(full.x0, frame.x0, frame.x1, full.x1, fw);
    let (ly, hy) = range(full.y0, frame.y0, frame.y1, full.y1, fh);
    let dx = if d.x.is_finite() { d.x.clamp(lx, hx) } else { 0.0 };
    let dy = if d.y.is_finite() { d.y.clamp(ly, hy) } else { 0.0 };
    full + Vec2::new(dx, dy)
}

/// Scales the picture from its corner `corner` (NW, NE, SE, SW) to follow `q`, the opposite corner
/// staying put and the picture keeping its shape.
pub(super) fn scale_corner(full: Rect, corner: u8, q: Point) -> Rect {
    let corners = [Point::new(full.x0, full.y0), Point::new(full.x1, full.y0), Point::new(full.x1, full.y1), Point::new(full.x0, full.y1)];
    let anchor = corners[usize::from((corner + 2) % 4)];
    let moving = corners[usize::from(corner % 4)];
    let (w, h) = (full.width(), full.height());
    let sx = (q.x - anchor.x) / (moving.x - anchor.x);
    let sy = (q.y - anchor.y) / (moving.y - anchor.y);
    let s = sx.max(sy);
    let s = if s.is_finite() { s.max(MIN_FRAME / w.min(h).max(1e-9)) } else { 1.0 };
    Rect::from_points(anchor, anchor + (moving - anchor) * s)
}

/// Scales the picture by `by` about `centre` (frame coordinates).
pub(crate) fn scale_about(full: Rect, centre: Point, by: f64) -> Rect {
    let p0 = centre + (Point::new(full.x0, full.y0) - centre) * by;
    let p1 = centre + (Point::new(full.x1, full.y1) - centre) * by;
    Rect::from_points(p0, p1)
}

/// The largest frame of aspect `ratio` (width ÷ height) inside the picture, centred on it.
pub(crate) fn aspect_frame(full: Rect, ratio: f64) -> Rect {
    let (w, h) = (full.width(), full.height());
    let (nw, nh) = if w / h > ratio { (h * ratio, h) } else { (w, w / ratio) };
    Rect::from_center_size(full.center(), (nw, nh))
}

/// The picture scaled about the frame's centre to cover it (`fill`) or to fit inside it, keeping
/// its shape and centred on the frame.
pub(crate) fn fit_picture(frame: Rect, full: Rect, fill: bool) -> Rect {
    let (sx, sy) = (frame.width() / full.width(), frame.height() / full.height());
    let s = if fill { sx.max(sy) } else { sx.min(sy) };
    Rect::from_center_size(frame.center(), (full.width() * s, full.height() * s))
}

impl Session {
    /// Starts crop mode on the one selected picture.
    pub fn begin_crop(&mut self) -> Result<Value> {
        self.end_crop();
        let st = self.doc()?;
        let id = match st.selection.shapes.as_slice() {
            [id] if st.selection.text.is_none() && croppable(st, *id) => *id,
            _ => return Err(crate::cmd::bad("picture.cropMode", "select one picture to crop")),
        };
        let crop = CropSession { uid: st.uid, id, before: st.doc.clone(), selection: st.selection.clone() };
        self.tool.crop = Some(crop);
        self.tool.edit_points = None;
        self.tool.edit_vertex = None;
        Ok(json!({"cropping": id}))
    }

    /// Ends crop mode, keeping the crop: everything done in it becomes one undo step. Returns
    /// whether crop mode was on.
    pub fn end_crop(&mut self) -> bool {
        let Some(c) = self.tool.crop.take() else { return false };
        if matches!(self.tool.drag, Some(Drag::Crop { .. })) {
            self.tool.drag = None;
        }
        self.tool.hover = None;
        if let Some(st) = self.active_mut()
            && st.uid == c.uid
            && !Arc::ptr_eq(&c.before, &st.doc)
        {
            crate::push_undo(st, HistoryEntry { label: "Crop".into(), doc: c.before, selection: c.selection, vertex_kind: None });
        }
        true
    }

    /// Ends a crop session whose picture is no longer the selection (another slide, Undo, a
    /// deleted picture), so its edits still become an undo step.
    pub(crate) fn settle_crop(&mut self) {
        let stale = match (&self.tool.crop, self.active()) {
            (Some(_), Some(st)) => self.tool.cropping(st).is_none(),
            (Some(_), None) => true,
            _ => false,
        };
        if stale {
            self.end_crop();
        }
    }

    /// The picture in crop mode on the active document.
    pub(super) fn cropping_id(&self) -> Option<ShapeId> {
        self.active().and_then(|st| self.tool.cropping(st))
    }

    /// Crop handles, then the picture's scale corners, then the picture itself (frame or
    /// cropped-away part), for the picture in crop mode.
    pub(super) fn crop_hit(&self, p: Point, tol: f64) -> Option<Hit> {
        let st = self.active()?;
        let id = self.tool.cropping(st)?;
        let sh = st.shape(id)?;
        let (x, full) = crop_geometry(&st.doc, &st.selection, sh)?;
        let a = x.affine();
        let (handles, _) = super::box_handles(&x);
        // The crop bars are long and thick: a generous reach, corners before edges.
        for i in [0u8, 2, 4, 6, 1, 3, 5, 7] {
            if (handles[usize::from(i)] - p).hypot() <= tol * 2.5 {
                return Some(Hit::CropEdge { id, handle: i });
            }
        }
        let corners = [Point::new(full.x0, full.y0), Point::new(full.x1, full.y0), Point::new(full.x1, full.y1), Point::new(full.x0, full.y1)];
        for (i, c) in corners.iter().enumerate() {
            if (a * *c - p).hypot() <= tol * 1.8 {
                return Some(Hit::CropScale { id, corner: i as u8 });
            }
        }
        let local = a.inverse() * p;
        let frame = Rect::new(0.0, 0.0, x.w, x.h);
        if frame.inflate(tol, tol).contains(local) || full.contains(local) {
            return Some(Hit::CropPan { id });
        }
        None
    }

    /// A press in crop mode: starts a crop drag on the picture, or ends crop mode (`false`) so
    /// the press goes on as an ordinary one.
    pub(super) fn crop_down(&mut self, hit: Option<&Hit>, p: Point) -> Result<Option<Value>> {
        let Some(id) = self.cropping_id() else { return Ok(None) };
        let part = match hit {
            Some(Hit::CropEdge { id: h, handle }) if *h == id => CropPart::Edge(*handle),
            Some(Hit::CropScale { id: h, corner }) if *h == id => CropPart::Scale(*corner),
            Some(Hit::CropPan { id: h }) if *h == id => CropPart::Pan,
            _ => {
                self.end_crop();
                return Ok(None);
            }
        };
        let st = self.doc()?;
        let Some(sh) = st.shape(id) else { return Ok(None) };
        let Some((orig, full)) = crop_geometry(&st.doc, &st.selection, sh) else { return Ok(None) };
        let ShapeKind::Picture { fill } = &sh.kind else { return Ok(None) };
        let crop = fill.crop;
        let start = orig.affine().inverse() * p;
        self.tool.drag = Some(Drag::Crop { id, part, start, orig, full, crop });
        Ok(Some(json!({"crop": id})))
    }

    /// A drag in crop mode: the new frame and picture, written straight away (the session's one
    /// undo step comes when crop mode ends).
    pub(super) fn crop_drag(&mut self, p: Point, mods: Mods) -> Result<Value> {
        let Some(Drag::Crop { id, part, start, orig, full, .. }) = self.tool.drag.clone() else { return Ok(Value::Null) };
        let q = orig.affine().inverse() * p;
        let frame = Rect::new(0.0, 0.0, orig.w, orig.h);
        let (frame, full) = match part {
            CropPart::Edge(handle) => (drag_edge(frame, full, handle, q - start, mods), full),
            CropPart::Pan => (frame, pan(frame, full, q - start)),
            CropPart::Scale(corner) => (frame, scale_corner(full, corner, q)),
        };
        if let Some((x, crop)) = crop_apply(&orig, frame, full) {
            self.write_crop(id, x, crop)?;
        }
        Ok(Value::Null)
    }

    /// Puts back the frame and crop a cancelled crop drag started from.
    pub(super) fn cancel_crop_drag(&mut self) -> bool {
        let Some(Drag::Crop { id, orig, crop, .. }) = self.tool.drag.clone() else { return false };
        self.tool.drag = None;
        let _ = self.write_crop(id, orig, crop);
        true
    }

    pub(crate) fn write_crop(&mut self, id: ShapeId, x: Xfrm, crop: [f64; 4]) -> Result<()> {
        self.edit(|doc, sel| {
            let list = crate::shapes_mut(doc, sel).ok_or_else(|| crate::cmd::bad("picture.crop", "no slide"))?;
            if let Some(sh) = deckcraft_model::find_shape_mut(list, id)
                && let ShapeKind::Picture { fill } = &mut sh.kind
            {
                fill.crop = crop;
                sh.xfrm = Some(x);
            }
            Ok(())
        })
    }

    /// Changes each selected (or `ids`) picture's frame and picture with `f` (both in frame
    /// coordinates). The crop commands share it.
    pub(crate) fn crop_edit(&mut self, p: &Value, cmd: &str, f: impl Fn(Rect, Rect) -> (Rect, Rect)) -> Result<Value> {
        let ids = crate::cmd::targets(self, p)?;
        let st = self.doc()?;
        let mut changes = Vec::new();
        for id in ids {
            let Some(sh) = st.shape(id) else { continue };
            if sh.locked {
                return Err(crate::cmd::bad(cmd, "the object is locked"));
            }
            let Some((x, full)) = crop_geometry(&st.doc, &st.selection, sh) else { continue };
            let (frame, full) = f(Rect::new(0.0, 0.0, x.w, x.h), full);
            let Some(change) = crop_apply(&x, frame, full) else { return Err(crate::cmd::bad(cmd, "that crop is out of range")) };
            changes.push((id, change));
        }
        if changes.is_empty() {
            return Err(crate::cmd::bad(cmd, "select a picture"));
        }
        for (id, (x, crop)) in &changes {
            self.write_crop(*id, *x, *crop)?;
        }
        Ok(json!({"cropped": changes.iter().map(|c| c.0).collect::<Vec<_>>()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Rect, b: Rect) -> bool {
        [(a.x0, b.x0), (a.y0, b.y0), (a.x1, b.x1), (a.y1, b.y1)].iter().all(|(u, v)| (u - v).abs() < 1e-9)
    }

    #[test]
    fn apply_keeps_the_picture_still() {
        let orig = Xfrm::new(100.0, 100.0, 200.0, 100.0);
        let full = Rect::new(0.0, 0.0, 200.0, 100.0);
        // Left handle in by 50: the frame starts 50 later, the crop takes a quarter off the left.
        let (x, crop) = crop_apply(&orig, Rect::new(50.0, 0.0, 200.0, 100.0), full).unwrap();
        assert!((x.x - 150.0).abs() < 1e-9 && (x.w - 150.0).abs() < 1e-9 && (x.y - 100.0).abs() < 1e-9);
        assert_eq!(crop, [0.25, 0.0, 0.0, 0.0]);
        // The whole picture is where it was: crop_dest of the new frame gives it back.
        let back = deckcraft_render::crop_dest(Rect::new(0.0, 0.0, x.w, x.h), crop);
        assert!(close(back + Vec2::new(50.0, 0.0), full));
    }

    #[test]
    fn apply_rotated_frame_keeps_the_unmoved_edge() {
        let orig = Xfrm { x: 100.0, y: 100.0, w: 200.0, h: 100.0, rot: 90.0, ..Default::default() };
        let full = Rect::new(0.0, 0.0, 200.0, 100.0);
        let right_edge = orig.affine() * Point::new(200.0, 50.0);
        let (x, _) = crop_apply(&orig, Rect::new(80.0, 0.0, 200.0, 100.0), full).unwrap();
        let after = x.affine() * Point::new(x.w, 50.0);
        assert!((right_edge - after).hypot() < 1e-6, "{right_edge:?} {after:?}");
    }

    #[test]
    fn outcrop_gives_negative_values_and_range_is_kept() {
        let orig = Xfrm::new(0.0, 0.0, 100.0, 100.0);
        let full = Rect::new(0.0, 0.0, 100.0, 100.0);
        let (_, crop) = crop_apply(&orig, Rect::new(-20.0, 0.0, 100.0, 100.0), full).unwrap();
        assert!((crop[0] + 0.2).abs() < 1e-9);
        assert!(crop_apply(&orig, Rect::new(-2000.0, 0.0, 100.0, 100.0), full).is_none());
        assert!(crop_apply(&orig, Rect::new(f64::NAN, 0.0, 100.0, 100.0), full).is_none());
    }

    #[test]
    fn edge_drags_clamp_shift_and_alt() {
        let frame = Rect::new(0.0, 0.0, 100.0, 50.0);
        let full = frame;
        let none = Mods::default();
        // Right edge in by 30.
        assert!(close(drag_edge(frame, full, 3, Vec2::new(-30.0, 5.0), none), Rect::new(0.0, 0.0, 70.0, 50.0)));
        // Never past the other edge.
        let r = drag_edge(frame, full, 7, Vec2::new(500.0, 0.0), none);
        assert!(r.width() >= MIN_FRAME - 1e-9 && r.x1 == 100.0);
        // Alt: both sides.
        let r = drag_edge(frame, full, 3, Vec2::new(-10.0, 0.0), Mods { alt: true, ..none });
        assert!(close(r, Rect::new(10.0, 0.0, 90.0, 50.0)));
        // Shift on a corner keeps the frame's shape.
        let r = drag_edge(frame, full, 4, Vec2::new(-20.0, 0.0), Mods { shift: true, ..none });
        assert!((r.width() / r.height() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn pan_scale_aspect_and_fit() {
        let frame = Rect::new(0.0, 0.0, 100.0, 100.0);
        let full = Rect::new(-50.0, -50.0, 150.0, 150.0);
        assert!(close(pan(frame, full, Vec2::new(10.0, -5.0)), full + Vec2::new(10.0, -5.0)));
        // Dragged far away the frame still keeps 1% of the picture.
        let far = pan(frame, full, Vec2::new(10_000.0, 0.0));
        let (_, crop) = crop_apply(&Xfrm::new(0.0, 0.0, 100.0, 100.0), frame, far).unwrap();
        assert!(crop[2] <= MOST_IN + 1e-9 && crop[0] >= MOST_OUT - 1e-9);
        let s = scale_corner(full, 2, Point::new(350.0, 0.0));
        assert!((s.x0 + 50.0).abs() < 1e-9 && (s.width() - 400.0).abs() < 1e-9 && (s.height() - 400.0).abs() < 1e-9);
        let a = aspect_frame(Rect::new(0.0, 0.0, 400.0, 300.0), 16.0 / 9.0);
        assert!((a.width() - 400.0).abs() < 1e-9 && (a.height() - 225.0).abs() < 1e-9 && (a.center().y - 150.0).abs() < 1e-9);
        let fit = fit_picture(frame, Rect::new(0.0, 0.0, 400.0, 200.0), false);
        assert!((fit.width() - 100.0).abs() < 1e-9 && (fit.height() - 50.0).abs() < 1e-9);
        let fill = fit_picture(frame, Rect::new(0.0, 0.0, 400.0, 200.0), true);
        assert!((fill.height() - 100.0).abs() < 1e-9 && (fill.width() - 200.0).abs() < 1e-9);
        let half = scale_about(full, Point::new(50.0, 50.0), 0.5);
        assert!(close(half, Rect::new(0.0, 0.0, 100.0, 100.0)));
    }
}
