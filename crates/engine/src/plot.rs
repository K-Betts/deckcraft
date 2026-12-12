//! Graphs of functions for Insert ▸ Maths ▸ Graph: a small parser for `y = f(x)` as a teacher
//! types it (`x^2 - 3x + 2`, `1/x`, `2^x`, `sin(x)`, `y = 3x³ − 2`) and a sampler that turns the
//! function into the pieces of curve to draw inside a viewing window, breaking it where the function
//! is undefined or jumps (an asymptote) instead of joining across.
//!
//! The GCSE set: + − × ÷, powers, brackets, written-out multiplication (`2x`, `3(x+1)`, `x(x−1)`),
//! `sqrt`, `abs`, `sin`/`cos`/`tan` in degrees, `ln`, `log` (base 10), `exp`, `pi` and `e`.

use std::fmt;

/// A parsed function of `x`.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Num(f64),
    X,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Call(Func, Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Sqrt,
    Abs,
    Ln,
    Log,
    Exp,
}

/// Why a typed function could not be read, in words for the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseError {}

/// The longest function a teacher can type; anything longer is a mistake, not a graph.
const MAX_LEN: usize = 200;
/// How deep brackets and powers may nest (a guard against stack overflow on hostile input).
const MAX_DEPTH: usize = 40;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Num(f64),
    X,
    Const(f64),
    Func(Func),
    Op(char),
    Open,
    Close,
}

const FUNCS: [(&str, Func); 9] = [
    ("sqrt", Func::Sqrt),
    ("sin", Func::Sin),
    ("cos", Func::Cos),
    ("tan", Func::Tan),
    ("abs", Func::Abs),
    ("exp", Func::Exp),
    ("log", Func::Log),
    ("ln", Func::Ln),
    ("√", Func::Sqrt),
];

/// The right-hand side of `y = …` / `f(x) = …`, or the whole text when there is no `=`.
pub fn right_side(text: &str) -> &str {
    match text.split_once('=') {
        Some((_, r)) => r,
        None => text,
    }
}

fn lex(src: &str) -> Result<Vec<Tok>, ParseError> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '°' {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let s: String = chars[start..i].iter().collect();
            let v: f64 = s.parse().map_err(|_| ParseError(format!("`{s}` is not a number")))?;
            out.push(Tok::Num(v));
            continue;
        }
        let rest: String = chars[i..].iter().take(4).collect::<String>().to_lowercase();
        if let Some((name, f)) = FUNCS.iter().find(|(n, _)| rest.starts_with(n)) {
            out.push(Tok::Func(*f));
            i += name.chars().count();
            continue;
        }
        if rest.starts_with("pi") {
            out.push(Tok::Const(std::f64::consts::PI));
            i += 2;
            continue;
        }
        match c {
            'x' | 'X' => out.push(Tok::X),
            'π' => out.push(Tok::Const(std::f64::consts::PI)),
            'e' => out.push(Tok::Const(std::f64::consts::E)),
            '+' => out.push(Tok::Op('+')),
            '-' | '−' | '–' => out.push(Tok::Op('-')),
            '*' | '×' | '·' => out.push(Tok::Op('*')),
            '/' | '÷' => out.push(Tok::Op('/')),
            '^' => out.push(Tok::Op('^')),
            '²' | '³' => {
                out.push(Tok::Op('^'));
                out.push(Tok::Num(if c == '²' { 2.0 } else { 3.0 }));
            }
            '(' | '[' => out.push(Tok::Open),
            ')' | ']' => out.push(Tok::Close),
            _ if c.is_alphabetic() => {
                return Err(ParseError(format!("`{c}` is not something a graph can use: write the function of x, e.g. y = 2x + 1")));
            }
            _ => return Err(ParseError(format!("`{c}` is not understood"))),
        }
        i += 1;
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn deeper(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(ParseError("too many brackets or powers inside each other".into())) } else { Ok(()) }
    }

    fn expr(&mut self) -> Result<Expr, ParseError> {
        self.deeper()?;
        let mut left = self.term()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.at += 1;
            let right = self.term()?;
            left = if op == '+' { Expr::Add(left.into(), right.into()) } else { Expr::Sub(left.into(), right.into()) };
        }
        self.depth -= 1;
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, ParseError> {
        let mut left = self.unary()?;
        loop {
            match self.peek() {
                Some(Tok::Op(op @ ('*' | '/'))) => {
                    let op = *op;
                    self.at += 1;
                    let right = self.unary()?;
                    left = if op == '*' { Expr::Mul(left.into(), right.into()) } else { Expr::Div(left.into(), right.into()) };
                }
                // Written-out multiplication: 2x, 3(x + 1), x sin(x), (x - 1)(x + 2).
                Some(Tok::Num(_) | Tok::X | Tok::Const(_) | Tok::Func(_) | Tok::Open) => {
                    let right = self.power()?;
                    left = Expr::Mul(left.into(), right.into());
                }
                _ => return Ok(left),
            }
        }
    }

    fn unary(&mut self) -> Result<Expr, ParseError> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.at += 1;
                self.deeper()?;
                let e = self.unary()?;
                self.depth -= 1;
                Ok(Expr::Neg(e.into()))
            }
            Some(Tok::Op('+')) => {
                self.at += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    /// A primary, raised to a power if one follows (`-x^2` is `-(x^2)`; `2^-x` is allowed).
    fn power(&mut self) -> Result<Expr, ParseError> {
        let base = self.primary()?;
        if let Some(Tok::Op('^')) = self.peek() {
            self.at += 1;
            self.deeper()?;
            let exp = self.unary()?;
            self.depth -= 1;
            return Ok(Expr::Pow(base.into(), exp.into()));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let Some(t) = self.peek().cloned() else { return Err(ParseError("the function ends too soon".into())) };
        self.at += 1;
        match t {
            Tok::Num(v) | Tok::Const(v) => Ok(Expr::Num(v)),
            Tok::X => Ok(Expr::X),
            Tok::Open => {
                let e = self.expr()?;
                match self.peek() {
                    Some(Tok::Close) => {
                        self.at += 1;
                        Ok(e)
                    }
                    _ => Err(ParseError("a bracket is not closed".into())),
                }
            }
            // sin(x), sin x, sin 2x (the argument is one factor, or a bracket).
            Tok::Func(f) => {
                self.deeper()?;
                let arg = if matches!(self.peek(), Some(Tok::Open)) {
                    // Only the bracket: a power after it raises the whole function, sin(x)^2.
                    self.primary()?
                } else {
                    let mut a = self.power()?;
                    while matches!(self.peek(), Some(Tok::X | Tok::Const(_))) {
                        let b = self.power()?;
                        a = Expr::Mul(a.into(), b.into());
                    }
                    a
                };
                self.depth -= 1;
                Ok(Expr::Call(f, arg.into()))
            }
            Tok::Close => Err(ParseError("there is a `)` with no `(`".into())),
            Tok::Op(c) => Err(ParseError(format!("`{c}` needs something before it"))),
        }
    }
}

/// Read a function of `x` as typed (`y = ` in front is optional).
pub fn parse(text: &str) -> Result<Expr, ParseError> {
    if text.chars().count() > MAX_LEN {
        return Err(ParseError("that is too long for a graph".into()));
    }
    // Only `y =` or `f(x) =` in front: anything else (`2y = …`, `x = 3`) would draw a different line.
    if let Some((left, _)) = text.split_once('=') {
        let left: String = left.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase();
        if !matches!(left.as_str(), "" | "y" | "f(x)" | "g(x)" | "h(x)") {
            return Err(ParseError("start with y = (or f(x) =), e.g. y = 2x + 1: make y the subject first".into()));
        }
    }
    let side = right_side(text);
    if side.trim().is_empty() {
        return Err(ParseError("type a function of x, e.g. y = x^2 - 3".into()));
    }
    let toks = lex(side)?;
    let mut p = Parser { toks, at: 0, depth: 0 };
    let e = p.expr()?;
    if p.at < p.toks.len() {
        return Err(ParseError(match p.toks[p.at] {
            Tok::Close => "there is a `)` with no `(`".into(),
            _ => "something after the end is not understood".into(),
        }));
    }
    Ok(e)
}

impl Expr {
    /// The value at `x`; NaN or ±∞ where the function is undefined. Trig works in degrees.
    pub fn eval(&self, x: f64) -> f64 {
        match self {
            Expr::Num(v) => *v,
            Expr::X => x,
            Expr::Neg(a) => -a.eval(x),
            Expr::Add(a, b) => a.eval(x) + b.eval(x),
            Expr::Sub(a, b) => a.eval(x) - b.eval(x),
            Expr::Mul(a, b) => a.eval(x) * b.eval(x),
            Expr::Div(a, b) => {
                let d = b.eval(x);
                if d == 0.0 { f64::NAN } else { a.eval(x) / d }
            }
            Expr::Pow(a, b) => pow(a.eval(x), b, x),
            Expr::Call(f, a) => {
                let v = a.eval(x);
                match f {
                    Func::Sin => exact_trig(v.to_radians().sin()),
                    Func::Cos => exact_trig(v.to_radians().cos()),
                    Func::Tan => {
                        // 90°, 270°, …: undefined, not a huge number from rounding.
                        let r = (v / 90.0).round();
                        if (v - r * 90.0).abs() < 1e-9 && (r as i64).rem_euclid(2) == 1 { f64::NAN } else { exact_trig(v.to_radians().tan()) }
                    }
                    Func::Sqrt => v.sqrt(),
                    Func::Abs => v.abs(),
                    Func::Ln => {
                        if v > 0.0 {
                            v.ln()
                        } else {
                            f64::NAN
                        }
                    }
                    Func::Log => {
                        if v > 0.0 {
                            v.log10()
                        } else {
                            f64::NAN
                        }
                    }
                    Func::Exp => v.exp(),
                }
            }
        }
    }
}

/// sin 180° is 0, not 1.2e-16.
fn exact_trig(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { v }
}

/// `a^b`, with a negative base raised to an odd root as a teacher expects (`x^(1/3)` of −8 is −2).
fn pow(a: f64, b: &Expr, x: f64) -> f64 {
    let e = b.eval(x);
    let constant = !mentions_x(b);
    if a < 0.0 && constant && e.fract() != 0.0 {
        // 1/3, 1/5, …: an odd root of a negative number is real.
        let inv = 1.0 / e;
        if (inv - inv.round()).abs() < 1e-9 && (inv.round() as i64).rem_euclid(2) == 1 {
            return -(-a).powf(e);
        }
    }
    if a == 0.0 && e < 0.0 && constant {
        return f64::NAN;
    }
    a.powf(e)
}

fn mentions_x(e: &Expr) -> bool {
    match e {
        Expr::Num(_) => false,
        Expr::X => true,
        Expr::Neg(a) | Expr::Call(_, a) => mentions_x(a),
        Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Mul(a, b) | Expr::Div(a, b) | Expr::Pow(a, b) => mentions_x(a) || mentions_x(b),
    }
}

/// The viewing window in maths units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub x_min: f64,
    pub x_max: f64,
    pub y_min: f64,
    pub y_max: f64,
}

impl Window {
    pub fn is_valid(&self) -> bool {
        [self.x_min, self.x_max, self.y_min, self.y_max].iter().all(|v| v.is_finite() && v.abs() < 1e9)
            && self.x_max > self.x_min
            && self.y_max > self.y_min
    }
}

/// How many steps the curve is sampled in across the window (then refined at sharp turns).
const SAMPLES: usize = 600;

/// Whether the function is continuous enough between `a` and `b` to draw a line between them:
/// false across an asymptote (or a jump), found by halving the gap until the rise is small (joined)
/// or the halving runs out while the rise stays large (unbounded: broken).
struct Joiner<'a> {
    f: &'a Expr,
    w: Window,
    tol: f64,
    /// Evaluations left: a pathological function (sin(1/x)) is drawn broken, never slowly.
    budget: usize,
}

impl Joiner<'_> {
    fn joined(&mut self, a: f64, b: f64, ya: f64, yb: f64, depth: u32) -> bool {
        if !(ya.is_finite() && yb.is_finite()) {
            return false;
        }
        if (yb - ya).abs() <= self.tol {
            return true;
        }
        // Both ends beyond the same edge: nothing between them is drawn either way.
        if (ya > self.w.y_max && yb > self.w.y_max) || (ya < self.w.y_min && yb < self.w.y_min) {
            return true;
        }
        if depth == 0 || self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        let m = 0.5 * (a + b);
        let ym = self.f.eval(m);
        if !ym.is_finite() {
            return false;
        }
        self.joined(a, m, ya, ym, depth - 1) && self.joined(m, b, ym, yb, depth - 1)
    }
}

/// The curve of `f` in `w` as pieces of (x, y) points in maths units, each piece to be drawn as
/// one joined line. The curve is broken where `f` is undefined or jumps, and clipped to the
/// window, so nothing is drawn outside it and no line is drawn down an asymptote.
pub fn sample(f: &Expr, w: Window) -> Vec<Vec<[f64; 2]>> {
    if !w.is_valid() {
        return vec![];
    }
    let n = SAMPLES;
    let xs: Vec<f64> = (0..=n).map(|i| w.x_min + (w.x_max - w.x_min) * i as f64 / n as f64).collect();
    let ys: Vec<f64> = xs.iter().map(|&x| f.eval(x)).collect();
    // A rise of 1% of the window's height between neighbours is drawn as a straight line.
    let tol = (w.y_max - w.y_min) * 0.01;
    let mut j = Joiner { f, w, tol, budget: 200_000 };
    let mut pieces: Vec<Vec<[f64; 2]>> = vec![];
    let mut cur: Vec<[f64; 2]> = vec![];
    let flush = |cur: &mut Vec<[f64; 2]>, pieces: &mut Vec<Vec<[f64; 2]>>| {
        if cur.len() >= 2 {
            pieces.push(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    for i in 0..n {
        let (a, b, ya, yb) = (xs[i], xs[i + 1], ys[i], ys[i + 1]);
        if !j.joined(a, b, ya, yb, 30) {
            flush(&mut cur, &mut pieces);
            continue;
        }
        // Refine steep parts so the straight pieces stay close to the curve.
        let mut seg = vec![[a, ya]];
        let steps = (((yb - ya).abs() / tol).ceil() as usize).clamp(1, 64);
        for k in 1..steps {
            let x = a + (b - a) * k as f64 / steps as f64;
            let y = f.eval(x);
            if y.is_finite() {
                seg.push([x, y]);
            }
        }
        seg.push([b, yb]);
        for pair in seg.windows(2) {
            match clip(pair[0], pair[1], w) {
                Some((p, q, cut_start, cut_end)) => {
                    if cut_start || cur.is_empty() {
                        flush(&mut cur, &mut pieces);
                        cur.push(p);
                    }
                    if cur.last() != Some(&q) {
                        cur.push(q);
                    }
                    if cut_end {
                        flush(&mut cur, &mut pieces);
                    }
                }
                None => flush(&mut cur, &mut pieces),
            }
        }
    }
    flush(&mut cur, &mut pieces);
    pieces.into_iter().map(|p| simplify(&p, w)).collect()
}

/// The part of the segment `p`–`q` inside the window (Liang–Barsky), and whether each end was cut.
fn clip(p: [f64; 2], q: [f64; 2], w: Window) -> Option<([f64; 2], [f64; 2], bool, bool)> {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for (pp, qq) in [(-dx, p[0] - w.x_min), (dx, w.x_max - p[0]), (-dy, p[1] - w.y_min), (dy, w.y_max - p[1])] {
        if pp == 0.0 {
            if qq < 0.0 {
                return None;
            }
        } else {
            let r = qq / pp;
            if pp < 0.0 {
                t0 = t0.max(r);
            } else {
                t1 = t1.min(r);
            }
        }
    }
    if t0 > t1 {
        return None;
    }
    let at = |t: f64| [p[0] + dx * t, p[1] + dy * t];
    Some((at(t0), at(t1), t0 > 0.0, t1 < 1.0))
}

/// Drop points that lie (almost) on the line through their neighbours: 1/2000 of the window.
fn simplify(pts: &[[f64; 2]], w: Window) -> Vec<[f64; 2]> {
    let (sx, sy) = (1.0 / (w.x_max - w.x_min), 1.0 / (w.y_max - w.y_min));
    let norm: Vec<[f64; 2]> = pts.iter().map(|p| [p[0] * sx, p[1] * sy]).collect();
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (pa, pb) = (norm[a], norm[b]);
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len = dx.hypot(dy).max(1e-12);
        let (mut best, mut at) = (0.0, a);
        for (i, p) in norm.iter().enumerate().take(b).skip(a + 1) {
            let d = ((p[0] - pa[0]) * dy - (p[1] - pa[1]) * dx).abs() / len;
            if d > best {
                best = d;
                at = i;
            }
        }
        if best > 0.0005 {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    pts.iter().zip(keep).filter_map(|(p, k)| k.then_some(*p)).collect()
}

/// A step between grid lines that gives at most `max` lines across `span`: 1, 2 or 5 × 10ⁿ.
pub fn nice_step(span: f64, max: usize) -> f64 {
    if !(span.is_finite() && span > 0.0) {
        return 1.0;
    }
    let raw = span / max.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag);
    // Whole numbers when the window is wide enough for them: −5 to 5 goes up in ones, not halves.
    if span >= 4.0 { step.max(1.0) } else { step }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(s: &str) -> Expr {
        parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn reads_the_gcse_set_as_typed() {
        let cases: [(&str, f64, f64); 22] = [
            ("y = 2x + 1", 3.0, 7.0),
            ("y=x^2-3x+2", 4.0, 6.0),
            ("x² − 3x + 2", 1.0, 0.0),
            ("y = -x^2", 3.0, -9.0),
            ("y = x^3 - 2x", 2.0, 4.0),
            ("y = 2x³", -1.0, -2.0),
            ("y = 1/x", 4.0, 0.25),
            ("y = 3/(x - 2)", 5.0, 1.0),
            ("y = 2^x", 3.0, 8.0),
            ("y = 2^-x", 3.0, 0.125),
            ("y = (1/2)^x", 2.0, 0.25),
            ("y = e^x", 0.0, 1.0),
            ("y = sin(x)", 90.0, 1.0),
            ("y = sin x", 30.0, 0.5),
            ("y = cos(x)", 180.0, -1.0),
            ("y = tan x", 45.0, 1.0),
            ("y = 2sin(2x)", 45.0, 2.0),
            ("y = (x - 1)(x + 2)", 2.0, 4.0),
            ("y = 3(x + 1)", 1.0, 6.0),
            ("y = x(x - 4)", 5.0, 5.0),
            ("f(x) = sqrt(x)", 9.0, 3.0),
            ("y = 4 ÷ x × 2", 2.0, 4.0),
        ];
        for (src, x, want) in cases {
            let got = f(src).eval(x);
            assert!((got - want).abs() < 1e-9, "{src} at x = {x}: {got}, want {want}");
        }
    }

    #[test]
    fn precedence_is_the_usual_one() {
        assert!(close(f("2 + 3 * x").eval(2.0), 8.0));
        assert!(close(f("-x^2").eval(2.0), -4.0));
        assert!(close(f("2^3^2").eval(0.0), 512.0), "powers go right to left");
        assert!(close(f("x/2x").eval(3.0), 4.5), "x/2x is (x/2)·x, as a calculator reads it");
        assert!(close(f("1 - -x").eval(2.0), 3.0));
    }

    #[test]
    fn a_power_after_a_bracketed_function_raises_the_whole_function() {
        assert!(close(f("sin(x)^2").eval(30.0), 0.25));
        assert!(close(f("cos(x)²").eval(60.0), 0.25));
        assert!(f("sqrt(x + 1)^2").eval(-3.0).is_nan());
        assert!(close(f("2sqrt(x)^3").eval(4.0), 16.0));
        // Without brackets the power belongs to the x, as written.
        assert!(close(f("sin x^2").eval(10.0), 100f64.to_radians().sin()));
    }

    #[test]
    fn only_a_plain_left_side_is_accepted() {
        for ok in ["y = x", "Y=x", "f(x) = x", "g (x) = x", "= x", "x"] {
            assert!(parse(ok).is_ok(), "{ok:?}");
        }
        for bad in ["2y = x + 4", "x = 3", "y + x = 5", "x^2 = y", "y = x = 2"] {
            assert!(parse(bad).is_err(), "{bad:?} would draw a different line from the one typed");
        }
    }

    #[test]
    fn undefined_points_are_not_numbers() {
        assert!(f("1/x").eval(0.0).is_nan());
        assert!(f("tan x").eval(90.0).is_nan());
        assert!(f("tan x").eval(-270.0).is_nan());
        assert!(f("sqrt(x)").eval(-1.0).is_nan());
        assert!(f("ln x").eval(0.0).is_nan());
        assert!(close(f("x^(1/3)").eval(-8.0), -2.0));
    }

    #[test]
    fn mistakes_say_what_is_wrong() {
        for bad in ["", "y = ", "y = 2a + 1", "y = (x + 1", "y = x + 1)", "y = 3 +", "y = * 2", "y = x $ 2"] {
            assert!(parse(bad).is_err(), "{bad:?} should not parse");
        }
        assert!(parse(&"(".repeat(100)).is_err(), "deep nesting is refused, not a crash");
        assert!(parse(&"x+".repeat(150)).is_err(), "too long");
    }

    const W: Window = Window { x_min: -5.0, x_max: 5.0, y_min: -5.0, y_max: 5.0 };

    fn on_curve(e: &Expr, pieces: &[Vec<[f64; 2]>], w: Window) {
        let tol = (w.y_max - w.y_min) * 0.002;
        for p in pieces {
            for q in p {
                assert!(q[0] >= w.x_min - 1e-9 && q[0] <= w.x_max + 1e-9 && q[1] >= w.y_min - 1e-9 && q[1] <= w.y_max + 1e-9, "{q:?} outside");
                // Every point is on the curve (clipped ends are on the chord, within tolerance).
                let y = e.eval(q[0]);
                assert!((y - q[1]).abs() < tol || q[1] <= w.y_min + 1e-9 || q[1] >= w.y_max - 1e-9, "({}, {}) is not on the curve ({y})", q[0], q[1]);
            }
            // Between neighbours the chord stays close to the curve.
            for pair in p.windows(2) {
                let m = 0.5 * (pair[0][0] + pair[1][0]);
                let chord = 0.5 * (pair[0][1] + pair[1][1]);
                let y = e.eval(m);
                assert!((y - chord).abs() < (w.y_max - w.y_min) * 0.01, "chord at x = {m}: {chord} vs {y}");
            }
        }
    }

    #[test]
    fn a_quadratic_is_one_accurate_piece_through_its_roots_and_vertex() {
        let e = f("y = x^2 - 3x + 2");
        let pieces = sample(&e, W);
        // It leaves the top of the window on both sides: one piece from y = 5 down and back up.
        assert_eq!(pieces.len(), 1, "{pieces:?}");
        on_curve(&e, &pieces, W);
        let p = &pieces[0];
        assert!(close(p[0][1], 5.0) && close(p.last().unwrap()[1], 5.0), "ends on the window's top edge: {:?} {:?}", p[0], p.last());
        // Roots at x = 1 and 2 and the vertex (1.5, −0.25) are on the drawn line.
        for x in [1.0, 2.0, 1.5] {
            let y = interpolate(p, x);
            assert!((y - e.eval(x)).abs() < 0.01, "at {x}: {y}");
        }
        assert!(p.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min) < -0.24);
    }

    fn interpolate(p: &[[f64; 2]], x: f64) -> f64 {
        let i = p.windows(2).position(|w| w[0][0] <= x && x <= w[1][0]).expect("x in range");
        let (a, b) = (p[i], p[i + 1]);
        a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0])
    }

    #[test]
    fn a_straight_line_is_two_points() {
        let e = f("y = 2x + 1");
        let pieces = sample(&e, W);
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].len(), 2, "{:?}", pieces[0]);
        let [a, b] = [pieces[0][0], pieces[0][1]];
        assert!(close(a[0], -3.0) && close(a[1], -5.0), "{a:?}");
        assert!(close(b[0], 2.0) && close(b[1], 5.0), "{b:?}");
    }

    #[test]
    fn the_reciprocal_breaks_at_its_asymptote() {
        for src in ["y = 1/x", "y = 1/x^2", "y = 3/(x - 1.5)", "y = -2/(x + 0.3)"] {
            let e = f(src);
            let pieces = sample(&e, W);
            on_curve(&e, &pieces, W);
            let asym = match src {
                "y = 3/(x - 1.5)" => 1.5,
                "y = -2/(x + 0.3)" => -0.3,
                _ => 0.0,
            };
            assert_eq!(pieces.len(), 2, "{src}: {pieces:?}");
            for p in &pieces {
                let left = p.iter().all(|q| q[0] < asym);
                let right = p.iter().all(|q| q[0] > asym);
                assert!(left || right, "{src}: a piece crosses x = {asym}");
            }
        }
    }

    #[test]
    fn tan_breaks_at_every_asymptote_in_degrees() {
        let w = Window { x_min: -180.0, x_max: 360.0, y_min: -5.0, y_max: 5.0 };
        let e = f("y = tan x");
        let pieces = sample(&e, w);
        on_curve(&e, &pieces, w);
        // Asymptotes at −90, 90 and 270: four branches.
        assert_eq!(pieces.len(), 4, "{}", pieces.len());
        for p in &pieces {
            for a in [-90.0, 90.0, 270.0] {
                assert!(p.iter().all(|q| q[0] < a) || p.iter().all(|q| q[0] > a), "a branch crosses {a}");
            }
        }
        // tan 45 = 1 is on the curve.
        let p = pieces.iter().find(|p| p[0][0] < 45.0 && p.last().unwrap()[0] > 45.0).expect("branch through 45");
        assert!((interpolate(p, 45.0) - 1.0).abs() < 0.02);
    }

    #[test]
    fn sine_cubic_and_exponential_stay_whole_and_accurate() {
        let trig = Window { x_min: 0.0, x_max: 360.0, y_min: -1.5, y_max: 1.5 };
        for (src, w) in [("y = sin x", trig), ("y = cos(x)", trig), ("y = x^3 - 4x", W), ("y = 2^x", W), ("y = 0.5^x - 3", W)] {
            let e = f(src);
            let pieces = sample(&e, w);
            on_curve(&e, &pieces, w);
            assert_eq!(pieces.len(), 1, "{src}");
        }
        let p = &sample(&f("y = sin x"), trig)[0];
        assert!((interpolate(p, 90.0) - 1.0).abs() < 0.01 && interpolate(p, 180.0).abs() < 0.01);
    }

    #[test]
    fn a_curve_leaving_and_coming_back_is_two_pieces() {
        // x² − 7 leaves the bottom of a window that starts at −5.
        let e = f("y = x^2 - 7");
        let pieces = sample(&e, W);
        on_curve(&e, &pieces, W);
        assert_eq!(pieces.len(), 2, "{pieces:?}");
    }

    #[test]
    fn undefined_regions_are_left_out() {
        let e = f("y = sqrt(x)");
        let pieces = sample(&e, W);
        assert_eq!(pieces.len(), 1);
        assert!(pieces[0].iter().all(|q| q[0] >= 0.0));
        assert!(sample(&e, Window { x_min: 1.0, x_max: 0.0, ..W }).is_empty(), "an empty window draws nothing");
    }

    #[test]
    fn grid_steps_are_round() {
        assert_eq!(nice_step(10.0, 20), 1.0);
        assert_eq!(nice_step(540.0, 20), 50.0);
        assert_eq!(nice_step(3.0, 20), 0.2);
        assert_eq!(nice_step(0.0, 20), 1.0);
    }
}
