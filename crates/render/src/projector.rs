//! Projector contrast: a look for the slide show on a washed-out classroom projector.
//!
//! A bright room lifts a projector's blacks and pales its colours: grey text and pastel fills on a
//! white slide fade into the screen. This look works on the finished picture, so it never changes
//! the deck: near-white backgrounds go fully white, everything darker is deepened (the darker it
//! was, the nearer black it goes), and colours are made a little richer. Pictures, charts and text
//! all get the same treatment, so the slide still looks like itself, just stronger.

use crate::Image;

/// At or above this level (0..1, per channel) a channel is treated as white.
const WHITE_FROM: f32 = 0.94;
/// Below this level the tone curve is a power curve; between it and [`WHITE_FROM`] it runs straight to white.
const KNEE: f32 = 0.86;
/// The power curve's exponent: above 1 darkens the mid tones.
const DEEPEN: f32 = 1.5;
/// How much further below grey a colour's weaker channels are pushed (1 leaves saturation alone).
const RICHER: f32 = 1.25;

/// The tone curve for one channel level (0..1). `pale` is for near-white colours (every channel
/// at or above [`KNEE`]), which run up to white; other colours are only ever deepened, so a bright
/// yellow or orange does not wash further out.
fn tone(x: f32, pale: bool) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if pale {
        if x >= WHITE_FROM { 1.0 } else { KNEE + (x - KNEE).max(0.0) * (1.0 - KNEE) / (WHITE_FROM - KNEE) }
    } else if x >= KNEE {
        x
    } else {
        KNEE * (x / KNEE).powf(DEEPEN)
    }
}

/// The tone curves as tables of the 256 channel levels: `[deepen, pale]`.
struct Tables([[u8; 256]; 2]);

impl Tables {
    fn new() -> Self {
        let table = |pale| std::array::from_fn(|i| (tone(i as f32 / 255.0, pale) * 255.0).round().clamp(0.0, 255.0) as u8);
        Tables([table(false), table(true)])
    }
}

/// The lowest channel level that counts as pale (see [`tone`]).
fn pale_from() -> u8 {
    (KNEE * 255.0).ceil() as u8
}

/// One straight (unpremultiplied) colour with the projector look.
fn boost(tables: &Tables, [r, g, b]: [u8; 3]) -> [u8; 3] {
    let lo = pale_from();
    let table = &tables.0[usize::from(r >= lo && g >= lo && b >= lo)];
    let t = |c: u8| f32::from(table[usize::from(c)]);
    let (r, g, b) = (t(r), t(g), t(b));
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // Richer by deepening the channels below the grey level only, so nothing gets lighter.
    let rich = |c: f32| (if c < y { y + (c - y) * RICHER } else { c }).round().clamp(0.0, 255.0) as u8;
    [rich(r), rich(g), rich(b)]
}

/// One straight (unpremultiplied) RGB colour as the projector look shows it.
pub fn projector_rgb(rgb: [u8; 3]) -> [u8; 3] {
    boost(&Tables::new(), rgb)
}

/// Give a rendered picture (premultiplied RGBA) the projector look, in place. Fully transparent
/// pixels are left alone; part-transparent ones keep their opacity.
pub fn projector_contrast(img: &mut Image) {
    let tables = Tables::new();
    for px in img.pixels.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a == 0 {
            continue;
        }
        if a == 255 {
            let [r, g, b] = boost(&tables, [px[0], px[1], px[2]]);
            px[..3].copy_from_slice(&[r, g, b]);
            continue;
        }
        let a32 = u32::from(a);
        let straight = |c: u8| ((u32::from(c) * 255 + a32 / 2) / a32).min(255) as u8;
        let [r, g, b] = boost(&tables, [straight(px[0]), straight(px[1]), straight(px[2])]);
        let pre = |c: u8| ((u32::from(c) * a32 + 127) / 255).min(a32) as u8;
        px[..3].copy_from_slice(&[pre(r), pre(g), pre(b)]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance of an sRGB colour.
    fn luminance([r, g, b]: [u8; 3]) -> f64 {
        let lin = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
    }

    fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn projector_keeps_black_and_white_and_whitens_off_white() {
        assert_eq!(projector_rgb([0, 0, 0]), [0, 0, 0]);
        assert_eq!(projector_rgb([255, 255, 255]), [255, 255, 255]);
        // A cream or very pale grey slide background reads as white on the projector.
        assert_eq!(projector_rgb([245, 245, 245]), [255, 255, 255]);
    }

    #[test]
    fn projector_tone_only_lightens_near_white_and_never_reverses_order() {
        let Tables([deepen, pale]) = Tables::new();
        for table in [deepen, pale] {
            for w in table.windows(2) {
                assert!(w[0] <= w[1], "the tone curve must not reverse two levels");
            }
        }
        for (i, &v) in deepen.iter().enumerate() {
            assert!(usize::from(v) <= i, "level {i} came out lighter ({v})");
        }
    }

    #[test]
    fn projector_gives_grey_and_pastel_text_more_contrast_on_white() {
        let white = [255, 255, 255];
        for faint in [[128, 128, 128], [150, 150, 150], [180, 180, 180], [91, 155, 213], [112, 173, 71]] {
            let before = contrast(faint, white);
            let after = contrast(projector_rgb(faint), white);
            assert!(after > before * 1.15, "{faint:?}: contrast {before:.2} became {after:.2}");
        }
        // Bright yellows and oranges cannot get much darker without turning brown, but still gain.
        for bright in [[255, 192, 0], [240, 228, 66]] {
            assert!(contrast(projector_rgb(bright), white) > contrast(bright, white), "{bright:?}");
        }
    }

    #[test]
    fn projector_keeps_white_text_on_a_dark_slide_readable() {
        let (text, back) = ([255, 255, 255], [40, 50, 70]);
        assert!(contrast(projector_rgb(text), projector_rgb(back)) >= contrast(text, back));
    }

    #[test]
    fn projector_makes_colours_richer_without_changing_their_hue_family() {
        let [r, g, b] = projector_rgb([200, 120, 120]);
        assert!(r > g && g == b, "a pink stays a red-family colour: {r},{g},{b}");
        assert!(i32::from(r) - i32::from(g) > 80, "and gets further from grey: {r},{g},{b}");
    }

    #[test]
    fn projector_contrast_leaves_transparency_alone() {
        let mut img = Image { width: 3, height: 1, pixels: vec![0, 0, 0, 0, 64, 64, 64, 128, 128, 128, 128, 255] };
        projector_contrast(&mut img);
        assert_eq!(&img.pixels[..4], &[0, 0, 0, 0], "transparent stays transparent");
        assert_eq!(img.pixels[7], 128, "opacity is kept");
        assert!(img.pixels[4] < 64 && img.pixels[4] <= img.pixels[7], "half-clear grey deepens and stays premultiplied");
        let opaque = projector_rgb([128, 128, 128]);
        assert_eq!(&img.pixels[8..11], &opaque, "opaque pixels match projector_rgb");
    }
}
