//! Selection decoration; engine pointer gestures own every document edit.

use craft::behavior::geometry::quad::{BoxAllow, BoxRules, BoxState};
use craft::behavior::kurbo::{Point, Rect};
use craft::draw::ui::transform::TransformReach;
use craft::draw::ui::{AdjustHandles, BoxLook, RotateZone, TransformBox};
use craft::ui::canvas::CanvasSpace;
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::primitives::{Draw, HandleShape, PaintShape, StrokeWidth};
use craft::ui::style::{DataColor, Flags, State, StateSet, StyleCx};

use crate::SlideApp;

/// Shows selection controls and table-cell highlights in the canvas's current view.
pub(crate) fn show(app: &mut SlideApp, ui: &mut egui::Ui, space: &CanvasSpace) {
    if app.anim_preview_active() {
        return;
    }
    let Some(st) = app.session.active() else { return };
    let editing = st.selection.text.as_ref();
    for id in &st.selection.shapes {
        let Some(sh) = st.shape(*id) else { continue };
        let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
        let a = x.affine();
        if sh.is_line() {
            let glued = match &sh.kind {
                deckcraft_model::ShapeKind::Connector { start, end, .. } => [start.is_some(), end.is_some()],
                _ => [false, false],
            };
            space.paint_overlay(ui, |draw, style| {
                for (point, glued) in [Point::ZERO, Point::new(x.w, x.h)].into_iter().zip(glued) {
                    paint_handle(draw, style, HandleShape::Circle, space.view.to_screen(a * point), glued, sh.locked);
                }
            });
            continue;
        }
        if app.session.tool.editing_points(st) == Some(sh.id) {
            space.paint_overlay(ui, |draw, style| {
                let line = draw.role(|c| c.overlay.line);
                if let Some((path, index)) = app.session.tool.edit_vertex
                    && let Some((hin, hout, vertex)) = deckcraft_engine::cmd::points::slide_handles(&st.doc, &st.selection, sh, path, index)
                {
                    for h in [hin, hout].into_iter().flatten() {
                        let at = space.view.to_screen(h);
                        draw.stroke(&PaintShape::Path(vec![space.view.to_screen(vertex), at]), StrokeWidth::Thin, line);
                        paint_handle(draw, style, HandleShape::Square, at, false, sh.locked);
                    }
                }
                for (path, vertices) in deckcraft_engine::cmd::points::slide_vertices(&st.doc, &st.selection, sh).into_iter().enumerate() {
                    for (index, point) in vertices.into_iter().enumerate() {
                        let selected = app.session.tool.edit_vertex == Some((path, index));
                        paint_handle(draw, style, HandleShape::Square, space.view.to_screen(point), selected, sh.locked);
                    }
                }
            });
            continue;
        }
        // Crop mode: black crop handles on the frame, the whole picture's outline and round handles.
        if app.session.tool.cropping(st) == Some(sh.id)
            && let Some((frame, whole)) = deckcraft_engine::tools::crop_geometry(&st.doc, &st.selection, sh)
        {
            space.paint_overlay(ui, |draw, style| paint_crop(draw, style, space, &frame, whole));
            continue;
        }
        let Some((_, control)) = selection_box(st, sh) else { continue };
        control.id(ui.scope_id().with(("selection", *id))).show_at(ui, space.view.rect);
        if !sh.locked {
            let geometry = deckcraft_render::shape_geometry(sh, x.w, x.h);
            let mut points: Vec<Point> = geometry.handles.iter().map(|h| a * h.pos).collect();
            points.extend(deckcraft_engine::tools::wordart_handles(&st.doc, &st.selection, sh, x.w, x.h).into_iter().map(|h| a * h.pos));
            AdjustHandles::new("Adjustment points", &points).id(ui.scope_id().with(("adjustment_points", *id))).show_at(ui, space.view.rect);
        }
    }
    space.paint_overlay(ui, |draw, _| {
        if let Some(ts) = editing
            && let (Some((row, column)), Some(sh)) = (ts.cell, st.shape(ts.shape))
            && let Some(frame) = deckcraft_engine::cmd::table::table_frame(st, sh)
            && let Some(cell) = frame.cell_rect(row, column)
        {
            let points = BoxState::from_rect(cell).quad.map(|p| space.view.to_screen(frame.affine * p));
            draw.stroke(&PaintShape::Polygon(points.to_vec()), StrokeWidth::Medium, draw.role(|c| c.accent.solid));
        }
        if let Some((id, ..)) = st.selection.cells
            && editing.is_none()
            && let Some(sh) = st.shape(id)
            && let deckcraft_model::ShapeKind::Table(table) = &sh.kind
            && let Some(frame) = deckcraft_engine::cmd::table::table_frame(st, sh)
        {
            use deckcraft_engine::cmd::table::{in_range, selected_range};
            let range = selected_range(st.selection.cells, id, table);
            for (_, _, cell) in frame.cells.iter().filter(|(r, c, _)| range.is_some() && in_range(range, *r, *c)) {
                let points = BoxState::from_rect(*cell).quad.map(|p| space.view.to_screen(frame.affine * p));
                draw.fill(&PaintShape::Polygon(points.to_vec()), draw.role(|c| c.state.text_selection));
            }
        }
    });
}

fn editing_shape(st: &deckcraft_engine::DocState, sh: &deckcraft_model::Shape) -> bool {
    st.selection.text.as_ref().is_some_and(|e| e.shape == sh.id && !e.notes)
}

/// Builds the displayed selection box and its state for canonical transform hit queries.
pub(super) fn selection_box(st: &deckcraft_engine::DocState, sh: &deckcraft_model::Shape) -> Option<(BoxState, TransformBox<'static>)> {
    let editing = editing_shape(st, sh);
    if sh.is_line() || (editing && st.selection.shapes.len() != 1) {
        return None;
    }
    let x = deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, sh);
    let a = x.affine();
    let start = Rect::new(0.0, 0.0, x.w, x.h);
    let state = BoxState::new(BoxState::from_rect(start).quad.map(|q| a * q), a * start.center());
    let rules = BoxRules::default().with_allow(BoxAllow::new(!sh.locked && !editing, false, false));
    // Shown boxes declare no gesture parts: the engine is the sole owner of transforms.
    let control = TransformBox::new(tl!("Selection"), Bind::given(state), start, 0.0)
        .reach(TransformReach::Shown)
        .rotate_zone(if editing { RotateZone::Band } else { RotateZone::Handle })
        .look(if editing { BoxLook::DocumentEditing } else { BoxLook::Document })
        .reference_point(false)
        .rules(rules)
        .enabled(!sh.locked);
    Some((state, control))
}

/// Length and thickness (screen points) of PowerPoint-style crop handles.
const CROP_BAR: f32 = 18.0;
const CROP_THICK: f32 = 5.0;

/// Crop mode's look: the whole picture outlined with round handles at its corners (they scale it),
/// and thick black crop handles, outlined in white so they show on dark pictures, at the frame's
/// corners (L-shaped) and edge middles.
fn paint_crop(draw: &Draw<'_>, style: &StyleCx<'_>, space: &CanvasSpace, frame: &deckcraft_geom::Xfrm, whole: Rect) {
    let a = frame.affine();
    let to = |p: Point| space.view.to_screen(a * p);
    let outline = draw.role(|c| c.overlay.line);
    let pic =
        [Point::new(whole.x0, whole.y0), Point::new(whole.x1, whole.y0), Point::new(whole.x1, whole.y1), Point::new(whole.x0, whole.y1)].map(to);
    draw.stroke(&PaintShape::Polygon(pic.to_vec()), StrokeWidth::Hairline, outline);
    let f = [Point::new(0.0, 0.0), Point::new(frame.w, 0.0), Point::new(frame.w, frame.h), Point::new(0.0, frame.h)].map(to);
    draw.stroke(&PaintShape::Polygon(f.to_vec()), StrokeWidth::Hairline, DataColor::new(egui::Color32::from_gray(40)));
    let (wide, tall) = ((f[1] - f[0]).length(), (f[3] - f[0]).length());
    if !(wide > 1e-3 && tall > 1e-3 && wide.is_finite() && tall.is_finite()) {
        return;
    }
    let (u, v) = ((f[1] - f[0]) / wide, (f[3] - f[0]) / tall);
    let (lu, lv) = (CROP_BAR.min(wide / 3.0), CROP_BAR.min(tall / 3.0));
    let t = CROP_THICK.min(wide / 4.0).min(tall / 4.0).max(2.0);
    // A bar from `at`, `len` along `along`, `t` thick towards `inward`.
    let bar =
        |at: egui::Pos2, along: egui::Vec2, len: f32, inward: egui::Vec2| vec![at, at + along * len, at + along * len + inward * t, at + inward * t];
    let mut bars = Vec::new();
    for (corner, du, dv) in [(f[0], u, v), (f[1], -u, v), (f[2], -u, -v), (f[3], u, -v)] {
        bars.push(bar(corner, du, lu, dv));
        bars.push(bar(corner, dv, lv, du));
    }
    let mid = |p: egui::Pos2, q: egui::Pos2| p + (q - p) / 2.0;
    bars.push(bar(mid(f[0], f[1]) - u * lu / 2.0, u, lu, v));
    bars.push(bar(mid(f[3], f[2]) - u * lu / 2.0, u, lu, -v));
    bars.push(bar(mid(f[0], f[3]) - v * lv / 2.0, v, lv, u));
    bars.push(bar(mid(f[1], f[2]) - v * lv / 2.0, v, lv, -u));
    // The white halo first, then the black bars over it (an L's two bars share one halo).
    for b in &bars {
        draw.stroke(&PaintShape::Polygon(b.clone()), StrokeWidth::Medium, DataColor::new(egui::Color32::WHITE));
    }
    for b in &bars {
        draw.data_fill(&PaintShape::Polygon(b.clone()), DataColor::new(egui::Color32::BLACK));
    }
    for c in pic {
        paint_handle(draw, style, HandleShape::Circle, c, false, false);
    }
}

/// Paints engine-owned points with the selection box's handle look and state.
pub(super) fn paint_handle(draw: &Draw<'_>, style: &StyleCx<'_>, shape: HandleShape, at: egui::Pos2, selected: bool, locked: bool) {
    let look = BoxLook::Document.handle_look(style);
    let mut state = StateSet::default();
    state.flags.set(Flags::SELECTED, selected);
    if locked {
        state.state = State::Disabled;
    }
    // PLAN: assumed Draw::handle(&self, look: &HandleLook, shape: HandleShape, center: egui::Pos2, state: &StateSet) (canvas-w4)
    draw.handle(&look, shape, at, &state);
}
