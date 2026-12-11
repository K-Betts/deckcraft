//! How colours look to people with colour blindness, so colour sets offered to teachers (theme
//! colours, Teacher Mode pens) can be checked to stay apart for every pupil.
//!
//! Uses the Machado, Oliveira and Fernandes (2009) full-severity simulations in linear RGB and
//! compares colours by CIE76 ΔE in CIELAB.

use deckcraft_color::Rgba;

/// A kind of colour vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vision {
    Normal,
    /// Red-blind (protanopia).
    Protan,
    /// Green-blind (deuteranopia), the most common.
    Deutan,
    /// Blue-blind (tritanopia), rare.
    Tritan,
}

impl Vision {
    pub const ALL: [Vision; 4] = [Vision::Normal, Vision::Protan, Vision::Deutan, Vision::Tritan];

    fn matrix(self) -> Option<&'static [[f64; 3]; 3]> {
        match self {
            Vision::Normal => None,
            Vision::Protan => Some(&PROTAN),
            Vision::Deutan => Some(&DEUTAN),
            Vision::Tritan => Some(&TRITAN),
        }
    }
}

const PROTAN: [[f64; 3]; 3] = [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]];
const DEUTAN: [[f64; 3]; 3] = [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]];
const TRITAN: [[f64; 3]; 3] = [[1.255528, -0.076749, -0.178779], [-0.078411, 0.930809, 0.147602], [0.004733, 0.691367, 0.303900]];

fn linear(c: u8) -> f64 {
    let c = f64::from(c) / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// CIELAB (D65) of a linear RGB colour.
fn lab([r, g, b]: [f64; 3]) -> [f64; 3] {
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
}

/// `c` in CIELAB as `vision` sees it.
pub fn seen(c: Rgba, vision: Vision) -> [f64; 3] {
    let v = [linear(c.r), linear(c.g), linear(c.b)];
    let v = match vision.matrix() {
        None => v,
        Some(m) => std::array::from_fn(|i| (m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2]).clamp(0.0, 1.0)),
    };
    lab(v)
}

/// The smallest colour difference (CIE76 ΔE) between any two of `colours` as `vision` sees them;
/// infinite with fewer than two colours.
pub fn closest(colours: &[Rgba], vision: Vision) -> f64 {
    let mut min = f64::INFINITY;
    for (i, a) in colours.iter().enumerate() {
        for b in colours.iter().skip(i + 1) {
            let (p, q) = (seen(*a, vision), seen(*b, vision));
            min = min.min(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
        }
    }
    min
}
