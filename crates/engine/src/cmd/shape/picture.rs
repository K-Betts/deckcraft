use super::{NO_ID_SPACE, Result, Session, Value, bad, bool_or, bool_param, edit_geometry, edit_shapes, f64_param, json, require_any};
use crate::tools::{aspect_frame, fit_picture, scale_about};
use deckcraft_geom::{Rect, Vec2};

pub(super) fn crop(s: &mut Session, p: &Value) -> Result<Value> {
    let c = [f64_param(p, "left"), f64_param(p, "top"), f64_param(p, "right"), f64_param(p, "bottom")];
    edit_geometry(s, p, "picture.crop", |sh| {
        if let deckcraft_model::ShapeKind::Picture { fill } = &mut sh.kind {
            for (i, v) in c.iter().enumerate() {
                if let (Some(v), Some(slot)) = (v, fill.crop.get_mut(i)) {
                    *slot = v.clamp(-10.0, 0.95);
                }
            }
        }
        Ok(())
    })
}

pub(super) fn picture_adjust(s: &mut Session, p: &Value) -> Result<Value> {
    require_any(p, "picture.adjust", &["brightness", "contrast", "saturation", "grayscale", "transparency", "reset"])?;
    edit_shapes(s, p, "picture.adjust", |sh| {
        if let deckcraft_model::ShapeKind::Picture { fill } = &mut sh.kind {
            let a = &mut fill.adjust;
            if bool_or(p, "reset", false) {
                *a = Default::default();
            }
            if let Some(v) = f64_param(p, "brightness") {
                a.brightness = v.clamp(-1.0, 1.0);
            }
            if let Some(v) = f64_param(p, "contrast") {
                a.contrast = v.clamp(-1.0, 1.0);
            }
            if let Some(v) = f64_param(p, "saturation") {
                a.saturation = Some(v.clamp(0.0, 4.0));
            }
            if let Some(v) = bool_param(p, "grayscale") {
                a.grayscale = v;
            }
            if let Some(v) = f64_param(p, "transparency") {
                fill.alpha = Some((1.0 - v).clamp(0.0, 1.0));
            }
        }
        Ok(())
    })
}

pub(super) fn picture_reset(s: &mut Session, p: &Value) -> Result<Value> {
    edit_shapes(s, p, "picture.reset", |sh| {
        if let deckcraft_model::ShapeKind::Picture { fill } = &mut sh.kind {
            fill.adjust = Default::default();
            fill.crop = [0.0; 4];
            fill.alpha = None;
            if let Some(a) = fill.artistic.take() {
                fill.media = a.original;
            }
        }
        sh.effects = None;
        sh.line = None;
        Ok(())
    })
}

pub(super) fn picture_change(s: &mut Session, p: &Value) -> Result<Value> {
    let (name, bytes) = crate::cmd::insert::media_bytes(p, "picture.change")?;
    let ct = crate::cmd::insert::content_type(&name, &bytes);
    let media = s.edit(|doc, _| doc.add_media(&name, ct, bytes).ok_or_else(|| bad("picture.change", NO_ID_SPACE)))?;
    edit_shapes(s, p, "picture.change", |sh| {
        if let deckcraft_model::ShapeKind::Picture { fill } = &mut sh.kind {
            fill.media = media;
            fill.crop = [0.0; 4];
            fill.artistic = None;
        }
        Ok(())
    })
}

pub(super) fn media_options(s: &mut Session, p: &Value) -> Result<Value> {
    edit_shapes(s, p, "media.options", |sh| {
        if let deckcraft_model::ShapeKind::Media(m) = &mut sh.kind {
            if let Some(v) = bool_param(p, "autoplay") {
                m.autoplay = v;
            }
            if let Some(v) = bool_param(p, "loop") {
                m.loop_play = v;
            }
            if let Some(v) = bool_param(p, "rewind") {
                m.rewind = v;
            }
            if let Some(v) = bool_param(p, "acrossSlides") {
                m.play_across_slides = v;
            }
            if let Some(v) = bool_param(p, "hide") {
                m.hide_while_not_playing = v;
            }
            if let Some(v) = bool_param(p, "fullScreen") {
                m.full_screen = v;
            }
            if let Some(v) = f64_param(p, "volume") {
                m.volume = v.clamp(0.0, 1.0);
            }
            let ms = |k: &str| p.get(k).and_then(Value::as_u64).map(|v| v.min(u32::MAX as u64) as u32);
            if let Some(v) = ms("trimStart") {
                m.trim_start_ms = v;
            }
            if let Some(v) = ms("trimEnd") {
                m.trim_end_ms = v;
            }
            if let Some(v) = ms("fadeIn") {
                m.fade_in_ms = v;
            }
            if let Some(v) = ms("fadeOut") {
                m.fade_out_ms = v;
            }
        }
        Ok(())
    })?;
    Ok(json!({}))
}

/// Picture Format › Crop: crop mode on (`on: true`), off (keeping the crop), or toggled.
pub(super) fn crop_mode(s: &mut Session, p: &Value) -> Result<Value> {
    let on = bool_param(p, "on").unwrap_or(s.tool.crop.is_none());
    if on {
        return s.begin_crop();
    }
    s.end_crop();
    Ok(json!({"cropping": null}))
}

/// Points to cut from each edge of the frame (negative adds space around the picture); the
/// picture stays where it is.
pub(super) fn crop_edges(s: &mut Session, p: &Value) -> Result<Value> {
    require_any(p, "picture.cropEdges", &["left", "top", "right", "bottom"])?;
    let e = ["left", "top", "right", "bottom"].map(|k| f64_param(p, k).unwrap_or(0.0));
    if !e.iter().all(|v| v.is_finite()) {
        return Err(bad("picture.cropEdges", "edges must be numbers"));
    }
    s.crop_edit(p, "picture.cropEdges", |frame, full| (Rect::new(frame.x0 + e[0], frame.y0 + e[1], frame.x1 - e[2], frame.y1 - e[3]), full))
}

/// Moves the picture under its crop frame by `dx`, `dy` points (in the picture's own directions).
pub(super) fn crop_pan(s: &mut Session, p: &Value) -> Result<Value> {
    let d = Vec2::new(f64_param(p, "dx").unwrap_or(0.0), f64_param(p, "dy").unwrap_or(0.0));
    if !(d.x.is_finite() && d.y.is_finite()) {
        return Err(bad("picture.cropPan", "dx and dy must be numbers"));
    }
    s.crop_edit(p, "picture.cropPan", |frame, full| (frame, full + d))
}

/// Scales the picture under its crop frame by `by`, about the frame's centre.
pub(super) fn crop_scale(s: &mut Session, p: &Value) -> Result<Value> {
    let by = f64_param(p, "by")
        .filter(|v| v.is_finite() && *v > 0.01 && *v < 100.0)
        .ok_or_else(|| bad("picture.cropScale", "by must be a factor above 0"))?;
    s.crop_edit(p, "picture.cropScale", |frame, full| (frame, scale_about(full, frame.center(), by)))
}

/// Crop › Aspect Ratio: the largest frame of `ratio` (width ÷ height) inside the picture.
pub(super) fn crop_aspect(s: &mut Session, p: &Value) -> Result<Value> {
    let ratio = f64_param(p, "ratio")
        .filter(|v| v.is_finite() && *v > 0.01 && *v < 100.0)
        .ok_or_else(|| bad("picture.cropAspect", "ratio must be width ÷ height"))?;
    s.crop_edit(p, "picture.cropAspect", |_, full| (aspect_frame(full, ratio), full))
}

/// Crop › Fill or Fit: the picture scaled to cover the frame or to fit inside it, centred.
pub(super) fn crop_fit(s: &mut Session, p: &Value) -> Result<Value> {
    let fill = match p.get("mode").and_then(Value::as_str) {
        Some("fill") => true,
        Some("fit") => false,
        _ => return Err(bad("picture.cropFit", "mode must be fill or fit")),
    };
    s.crop_edit(p, "picture.cropFit", |frame, full| (frame, fit_picture(frame, full, fill)))
}

/// Takes the crop off: the frame becomes the whole picture, where it is on the slide.
pub(super) fn crop_reset(s: &mut Session, p: &Value) -> Result<Value> {
    s.crop_edit(p, "picture.cropReset", |_, full| (full, full))
}

/// Crop mode needs one picture selected (or is already on, to turn it off).
pub(super) fn can_crop(s: &Session) -> std::result::Result<(), String> {
    let Some(st) = s.active() else { return Err(crate::cmd::NOTHING_SELECTED.into()) };
    if s.tool.crop.is_some() {
        return Ok(());
    }
    match st.selection.shapes.as_slice() {
        [id] if st.shape(*id).is_some_and(|sh| matches!(sh.kind, deckcraft_model::ShapeKind::Picture { .. })) => Ok(()),
        _ => Err("Select one picture to crop".into()),
    }
}
