//! "Tidy writing": a profile trained on synthetic glyphs reads jittered writing back, and leaves
//! alone whatever it is not sure of.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f32::consts::TAU;

use egui::{Pos2, pos2};

use crate::maths::ink_profile::{Guide, MAX_JSON_BYTES, MAX_POINTS, MAX_SAMPLES, PROFILE_VERSION, Profile};
use crate::maths::ink_recogniser::{CONFIDENCE_FLOOR, Tidy, leave_one_out, tidy};

pub(super) type Strokes = Vec<Vec<Pos2>>;

const TRAINED: &str = "0123457+-×÷=.,()?cCositxyn";

fn line(points: &[(f32, f32)]) -> Vec<Pos2> {
    points.iter().map(|&(x, y)| pos2(x, y)).collect()
}

/// An arc of an ellipse, angles in turns (0 is to the right, going clockwise on screen).
fn arc(cx: f32, cy: f32, rx: f32, ry: f32, from: f32, to: f32) -> Vec<Pos2> {
    (0..=24)
        .map(|i| {
            let a = TAU * (from + (to - from) * i as f32 / 24.0);
            pos2(cx + rx * a.cos(), cy + ry * a.sin())
        })
        .collect()
}

/// A symbol in guide units: cap height 1, baseline 0.
fn glyph(c: char) -> Strokes {
    match c {
        '0' => vec![arc(0.28, -0.5, 0.28, 0.5, -0.25, 0.75)],
        'o' => vec![arc(0.26, -0.28, 0.26, 0.28, -0.25, 0.75)],
        'c' => vec![arc(0.26, -0.28, 0.26, 0.28, -0.1, -0.9)],
        'C' => vec![arc(0.42, -0.5, 0.42, 0.5, -0.1, -0.9)],
        '1' => vec![line(&[(0.0, -0.72), (0.22, -1.0), (0.22, 0.0)])],
        '2' => vec![line(&[(0.02, -0.75), (0.12, -0.96), (0.35, -1.0), (0.52, -0.82), (0.45, -0.58), (0.0, 0.0), (0.55, 0.0)])],
        '3' => vec![line(&[(0.02, -0.9), (0.28, -1.0), (0.5, -0.8), (0.18, -0.53), (0.52, -0.28), (0.3, 0.0), (0.0, -0.1)])],
        '4' => vec![line(&[(0.4, -1.0), (0.0, -0.32), (0.62, -0.32)]), line(&[(0.44, -0.65), (0.44, 0.0)])],
        '5' => vec![
            line(&[(0.06, -1.0), (0.02, -0.55), (0.3, -0.63), (0.52, -0.42), (0.48, -0.14), (0.25, 0.0), (0.0, -0.07)]),
            line(&[(0.06, -1.0), (0.52, -1.0)]),
        ],
        '7' => vec![line(&[(0.0, -1.0), (0.58, -1.0), (0.18, 0.0)])],
        'x' => vec![line(&[(0.0, -0.56), (0.46, 0.0)]), line(&[(0.46, -0.56), (0.0, 0.0)])],
        '×' => vec![line(&[(0.0, -0.68), (0.4, -0.28)]), line(&[(0.4, -0.68), (0.0, -0.28)])],
        '+' => vec![line(&[(0.0, -0.45), (0.52, -0.45)]), line(&[(0.26, -0.71), (0.26, -0.19)])],
        '-' => vec![line(&[(0.0, -0.45), (0.45, -0.45)])],
        '=' => vec![line(&[(0.0, -0.6), (0.5, -0.6)]), line(&[(0.0, -0.32), (0.5, -0.32)])],
        '÷' => vec![line(&[(0.0, -0.45), (0.52, -0.45)]), line(&[(0.26, -0.72), (0.27, -0.71)]), line(&[(0.26, -0.19), (0.27, -0.18)])],
        '.' => vec![line(&[(0.0, -0.03), (0.02, -0.01)])],
        ',' => vec![line(&[(0.1, -0.1), (0.1, 0.01), (0.0, 0.2)])],
        '(' => vec![line(&[(0.24, -1.05), (0.06, -0.8), (0.0, -0.5), (0.06, -0.2), (0.24, 0.05)])],
        ')' => vec![line(&[(0.0, -1.05), (0.18, -0.8), (0.24, -0.5), (0.18, -0.2), (0.0, 0.05)])],
        '?' => {
            vec![line(&[(0.0, -0.8), (0.1, -0.98), (0.35, -1.0), (0.46, -0.8), (0.25, -0.55), (0.23, -0.3)]), line(&[(0.23, -0.03), (0.24, -0.01)])]
        }
        's' => vec![line(&[(0.42, -0.5), (0.22, -0.57), (0.03, -0.45), (0.22, -0.3), (0.4, -0.16), (0.22, 0.0), (0.0, -0.07)])],
        'i' => vec![line(&[(0.05, -0.56), (0.05, 0.0)]), line(&[(0.05, -0.8), (0.06, -0.79)])],
        't' => vec![line(&[(0.16, -0.88), (0.16, -0.08), (0.28, 0.0), (0.36, -0.05)]), line(&[(0.0, -0.58), (0.36, -0.58)])],
        'y' => vec![line(&[(0.0, -0.56), (0.24, -0.06)]), line(&[(0.48, -0.56), (0.06, 0.42)])],
        'n' => vec![line(&[(0.0, -0.56), (0.0, 0.0), (0.0, -0.38), (0.18, -0.55), (0.34, -0.53), (0.42, -0.38), (0.42, 0.0)])],
        _ => Vec::new(),
    }
}

/// Deterministic pseudo-random values in -1..1.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % 2001) as f32 / 1000.0 - 1.0
    }
}

/// `strokes` written `size` tall with the baseline at `at`, wobbling like a finger.
fn write_glyph(strokes: &Strokes, at: Pos2, size: f32, noise: &mut Noise) -> Strokes {
    strokes
        .iter()
        .map(|s| {
            let corners: Vec<Pos2> =
                s.iter().map(|p| pos2(at.x + size * (p.x + 0.015 * noise.next()), at.y + size * (p.y + 0.015 * noise.next()))).collect();
            let mut out = Vec::new();
            for w in corners.windows(2) {
                let steps = (w[0].distance(w[1]) / (size * 0.06)).ceil().max(1.0) as usize;
                for k in 0..steps {
                    let p = w[0].lerp(w[1], k as f32 / steps as f32);
                    out.push(p + egui::vec2(noise.next(), noise.next()) * size * 0.006);
                }
            }
            out.extend(corners.last().copied());
            out
        })
        .collect()
}

fn width(strokes: &Strokes) -> f32 {
    strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max)
}

pub(super) fn write(text: &str, at: Pos2, size: f32, seed: u32) -> Strokes {
    let mut noise = Noise(seed.wrapping_mul(2_654_435_761) | 1);
    let mut x = at.x;
    let mut out = Vec::new();
    for c in text.chars() {
        if c == ' ' {
            x += 0.65 * size;
            continue;
        }
        let g = glyph(c);
        assert!(!g.is_empty(), "no test glyph for {c}");
        out.extend(write_glyph(&g, pos2(x, at.y), size, &mut noise));
        x += (width(&g) + 0.2) * size;
    }
    out
}

pub(super) fn trained() -> Profile {
    let mut profile = Profile::default();
    let guide = Guide { baseline: 300.0, cap_height: 100.0 };
    for (n, c) in TRAINED.chars().enumerate() {
        for k in 0..5 {
            let strokes = write(&c.to_string(), pos2(50.0, 300.0), 100.0, (n * 10 + k + 1) as u32);
            assert!(profile.add_sample(c, &strokes, guide));
        }
    }
    profile
}

fn texts(t: &Tidy) -> Vec<&str> {
    t.lines.iter().map(|l| l.text.as_str()).collect()
}

fn assert_partition(strokes: &Strokes, t: &Tidy) {
    let mut seen: Vec<usize> = t.lines.iter().flat_map(|l| l.stroke_indices.iter().copied()).chain(t.left_as_ink.iter().copied()).collect();
    seen.sort_unstable();
    assert_eq!(seen, (0..strokes.len()).collect::<Vec<_>>());
}

fn read(strokes: &Strokes, profile: &Profile, scale: f32) -> Tidy {
    let t = tidy(strokes, profile, scale);
    assert_partition(strokes, &t);
    for l in &t.lines {
        assert!(l.confidence >= CONFIDENCE_FLOOR && l.confidence <= 1.0);
    }
    t
}

fn expect(text: &str, profile: &Profile) {
    for seed in [101, 202, 303] {
        let strokes = write(text, pos2(40.0, 400.0), 80.0, seed);
        assert_eq!(texts(&read(&strokes, profile, 1.0)), vec![text], "seed {seed}");
    }
}

#[test]
fn reads_sums_with_multi_stroke_characters() {
    let p = trained();
    for text in ["2x+3=7", "12+45", "7-3=4", "(x+1)", "y=2x", "3÷4", "x=5?"] {
        expect(text, &p);
    }
}

#[test]
fn spaces_follow_the_gaps_between_words() {
    let p = trained();
    expect("12 34", &p);
    expect("x + 1 = 5", &p);
    expect("sin x", &p);
}

#[test]
fn lookalikes_follow_their_neighbours_and_size() {
    let p = trained();
    expect("105", &p);
    expect("cos", &p);
    expect("3×4", &p);
    expect("3x", &p);
    expect("3.14", &p);
    expect("1,000", &p);
}

#[test]
fn stroke_order_and_direction_make_no_difference() {
    let p = trained();
    let mut strokes = write("4+5=x", pos2(40.0, 400.0), 80.0, 7);
    let forward = read(&strokes, &p, 1.0);
    strokes.reverse();
    for s in &mut strokes {
        s.reverse();
    }
    let backward = read(&strokes, &p, 1.0);
    assert_eq!(texts(&forward), vec!["4+5=x"]);
    assert_eq!(texts(&backward), vec!["4+5=x"]);
}

#[test]
fn size_does_not_matter_and_the_frame_is_reported() {
    let p = trained();
    for (size, scale) in [(36.0, 0.6), (90.0, 1.0), (260.0, 3.0)] {
        let strokes = write("27+13", pos2(100.0, 500.0), size, 5);
        let t = read(&strokes, &p, scale);
        assert_eq!(texts(&t), vec!["27+13"], "size {size}");
        let l = &t.lines[0];
        assert!((l.baseline - 500.0).abs() < 0.12 * size, "baseline {}", l.baseline);
        assert!((l.height - size).abs() < 0.15 * size, "height {}", l.height);
        assert!(l.bbox.width() > size && !l.stroke_indices.is_empty());
    }
}

#[test]
fn separate_lines_come_out_top_to_bottom() {
    let p = trained();
    let mut strokes = write("x=4", pos2(40.0, 520.0), 70.0, 3);
    strokes.extend(write("2x=2", pos2(40.0, 360.0), 70.0, 4));
    assert_eq!(texts(&read(&strokes, &p, 1.0)), vec!["2x=2", "x=4"]);
}

#[test]
fn a_power_stays_as_ink() {
    let p = trained();
    // Close in, tucked against the corner, further out, and on the baseline's far side (subscript).
    for (dx, dy) in [(42.0, -55.0), (52.0, -70.0), (80.0, -60.0), (46.0, -30.0), (46.0, 20.0), (60.0, 30.0)] {
        let mut strokes = write("x", pos2(100.0, 400.0), 80.0, 11);
        strokes.extend(write("2", pos2(100.0 + dx, 400.0 + dy), 36.0, 12));
        let t = read(&strokes, &p, 1.0);
        assert!(t.lines.is_empty(), "{dx},{dy}: {:?}", texts(&t));
    }
}

#[test]
fn a_power_inside_a_longer_line_keeps_the_whole_line_as_ink() {
    let p = trained();
    let mut strokes = write("y=x", pos2(40.0, 400.0), 80.0, 21);
    let right = strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
    strokes.extend(write("2", pos2(right + 5.0, 360.0), 38.0, 22));
    strokes.extend(write("+1", pos2(right + 45.0, 400.0), 80.0, 23));
    let t = read(&strokes, &p, 1.0);
    assert!(t.lines.is_empty(), "{:?}", texts(&t));
}

#[test]
fn fractions_and_enclosed_writing_stay_as_ink() {
    let p = trained();
    let mut fraction = write("1", pos2(130.0, 300.0), 70.0, 31);
    fraction.push(line(&[(105.0, 320.0), (150.0, 319.0), (200.0, 321.0)]));
    fraction.extend(write("2", pos2(125.0, 415.0), 70.0, 32));
    assert!(read(&fraction, &p, 1.0).lines.is_empty());

    let mut ringed = write("7", pos2(130.0, 400.0), 70.0, 33);
    ringed.push(arc(150.0, 365.0, 70.0, 70.0, 0.0, 1.0));
    assert!(read(&ringed, &p, 1.0).lines.is_empty());

    let mut root = vec![line(&[(80.0, 370.0), (95.0, 365.0), (110.0, 405.0), (125.0, 310.0), (230.0, 310.0)])];
    root.extend(write("2", pos2(145.0, 400.0), 70.0, 34));
    assert!(read(&root, &p, 1.0).lines.is_empty());
}

#[test]
fn scribbles_dividers_and_lone_doubtful_marks_stay_as_ink() {
    let p = trained();
    let mut noise = Noise(99);
    let scribble = vec![(0..120).map(|_| pos2(300.0 + 60.0 * noise.next(), 300.0 + 45.0 * noise.next())).collect::<Vec<_>>()];
    assert!(read(&scribble, &p, 1.0).lines.is_empty());
    for stroke in [line(&[(50.0, 500.0), (400.0, 502.0), (900.0, 499.0)]), line(&[(500.0, 50.0), (501.0, 300.0), (500.0, 700.0)])] {
        assert!(read(&vec![stroke], &p, 1.0).lines.is_empty());
    }
    for lone in ["o", "0", "x", "1", "(", "-", "."] {
        assert!(read(&write(lone, pos2(100.0, 300.0), 80.0, 8), &p, 1.0).lines.is_empty(), "{lone}");
    }
}

#[test]
fn a_lone_digit_that_cannot_be_a_drawing_is_read() {
    let p = trained();
    expect("7", &p);
    expect("4", &p);
}

#[test]
fn a_smaller_line_of_writing_above_is_not_mistaken_for_a_power() {
    let p = trained();
    let mut strokes = write("12", pos2(60.0, 300.0), 50.0, 61);
    strokes.extend(write("345+12", pos2(40.0, 420.0), 80.0, 62));
    assert_eq!(texts(&read(&strokes, &p, 1.0)), vec!["12", "345+12"]);
}

#[test]
fn a_scribble_does_not_stop_a_clear_line_elsewhere() {
    let p = trained();
    let mut strokes = write("4+3=7", pos2(40.0, 200.0), 70.0, 41);
    let count = strokes.len();
    let mut noise = Noise(5);
    strokes.push((0..100).map(|_| pos2(300.0 + 60.0 * noise.next(), 600.0 + 45.0 * noise.next())).collect());
    let t = read(&strokes, &p, 1.0);
    assert_eq!(texts(&t), vec!["4+3=7"]);
    assert_eq!(t.left_as_ink, vec![count]);
}

#[test]
fn an_untrained_symbol_keeps_its_line_as_ink() {
    let mut p = trained();
    p.clear_symbol('7');
    let t = read(&write("2+7", pos2(40.0, 400.0), 80.0, 51), &p, 1.0);
    assert!(t.lines.is_empty(), "{:?}", texts(&t));
}

#[test]
fn half_a_pair_of_brackets_stays_as_ink() {
    let p = trained();
    for text in ["(x+1", "x+1)", ")2("] {
        assert!(read(&write(text, pos2(40.0, 400.0), 80.0, 52), &p, 1.0).lines.is_empty(), "{text}");
    }
}

#[test]
fn a_dot_is_not_swallowed_by_the_digit_beside_it() {
    let p = trained();
    for seed in 0..10 {
        // The dot tucked right against the foot of the 3.
        let mut strokes = write("3", pos2(40.0, 400.0), 80.0, seed);
        let right = strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
        strokes.extend(write(".", pos2(right - 2.0, 398.0), 80.0, seed + 40));
        for l in read(&strokes, &p, 1.0).lines {
            assert_eq!(l.text, "3.", "seed {seed}");
        }
    }
}

#[test]
fn empty_and_broken_input_is_harmless() {
    let p = trained();
    assert_eq!(tidy(&[], &p, 1.0), Tidy::default());
    let broken =
        vec![Vec::new(), vec![pos2(f32::NAN, 1.0)], vec![pos2(f32::INFINITY, f32::NEG_INFINITY)], vec![pos2(5.0, 5.0)], vec![pos2(1.0e30, 0.0)]];
    for scale in [f32::NAN, 0.0, -3.0, f32::INFINITY, 1.0] {
        assert!(read(&broken, &p, scale).lines.is_empty());
    }
    let strokes = write("12", pos2(40.0, 400.0), 80.0, 1);
    assert!(read(&strokes, &Profile::default(), 1.0).lines.is_empty());
    // A stray bad point inside a good stroke is ignored.
    let mut spoilt = strokes.clone();
    spoilt[0].insert(3, pos2(f32::NAN, f32::NAN));
    assert_eq!(texts(&read(&spoilt, &p, 1.0)), vec!["12"]);
    let many = vec![vec![pos2(0.0, 0.0)]; 5000];
    assert_eq!(read(&many, &p, 1.0).left_as_ink.len(), 5000);
}

#[test]
fn profile_round_trips_compactly() {
    let p = trained();
    let json = p.to_json();
    let back = Profile::from_json(&json).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.sample_count(), TRAINED.chars().count() * 5);
    assert!(json.len() < 500 * back.sample_count(), "{} bytes", json.len());
}

#[test]
fn bad_stored_text_is_refused_quietly() {
    let newer = format!("{{\"version\":{},\"symbols\":{{}}}}", PROFILE_VERSION + 1);
    for text in ["", "null", "[]", "{", "{\"version\":0}", "{\"symbols\":{}}", newer.as_str()] {
        assert!(Profile::from_json(text).is_none(), "{text}");
    }
    assert!(Profile::from_json(&" ".repeat(MAX_JSON_BYTES + 1)).is_none());
    let damaged = r#"{"version":1,"symbols":{"a":[[[0,0,10,10]],[[0]],[[0,0,999999,0]],"x",[]],"ab":[[[0,0]]],"b":7}}"#;
    let p = Profile::from_json(damaged).unwrap();
    assert_eq!(p.sample_count(), 1);
}

#[test]
fn profile_size_is_bounded() {
    let guide = Guide { baseline: 0.0, cap_height: 1.0 };
    let mut p = Profile::default();
    let huge = vec![(0..100_000).map(|i| pos2((i % 100) as f32 * 50.0, -((i % 7) as f32) * 50.0)).collect::<Vec<_>>(); 8];
    for k in 0..200 {
        let symbol = char::from_u32(0x100 + k).unwrap();
        p.add_sample(symbol, &huge, guide);
    }
    for _ in 0..40 {
        p.add_sample('\u{100}', &huge, guide);
    }
    assert_eq!(p.samples('\u{100}').len(), MAX_SAMPLES);
    for (_, list) in p.symbols() {
        assert!(list.iter().all(|s| s.strokes().iter().map(Vec::len).sum::<usize>() <= MAX_POINTS));
    }
    // The very worst case: every symbol full of the longest samples.
    for k in 0..96 {
        for _ in 0..MAX_SAMPLES {
            p.add_sample(char::from_u32(0x100 + k).unwrap(), &huge, guide);
        }
    }
    let json = p.to_json();
    assert!(json.len() <= MAX_JSON_BYTES, "{}", json.len());
    assert!(Profile::from_json(&json).is_some());
    assert!(!p.add_sample('z', &huge, guide), "no room for another symbol");
    assert!(!p.add_sample('\u{100}', &huge, Guide { baseline: 0.0, cap_height: 0.0 }));
    assert!(!p.add_sample('\u{100}', &[], guide));
}

#[test]
fn samples_can_be_taken_back() {
    let mut p = trained();
    for _ in 0..5 {
        assert!(p.remove_last_sample('2'));
    }
    assert!(!p.remove_last_sample('2'));
    assert!(p.samples('2').is_empty());
}

#[test]
fn leave_one_out_scores_the_training_and_names_mix_ups() {
    let mut p = trained();
    let good = leave_one_out(&p, 5);
    assert_eq!(good.tested, p.sample_count());
    assert!(good.fraction().unwrap() > 0.95, "{good:?}");
    // Train "z" with the same writing as "2": they should be reported as mixed up.
    let guide = Guide { baseline: 300.0, cap_height: 100.0 };
    for k in 0..5 {
        p.add_sample('z', &write("7", pos2(0.0, 300.0), 100.0, 500 + k), guide);
    }
    let muddled = leave_one_out(&p, 3);
    assert!(muddled.confusions.len() <= 3);
    assert!(muddled.confusions.iter().any(|c| (c.written, c.read_as) == ('z', '7') || (c.written, c.read_as) == ('7', 'z')), "{muddled:?}");
    assert_eq!(leave_one_out(&Profile::default(), 3).fraction(), None);
}

#[test]
fn a_full_profile_reads_a_line_quickly() {
    let mut p = trained();
    let guide = Guide { baseline: 300.0, cap_height: 100.0 };
    // Pad to 70 symbols of 8 samples.
    for k in 0..70_u32 {
        let symbol = TRAINED.chars().nth(k as usize).unwrap_or_else(|| char::from_u32(0x3b1 + k).unwrap());
        let like = TRAINED.chars().nth(k as usize % TRAINED.chars().count()).unwrap();
        while p.samples(symbol).len() < 8 {
            let seed = 1000 + k * 10 + p.samples(symbol).len() as u32;
            p.add_sample(symbol, &write(&like.to_string(), pos2(0.0, 300.0), 100.0, seed), guide);
        }
    }
    let strokes = write("2x+3=7 4x-1=5", pos2(40.0, 400.0), 60.0, 9);
    let start = web_time::Instant::now();
    let _ = read(&strokes, &p, 1.0);
    let took = start.elapsed();
    println!("tidy of one line with 560 samples: {took:?}");
    assert!(took.as_secs_f32() < 2.0, "{took:?}");
}

/// `text` written carelessly: stretched, slanted, uneven in size, spacing and baseline.
fn scrawl(text: &str, amp: f32, seed: u32) -> Strokes {
    let mut n = Noise(seed.wrapping_mul(7919) + text.len() as u32 * 31 + 3);
    let size = 80.0;
    let (stretch, shear) = (1.0 + 0.18 * n.next(), 0.15 * n.next());
    let mut x = 40.0;
    let mut out = Vec::new();
    for c in text.chars() {
        if c == ' ' {
            x += 0.65 * size;
            continue;
        }
        let (this_size, drift) = (size * (1.0 + 0.08 * n.next()), size * 0.05 * n.next());
        let g: Strokes = glyph(c)
            .iter()
            .map(|s| s.iter().map(|q| pos2(q.x * stretch - shear * q.y + amp * n.next(), q.y * (1.0 + amp * n.next()) + amp * n.next())).collect())
            .collect();
        out.extend(write_glyph(&g, pos2(x, 400.0 + drift), this_size, &mut n));
        x += (width(&glyph(c)) * stretch + 0.22 + 0.06 * n.next()) * size;
    }
    out
}

#[test]
fn careless_writing_is_read_correctly_or_left_alone() {
    let p = trained();
    let phrases = ["2x+3=7", "7-3=4", "3÷4", "105", "cos", "3×4", "3.14", "1,000", "5x-2=13", "(x+1)", "4t+7"];
    let (mut read_right, mut total) = (0, 0);
    for amp in [0.02, 0.04, 0.06] {
        for seed in 0..8 {
            for text in phrases {
                let t = read(&scrawl(text, amp, seed), &p, 1.0);
                total += 1;
                if !t.lines.is_empty() {
                    // Part of a line may be left, but what is typed must be what was written.
                    for l in &t.lines {
                        assert_eq!(l.text, text, "amp {amp} seed {seed}");
                    }
                    read_right += 1;
                }
            }
        }
    }
    assert!(read_right * 10 >= total * 7, "{read_right} of {total}");
}

#[test]
fn powers_are_never_run_into_the_line() {
    let p = trained();
    let mut noise = Noise(12345);
    for k in 0..160_u32 {
        let base = ["x", "2x", "y=x", "3", "7", "n", "5", "(x+1)"][k as usize % 8];
        let mut strokes = write(base, pos2(60.0, 400.0), 80.0, k);
        let right = strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
        let power = ["2", "3", "n", "-1"][(k / 8) as usize % 4];
        let at = pos2(right + 12.0 + 22.0 * noise.next(), 338.0 + 18.0 * noise.next());
        strokes.extend(write(power, at, 36.0 + 8.0 * noise.next(), k + 7));
        let t = read(&strokes, &p, 1.0);
        assert!(t.lines.is_empty(), "{base}^{power} (case {k}): {:?}", texts(&t));
    }
}

#[test]
fn random_doodles_are_rarely_taken_for_writing() {
    let p = trained();
    let mut noise = Noise(4242);
    let mut typed = Vec::new();
    for _ in 0..200 {
        let count = 2 + (noise.0 % 4) as usize;
        let strokes: Strokes = (0..count)
            .map(|_| {
                let c = pos2(300.0 + 90.0 * noise.next(), 300.0 + 20.0 * noise.next());
                line(&[(c.x, c.y), (c.x + 50.0 * noise.next(), c.y + 50.0 * noise.next()), (c.x + 50.0 * noise.next(), c.y + 50.0 * noise.next())])
            })
            .collect();
        typed.extend(read(&strokes, &p, 1.0).lines.into_iter().map(|l| l.text));
    }
    assert!(typed.len() <= 3, "{typed:?}");
}

/// Glyphs for digits the usual test profile has not been trained on.
fn extra_glyph(c: char) -> Strokes {
    let six = [line(&[(0.45, -0.95), (0.2, -0.85), (0.05, -0.55), (0.02, -0.25)]), arc(0.27, -0.25, 0.25, 0.25, 0.5, -0.5)].concat();
    match c {
        '6' => vec![six],
        // A 9 is a 6 turned upside down: matching must not rotate.
        '9' => vec![six.iter().map(|p| pos2(0.52 - p.x, -1.0 - p.y)).collect()],
        '8' => vec![[arc(0.27, -0.75, 0.22, 0.25, 0.25, 1.25), arc(0.27, -0.25, 0.27, 0.25, -0.25, 0.75)].concat()],
        c => glyph(c),
    }
}

fn write_extra(text: &str, seed: u32) -> Strokes {
    let mut noise = Noise(seed * 31 + 7);
    let mut x = 40.0;
    let mut out = Vec::new();
    for c in text.chars() {
        let g = extra_glyph(c);
        out.extend(write_glyph(&g, pos2(x, 400.0), 80.0, &mut noise));
        x += (width(&g) + 0.2) * 80.0;
    }
    out
}

#[test]
fn symbols_never_trained_are_not_read_as_something_else() {
    let p = trained();
    for text in ["6+4", "9+1", "x=8", "(9)", "12+8", "68", "x=6", "3×9", "y=9x", "8-3=5"] {
        for seed in 0..6 {
            let t = read(&write_extra(text, seed), &p, 1.0);
            assert!(t.lines.is_empty(), "{text} seed {seed}: {:?}", texts(&t));
        }
    }
}

#[test]
fn six_nine_and_eight_are_told_apart_once_trained() {
    let mut p = trained();
    let guide = Guide { baseline: 300.0, cap_height: 100.0 };
    for c in ['6', '8', '9'] {
        for k in 0..5 {
            assert!(p.add_sample(c, &write_glyph(&extra_glyph(c), pos2(50.0, 300.0), 100.0, &mut Noise(k * 77 + c as u32)), guide));
        }
    }
    for text in ["69", "96", "6+9=8", "889"] {
        assert_eq!(texts(&read(&write_extra(text, 3), &p, 1.0)), vec![text]);
    }
}

#[test]
fn lines_of_working_close_together_are_read_separately() {
    let p = trained();
    for pitch in [1.6_f32, 1.8, 2.0] {
        for seed in 0..5 {
            let mut strokes = write("2x+3=7", pos2(40.0, 200.0), 70.0, seed + 1);
            strokes.extend(write("y=2x", pos2(40.0, 200.0 + 70.0 * pitch), 70.0, seed + 20));
            strokes.extend(write("(x+1)=2", pos2(40.0, 200.0 + 140.0 * pitch), 70.0, seed + 40));
            assert_eq!(texts(&read(&strokes, &p, 1.0)), vec!["2x+3=7", "y=2x", "(x+1)=2"], "pitch {pitch} seed {seed}");
        }
    }
}

#[test]
fn a_power_written_inside_a_line_is_never_dropped_out_of_it() {
    let p = trained();
    let mut noise = Noise(777);
    for k in 0..120_u32 {
        let base = ["x", "y=x", "3", "7", "n", "2x"][k as usize % 6];
        let mut strokes = write(base, pos2(60.0, 400.0), 80.0, k);
        let right = strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
        let at = pos2(right + 8.0 + 16.0 * noise.next().abs(), 330.0 + 25.0 * noise.next());
        let power = write(["2", "3", "n"][(k / 6) as usize % 3], at, 38.0, k + 7);
        let end = power.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
        strokes.extend(power);
        strokes.extend(write("+1", pos2(end + 14.0, 400.0), 80.0, k + 9));
        let t = read(&strokes, &p, 1.0);
        assert!(t.lines.is_empty(), "{base}, case {k}: {:?}", texts(&t));
    }
}

/// `base`, then `extra` written `size` of its height, `gap` to the right and `raise` up (both as
/// fractions of the base's cap height, 80).
fn with_extra(base: &str, extra: &str, size: f32, gap: f32, raise: f32) -> (usize, Strokes) {
    let mut strokes = write(base, pos2(60.0, 400.0), 80.0, 5);
    let count = strokes.len();
    let right = strokes.iter().flatten().map(|p| p.x).fold(0.0, f32::max);
    strokes.extend(write(extra, pos2(right + gap * 80.0, 400.0 - raise * 80.0), 80.0 * size, 9));
    (count, strokes)
}

#[test]
fn a_low_or_large_power_is_never_typed_in_line_with_its_base() {
    let p = trained();
    for base in ["x", "3", "7", "12", "y=x", "(x+1)", "n", "y", "o", "c", "s", "t", "2y", "cos"] {
        for power in ["2", "3", "n"] {
            for (raise, size) in [(0.2, 0.55), (0.2, 0.75), (0.3, 0.75), (0.4, 0.45), (0.4, 0.55), (0.4, 0.75)] {
                for gap in [0.0, 0.1, 0.45, 0.95] {
                    let (count, strokes) = with_extra(base, power, size, gap, raise);
                    for l in read(&strokes, &p, 1.0).lines {
                        let (of_base, of_power) = (l.stroke_indices.iter().any(|&i| i < count), l.stroke_indices.iter().any(|&i| i >= count));
                        assert!(!(of_base && of_power), "{base}^{power} raise {raise} size {size} gap {gap}: {}", l.text);
                    }
                }
            }
        }
    }
}

#[test]
fn a_large_power_beside_a_small_letter_stays_as_ink() {
    let p = trained();
    for power in ["2", "3"] {
        for raise in [0.75, 0.9, 1.05] {
            for size in [0.65, 0.75] {
                for gap in [0.0, 0.1, 0.25] {
                    let (_, strokes) = with_extra("x", power, size, gap, raise);
                    let t = read(&strokes, &p, 1.0);
                    assert!(t.lines.is_empty(), "x^{power} raise {raise} size {size} gap {gap}: {:?}", texts(&t));
                }
            }
        }
    }
}

#[test]
fn an_extra_stroke_is_never_swallowed_by_the_character_it_touches() {
    let p = trained();
    for base in ["(x+1)", "12", "3", "x=1"] {
        for extra in ["2", "1", "-", "c"] {
            for size in [0.25, 0.45] {
                for gap in [-0.2, -0.03, 0.0, 0.05] {
                    for raise in [0.0, 0.4, 0.6] {
                        let (_, strokes) = with_extra(base, extra, size, gap, raise);
                        for l in read(&strokes, &p, 1.0).lines {
                            let swallowed = l.stroke_indices.len() == strokes.len() && l.text.replace(' ', "") == base;
                            assert!(!swallowed, "{base} + {extra} size {size} gap {gap} raise {raise}");
                        }
                    }
                }
            }
        }
    }
}
