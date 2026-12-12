//! The colour-blind-safe colour schemes: their accents stay apart under simulated colour blindness.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{builtin_color_schemes, colour_safe_color_schemes, is_colour_safe_scheme};
use crate::colour_vision::{Vision, closest};
use deckcraft_color::Rgba;

#[test]
fn colour_safe_schemes_keep_their_accents_apart_for_colour_blind_eyes() {
    let schemes = colour_safe_color_schemes();
    assert_eq!(schemes.len(), 2);
    for sc in &schemes {
        let accents = &sc.colors[4..10];
        for vision in Vision::ALL {
            let d = closest(accents, vision);
            assert!(d >= 12.0, "{}: two accents are only ΔE {d:.1} apart for {vision:?} vision", sc.name);
        }
    }
}

#[test]
fn colour_safe_schemes_are_offered_with_the_other_colour_schemes() {
    let names: Vec<_> = builtin_color_schemes().into_iter().map(|c| c.name).collect();
    for sc in colour_safe_color_schemes() {
        assert!(names.contains(&sc.name), "{} is missing from Design ▸ Colors", sc.name);
        assert!(is_colour_safe_scheme(&sc.name.to_lowercase()));
    }
    assert!(!is_colour_safe_scheme("Ocean"));
}

#[test]
fn colour_safe_scheme_text_colours_read_on_their_backgrounds() {
    let linear = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let lum = |c: Rgba| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let ratio = |a: Rgba, b: Rgba| {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    for sc in colour_safe_color_schemes() {
        let c = &sc.colors;
        // dk1 on lt1 and dk2 on lt2: body and title text on the light backgrounds.
        assert!(ratio(c[0], c[1]) >= 7.0, "{}", sc.name);
        assert!(ratio(c[2], c[3]) >= 7.0, "{}", sc.name);
        // The first accent (charts, SmartArt, shape fills with white text) is readable with white.
        assert!(ratio(c[4], c[1]) >= 4.5, "{}: accent 1 against white is {:.2}", sc.name, ratio(c[4], c[1]));
    }
}

#[test]
fn the_colour_blind_check_catches_ordinary_office_style_accents() {
    // Typical office-suite accents (blue, orange, grey, gold, light blue, green): fine for most
    // eyes, but orange and green run together for red-blind ones. The check must notice.
    let hex = ["4472C4", "ED7D31", "A5A5A5", "FFC000", "5B9BD5", "70AD47"];
    let accents: Vec<Rgba> = hex.iter().map(|h| Rgba::from_hex(h).unwrap()).collect();
    assert!(closest(&accents, Vision::Normal) >= 12.0);
    assert!(closest(&accents, Vision::Protan) < 12.0);
}
