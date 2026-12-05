//! A teacher's handwriting profile for "Tidy writing": a few samples of each symbol, stored as the
//! strokes themselves (down-sampled), never only as derived features, so a better recogniser never
//! needs the training done again.
//!
//! Each sample is measured against the training box's two guide lines: the baseline and the cap
//! height. Coordinates are whole thousandths of the cap height, `x` from the symbol's left edge,
//! `y` from the baseline (negative is above it), so a profile also records how big each symbol is
//! and where it sits.

use std::collections::BTreeMap;

use egui::{Pos2, pos2};
use serde::{Deserialize, Serialize};

/// The version of the stored format. Newer versions are not read.
pub const PROFILE_VERSION: u32 = 1;

/// The symbols to train, in the order the training screen should ask for them.
pub const DIGITS: &str = "0123456789";
pub const LOWERCASE: &str = "abcdefghijklmnopqrstuvwxyz";
/// `-` is the minus sign and `×` the times sign (the letter x is in [`LOWERCASE`]).
pub const SIGNS: &str = "+-×÷=().,<>?%";
/// Optional: the teacher may skip these.
pub const UPPERCASE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";

/// The most symbols a profile holds.
pub const MAX_SYMBOLS: usize = 96;
/// The most samples kept for one symbol; adding more drops the oldest.
pub const MAX_SAMPLES: usize = 12;
/// The most strokes in one sample.
pub const MAX_STROKES: usize = 8;
/// The most points kept for one sample, over all its strokes.
pub const MAX_POINTS: usize = 96;
/// Text longer than this is not read as a profile.
pub const MAX_JSON_BYTES: usize = 2_000_000;

/// Points a new sample is down-sampled to (about).
const TARGET_POINTS: f32 = 48.0;
const UNIT: f32 = 1000.0;
/// Stored coordinates stay within this many thousandths of the cap height.
const LIMIT: i32 = 8000;
/// Input coordinates beyond this are nonsense and are dropped.
const MAX_COORD: f32 = 1.0e6;

/// The training box's guide lines, in the same space as the strokes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Guide {
    /// The `y` of the line the writing sits on.
    pub baseline: f32,
    /// The height of a capital letter or digit above the baseline.
    pub cap_height: f32,
}

/// One written example of a symbol: strokes as flat `x, y, x, y, …` lists in guide units.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Sample {
    strokes: Vec<Vec<i32>>,
}

impl Sample {
    /// A sample from freehand strokes written against `guide`. `None` if there is no usable ink,
    /// the guide is nonsense or there are more than [`MAX_STROKES`] strokes.
    pub fn capture(strokes: &[Vec<Pos2>], guide: Guide) -> Option<Sample> {
        if !(guide.baseline.is_finite() && guide.cap_height.is_finite() && guide.cap_height > 0.0) {
            return None;
        }
        let clean: Vec<Vec<Pos2>> = strokes.iter().map(|s| clean_stroke(s)).filter(|s| !s.is_empty()).collect();
        if clean.is_empty() || clean.len() > MAX_STROKES {
            return None;
        }
        let left = clean.iter().flatten().map(|p| p.x).fold(f32::INFINITY, f32::min);
        let total: f32 = clean.iter().map(|s| path_length(s)).sum();
        let spacing = (total / TARGET_POINTS).max(guide.cap_height * 0.01);
        let quantise = |v: f32| ((v / guide.cap_height * UNIT).round() as i32).clamp(-LIMIT, LIMIT);
        let strokes = clean
            .iter()
            .map(|s| {
                let most = (MAX_POINTS / clean.len()).max(2);
                resample(s, spacing, most).iter().flat_map(|p| [quantise(p.x - left), quantise(p.y - guide.baseline)]).collect()
            })
            .collect();
        Some(Sample { strokes })
    }

    /// The strokes in guide units: cap height 1, baseline `y = 0`.
    pub fn strokes(&self) -> Vec<Vec<Pos2>> {
        self.strokes.iter().map(|s| s.as_chunks::<2>().0.iter().map(|&[x, y]| pos2(x as f32 / UNIT, y as f32 / UNIT)).collect()).collect()
    }

    /// Whether the sample is within the format's limits (stored text may not be).
    fn is_valid(&self) -> bool {
        let points: usize = self.strokes.iter().map(|s| s.len() / 2).sum();
        !self.strokes.is_empty()
            && self.strokes.len() <= MAX_STROKES
            && points <= MAX_POINTS
            && self.strokes.iter().all(|s| s.len() >= 2 && s.len() % 2 == 0 && s.iter().all(|v| (-LIMIT..=LIMIT).contains(v)))
    }
}

/// Drop points that are not usable numbers.
pub(crate) fn clean_stroke(points: &[Pos2]) -> Vec<Pos2> {
    points.iter().copied().filter(|p| p.x.abs() <= MAX_COORD && p.y.abs() <= MAX_COORD).collect()
}

pub(crate) fn path_length(points: &[Pos2]) -> f32 {
    points.windows(2).map(|w| w.first().zip(w.last()).map_or(0.0, |(a, b)| a.distance(*b))).sum()
}

/// Points about `spacing` apart along a stroke, keeping both ends, at most `most` of them.
pub(crate) fn resample(points: &[Pos2], spacing: f32, most: usize) -> Vec<Pos2> {
    let Some(&first) = points.first() else { return Vec::new() };
    let length = path_length(points);
    if length <= f32::EPSILON || spacing <= 0.0 || most < 2 {
        return vec![first];
    }
    let steps = ((length / spacing).round() as usize).clamp(1, most - 1);
    (0..=steps).map(|i| point_at(points, length * i as f32 / steps as f32)).collect()
}

/// The point `distance` along a stroke.
pub(crate) fn point_at(points: &[Pos2], distance: f32) -> Pos2 {
    let mut left = distance;
    for w in points.windows(2) {
        let [a, b] = w else { continue };
        let step = a.distance(*b);
        if left <= step && step > 0.0 {
            return a.lerp(*b, left / step);
        }
        left -= step;
    }
    points.last().copied().unwrap_or(Pos2::ZERO)
}

/// A teacher's trained handwriting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    symbols: BTreeMap<char, Vec<Sample>>,
}

#[derive(Serialize)]
struct Stored<'a> {
    version: u32,
    symbols: &'a BTreeMap<char, Vec<Sample>>,
}

#[derive(Deserialize)]
struct Loaded {
    version: u32,
    #[serde(default)]
    symbols: BTreeMap<String, serde_json::Value>,
}

impl Profile {
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    /// Add an example of `symbol`. Returns false (and changes nothing) if it cannot be used.
    pub fn add_sample(&mut self, symbol: char, strokes: &[Vec<Pos2>], guide: Guide) -> bool {
        Sample::capture(strokes, guide).is_some_and(|s| self.insert(symbol, s))
    }

    fn insert(&mut self, symbol: char, sample: Sample) -> bool {
        if symbol.is_whitespace() || symbol.is_control() || (!self.symbols.contains_key(&symbol) && self.symbols.len() >= MAX_SYMBOLS) {
            return false;
        }
        let list = self.symbols.entry(symbol).or_default();
        list.push(sample);
        if list.len() > MAX_SAMPLES {
            list.remove(0);
        }
        true
    }

    /// Take back the newest example of `symbol`.
    pub fn remove_last_sample(&mut self, symbol: char) -> bool {
        let Some(list) = self.symbols.get_mut(&symbol) else { return false };
        let removed = list.pop().is_some();
        if list.is_empty() {
            self.symbols.remove(&symbol);
        }
        removed
    }

    pub fn clear_symbol(&mut self, symbol: char) {
        self.symbols.remove(&symbol);
    }

    pub fn samples(&self, symbol: char) -> &[Sample] {
        self.symbols.get(&symbol).map_or(&[], Vec::as_slice)
    }

    /// Every trained symbol with its samples.
    pub fn symbols(&self) -> impl Iterator<Item = (char, &[Sample])> {
        self.symbols.iter().map(|(c, s)| (*c, s.as_slice()))
    }

    pub fn sample_count(&self) -> usize {
        self.symbols.values().map(Vec::len).sum()
    }

    /// Compact JSON, always within [`MAX_JSON_BYTES`].
    pub fn to_json(&self) -> String {
        serde_json::to_string(&Stored { version: PROFILE_VERSION, symbols: &self.symbols }).unwrap_or_default()
    }

    /// Read a stored profile. `None` if the text is not a profile, is too long, comes from a
    /// newer version or holds symbols of which nothing is usable (so the caller can keep it
    /// rather than overwrite it). Damaged samples inside an otherwise good profile are left out.
    pub fn from_json(text: &str) -> Option<Profile> {
        if text.len() > MAX_JSON_BYTES {
            return None;
        }
        let loaded: Loaded = serde_json::from_str(text).ok()?;
        if loaded.version == 0 || loaded.version > PROFILE_VERSION {
            return None;
        }
        let mut profile = Profile::default();
        let stored = !loaded.symbols.is_empty();
        for (key, value) in loaded.symbols {
            let mut chars = key.chars();
            let (Some(symbol), None) = (chars.next(), chars.next()) else { continue };
            let serde_json::Value::Array(list) = value else { continue };
            let skip = list.len().saturating_sub(MAX_SAMPLES);
            for item in list.into_iter().skip(skip) {
                if let Ok(sample) = serde_json::from_value::<Sample>(item)
                    && sample.is_valid()
                {
                    profile.insert(symbol, sample);
                }
            }
        }
        // Something was stored and none of it can be used: refuse, so that it is not written over.
        (!stored || !profile.is_empty()).then_some(profile)
    }
}
