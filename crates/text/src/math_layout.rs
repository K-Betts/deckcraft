//! Equations in text layout: the stand-in text of an equation not drawn as maths, and equations
//! drawn as maths (fractions, powers, roots) over blank space as wide as they are.

use deckcraft_fonts::{FontDb, FontFace};
use deckcraft_geom::Rect;
use deckcraft_model::text::RunKind;

use crate::run::{Deco, DecoLine, GlyphRun};
use crate::style::Style;
use crate::{TextLayout, equation, math};

/// The text that stands in for an equation we do not draw as maths: letters are the mathematical
/// italic ones, as the equation editor writes them, unless the equation sets its own style or the
/// text holds a word (`sin`, `max`), which stays upright. One character in, one out.
///
/// With `letters_available` false (no font on this system has the maths-italic letters, as in the
/// browser) the letters stay plain and the second value says they should be set in italic.
pub(crate) fn stand_in_text(text: &str, omml: &str, letters_available: bool) -> (String, bool) {
    // The equation's text already has maths-italic letters (𝑥) in it: without a font for them
    // they go back to ordinary letters first.
    let plain: String = text.chars().map(equation::plain_ascii).collect();
    let word = plain.chars().collect::<Vec<_>>().windows(3).any(|w| w.iter().all(char::is_ascii_alphabetic));
    if word || omml.contains("<m:sty") {
        return (if letters_available { text.to_string() } else { plain }, false);
    }
    if !letters_available {
        let italic = plain.chars().any(|c| c.is_ascii_alphabetic());
        return (plain, italic);
    }
    (text.chars().map(|c| if c.is_ascii_alphabetic() { equation::math_italic(c) } else { c }).collect(), false)
}

/// Whether the face, or some other font on this system, has the maths-italic letters (𝑥). A
/// browser has only the fonts the app carries, and shows a missing-glyph box for them otherwise.
pub(crate) fn math_italic_letters_available(face: &FontFace) -> bool {
    face.glyph_for('\u{1D465}') != 0 || FontDb::global().fallback_for('\u{1D465}', face.id()).is_some()
}

/// Whether the paragraph is one equation on its own (a display equation), which is laid out whole.
pub(crate) fn math_of_paragraph_kind(para: &deckcraft_model::text::Paragraph) -> bool {
    let maths = para.runs.iter().filter(|r| matches!(r.kind, RunKind::Math { .. })).count();
    maths == 1 && para.runs.iter().all(|r| matches!(r.kind, RunKind::Math { .. }) || (r.kind == RunKind::Text && r.text.trim().is_empty()))
}

/// The maths box of a paragraph that is one equation worth drawing as maths, and the index of the
/// style (one per run, in order) its colour and size come from.
pub(crate) fn math_of_paragraph(para: &deckcraft_model::text::Paragraph, styles: &[Style]) -> Option<(math::MathBox, usize)> {
    let mut found = None;
    for (i, r) in para.runs.iter().enumerate() {
        match &r.kind {
            RunKind::Math { omml } if found.is_none() => found = Some((i, omml)),
            RunKind::Text if r.text.trim().is_empty() => {}
            _ => return None,
        }
    }
    let (i, omml) = found?;
    let expr = equation::from_omml(omml)?;
    if !math::is_complex(&expr) {
        return None;
    }
    let st = styles.get(i)?;
    Some((math::layout(&expr, &st.face, st.size), i))
}

/// The maths box of an equation among other text, when it is worth drawing as maths.
pub(crate) fn inline_math_box(kind: &RunKind, st: &Style) -> Option<math::MathBox> {
    let RunKind::Math { omml } = kind else { return None };
    let expr = equation::from_omml(omml)?;
    math::is_complex(&expr).then(|| math::layout(&expr, &st.face, st.size))
}

/// Non-breaking spaces as wide as the equation `b` in style `st`, which it is drawn over.
pub(crate) fn math_blank(b: &math::MathBox, st: &Style) -> String {
    let space = st.face.advance(st.face.glyph_for('\u{a0}')) * st.size / st.face.upem.max(1.0);
    let n = if space > 0.1 { (b.w / space).ceil().clamp(1.0, 2000.0) as usize } else { 1 };
    "\u{a0}".repeat(n)
}

/// Put an equation's glyphs and bars on the layout, its baseline at (`left`, `baseline`).
pub(crate) fn emit_math(out: &mut TextLayout, m: &math::MathBox, st: &Style, left: f64, baseline: f64, para: usize) {
    let mut groups: Vec<((u64, bool), GlyphRun)> = vec![];
    for g in &m.glyphs {
        let key = (g.size.to_bits(), g.slant);
        let at = match groups.iter().position(|(k, _)| *k == key) {
            Some(i) => i,
            None => {
                groups.push((
                    key,
                    GlyphRun {
                        face: st.face.clone(),
                        size: g.size,
                        color: st.color,
                        glyphs: vec![],
                        cells: vec![],
                        fake_bold: st.fake_bold,
                        fake_italic: g.slant,
                        outline: None,
                        para,
                        chars: (0, 0),
                        link: false,
                        alpha: st.alpha,
                        gradient: st.gradient.clone(),
                        effects: st.effects,
                        upright: false,
                    },
                ));
                groups.len() - 1
            }
        };
        groups[at].1.glyphs.push((g.gid, left + g.x, baseline + g.y));
    }
    out.runs.extend(groups.into_iter().map(|(_, r)| r));
    for r in &m.rules {
        out.decos.push(Deco {
            rect: Rect::new(left + r.x0, baseline + r.y0, left + r.x1, baseline + r.y1),
            color: st.color,
            behind: false,
            para,
            line: DecoLine::Solid,
        });
    }
}

#[cfg(test)]
mod stand_in_tests {
    use super::stand_in_text;

    #[test]
    fn without_maths_italic_letters_a_variable_stays_plain_and_is_set_in_italic() {
        // A browser has no font with 𝑥: the letter must stay "x" (and be italic), not a box.
        assert_eq!(stand_in_text("x", "<m:r/>", false), ("x".to_string(), true));
        assert_eq!(stand_in_text("2x+3", "<m:r/>", false), ("2x+3".to_string(), true));
        // Numbers alone need no italic, and with the letters available they are used as before.
        assert_eq!(stand_in_text("23", "<m:r/>", false), ("23".to_string(), false));
        assert_eq!(stand_in_text("x", "<m:r/>", true), ("\u{1D465}".to_string(), false));
        // Words (three letters in a row) are plain text either way.
        assert_eq!(stand_in_text("sin", "<m:r/>", false), ("sin".to_string(), false));
    }

    #[test]
    fn an_equation_already_in_maths_italic_falls_back_to_plain_letters() {
        // The practice card's equation text is `to_plain` output, which holds 𝑥: a browser shows x.
        assert_eq!(stand_in_text("5\u{1D465} + 7 = 47", "<m:r/>", false), ("5x + 7 = 47".to_string(), true));
        assert_eq!(stand_in_text("\u{1D465}", "<m:r/>", true), ("\u{1D465}".to_string(), false));
    }
}
