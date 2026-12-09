//! Typed maths becoming a real equation: a word such as `x^2` as you type it, or the selected
//! text on request.

use crate::equation::Expr;

use super::{Arc, Result, Run, RunKind, RunProps, Session, TextBody, TextSel, Value, bad, body_mut, body_of, ed, edit_text, ok};

/// Whether a typed word is clearly maths: a power or a square root, and nothing a web address,
/// a file name, a date or an ordinary word would have. `/`, `*` and `_` alone are never enough.
fn is_maths(word: &str) -> bool {
    let chars: Vec<char> = word.chars().collect();
    if !(word.contains('^') || word.contains("sqrt(")) || !chars.iter().all(|c| c.is_ascii_alphanumeric() || "^()+-*/=.<>π√−×÷".contains(*c)) {
        return false;
    }
    if word.split(|c: char| !c.is_ascii_alphabetic()).any(|letters| letters.len() > 3 && letters != "sqrt") || word.contains("sqrt()") {
        return false;
    }
    let mut depth = 0_i32;
    for (i, c) in chars.iter().enumerate() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '^' => {
                let base = i.checked_sub(1).and_then(|j| chars.get(j)).is_some_and(|b| b.is_alphanumeric() || *b == ')');
                let power = chars.get(i + 1).is_some_and(|p| p.is_alphanumeric() || "(-−".contains(*p));
                if !base || !power {
                    return false;
                }
            }
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}

/// `e` with the units of length in it as upright text: `mm`, `cm` and `km` anywhere, and `m` only
/// after a number (`12m^2`, or `3 m^2` with `after_number`), because on its own it is a variable.
fn upright_units(e: Expr, after_number: bool) -> Expr {
    let items = match e {
        Expr::Row(items) => items,
        one => vec![one],
    };
    let number = |e: &Expr| matches!(e, Expr::Text(t) if t.ends_with(|c: char| c.is_ascii_digit()));
    // The letter an item is, alone or as the base of a power.
    let letter = |e: &Expr| match e {
        Expr::Var(c) => Some(*c),
        Expr::Script { base, .. } => match **base {
            Expr::Var(c) => Some(c),
            _ => None,
        },
        _ => None,
    };
    let mut out: Vec<Expr> = Vec::with_capacity(items.len());
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        let starts_word = !matches!(out.last(), Some(Expr::Var(_)));
        let (unit, item) = match item {
            Expr::Var(c @ ('c' | 'm' | 'k')) if starts_word && items.peek().and_then(letter) == Some('m') => match items.next() {
                Some(second) => (format!("{c}m"), second),
                None => (String::new(), Expr::Var(c)),
            },
            other if letter(&other) == Some('m') && out.last().map_or(after_number, number) => ("m".to_string(), other),
            other => (String::new(), other),
        };
        out.push(match item {
            _ if unit.is_empty() => item,
            Expr::Script { sub, sup, .. } => Expr::Script { base: Box::new(Expr::Func(unit)), sub, sup },
            _ => Expr::Func(unit),
        });
    }
    match <[Expr; 1]>::try_from(out) {
        Ok([one]) => one,
        Err(many) => Expr::Row(many),
    }
}

/// The equation run for `source`, in the formatting `keep`. `None` if it does not read as a
/// whole equation.
fn math_run(source: &str, keep: &RunProps, after_number: bool, alone: bool) -> Option<Run> {
    let parsed = upright_units(crate::equation::parse(source), after_number);
    if crate::equation::to_plain(&parsed).is_empty() || crate::equation::has_empty(&parsed) {
        return None;
    }
    Some(equation_run(&parsed, keep, keep.size, alone))
}

/// An equation run in the formatting `keep`, its maths set at `size` points. An equation that is
/// all its line holds is a display equation (`m:oMathPara`, as PowerPoint makes one in an empty
/// line); one among words is inline (`m:oMath`), so it flows with the sentence.
fn equation_run(parsed: &Expr, keep: &RunProps, size: Option<f64>, alone: bool) -> Run {
    let omml = if alone { crate::equation::to_omml_sized(parsed, size) } else { crate::equation::to_omml_inline_sized(parsed, size) };
    Run {
        text: crate::equation::to_plain(parsed),
        props: RunProps { font: Some("Cambria Math".into()), ..keep.clone() },
        kind: RunKind::Math { omml },
    }
}

/// Whether the characters of `line` outside `start..stop` are only spaces.
fn alone_on_line(line: &[char], start: usize, stop: usize) -> bool {
    line.iter().enumerate().all(|(i, c)| (start..stop).contains(&i) || c.is_whitespace())
}

/// Whether the word before character `start` of `line` is a number.
fn follows_number(line: &[char], start: usize) -> bool {
    let before = line.get(..start).unwrap_or_default();
    let word = before.iter().rev().skip_while(|c| c.is_whitespace()).take_while(|c| !c.is_whitespace());
    let mut digit = false;
    word.into_iter().all(|c| {
        digit |= c.is_ascii_digit();
        c.is_ascii_digit() || ".,".contains(*c)
    }) && digit
}

/// Whether any of the characters `a..b` of paragraph `para` are already an equation or a field.
fn has_special(body: &TextBody, para: usize, a: usize, b: usize) -> bool {
    let Some(p) = body.paragraphs.get(para) else { return true };
    let mut at = 0;
    p.runs.iter().any(|r| {
        let start = at;
        at += r.char_len();
        r.kind != RunKind::Text && start < b && a < at
    })
}

/// What the last conversion replaced, so Backspace straight after it puts the typing back.
#[derive(Clone, Debug)]
pub struct AutoMath {
    sel: TextSel,
    typed: String,
    props: RunProps,
    start: usize,
    len: usize,
    revision: u64,
}

/// After a space, tab or new line: turn the word before it into an equation if it is clearly
/// maths. Punctuation does not count, so `x^2.5` can be finished. `true` when it changed.
pub(super) fn auto_equation(s: &mut Session) -> Result<bool> {
    let st = s.doc()?;
    let Some(t) = st.selection.text.clone().filter(|t| !t.notes && !t.is_range()) else { return Ok(false) };
    let Some(body) = body_of(st, &t) else { return Ok(false) };
    // The new line case: the caret is at the start of the next paragraph.
    let (para, end, new_line) = match t.caret {
        (p, 0) if p > 0 => (p - 1, body.paragraphs.get(p - 1).map_or(0, |q| q.char_len()), true),
        (p, c) => (p, c, false),
    };
    let line: Vec<char> = body.paragraphs.get(para).map(|p| p.text().chars().collect()).unwrap_or_default();
    let mut word_end = end;
    if !new_line {
        if !end.checked_sub(1).and_then(|i| line.get(i)).is_some_and(|c| c.is_whitespace()) {
            return Ok(false);
        }
        word_end -= 1;
    }
    let mut start = word_end;
    while start > 0 && line.get(start - 1).is_some_and(|c| !c.is_whitespace()) {
        start -= 1;
    }
    let whole: String = line.get(start..word_end).map(|w| w.iter().collect()).unwrap_or_default();
    let word = whole.trim_end_matches(|c: char| ".,;:!?".contains(c));
    let stop = start + word.chars().count();
    if !is_maths(word) || has_special(body, para, start, stop) {
        return Ok(false);
    }
    let props = ed::props_at(body, (para, start + 1));
    let Some(run) = math_run(word, &props, follows_number(&line, start), alone_on_line(&line, start, stop)) else { return Ok(false) };
    let (typed, len) = (word.to_string(), run.char_len());
    let st = s.doc_mut()?;
    let mut d = (*st.doc).clone();
    let sel = st.selection.clone();
    let Some(b) = body_mut(&mut d, &sel, &t) else { return Ok(false) };
    ed::delete(b, (para, start), (para, stop));
    ed::insert_run(b, (para, start), run);
    st.doc = Arc::new(d);
    let caret = if new_line { t.caret } else { (para, (end + len).saturating_sub(stop - start)) };
    if let Some(tt) = st.selection.text.as_mut() {
        tt.caret = caret;
        tt.anchor = caret;
    }
    st.revision += 1;
    // Backspace after a new line takes the new line away, as ever.
    st.auto_math = match (new_line, st.selection.text.clone()) {
        (false, Some(sel)) => Some(AutoMath { sel, typed, props, start, len, revision: st.revision }),
        _ => None,
    };
    if t.cell.is_none() {
        super::fit_text_box(s, t.shape)?;
    }
    Ok(true)
}

/// Backspace right after a word became an equation: the word comes back as typed. `false` when
/// the last change was anything else.
pub(super) fn undo_auto_equation(s: &mut Session) -> Result<bool> {
    let st = s.doc_mut()?;
    let Some(a) = st.auto_math.take() else { return Ok(false) };
    if a.revision != st.revision || st.selection.text.as_ref() != Some(&a.sel) {
        return Ok(false);
    }
    edit_text(s, |body, t| {
        let para = a.sel.caret.0;
        ed::delete(body, (para, a.start), (para, a.start + a.len));
        ed::insert(body, (para, a.start), &a.typed, Some(a.props.clone()));
        let caret = (para, (a.sel.caret.1 + a.typed.chars().count()).saturating_sub(a.len));
        t.anchor = caret;
        t.caret = caret;
    })?;
    Ok(true)
}

/// `text.toEquation`: the selected text, read as typed maths, becomes one equation.
pub(super) fn to_equation(s: &mut Session, _p: &Value) -> Result<Value> {
    const ID: &str = "text.toEquation";
    let st = s.doc()?;
    let t = st.selection.text.clone().ok_or_else(|| bad(ID, "select the maths first"))?;
    let (a, b) = t.ordered();
    if t.notes || a.0 != b.0 || a == b {
        return Err(bad(ID, "select the maths on one line of the slide"));
    }
    let body = body_of(st, &t).ok_or_else(|| bad(ID, "the text being edited is gone"))?;
    if has_special(body, a.0, a.1, b.1) {
        return Err(bad(ID, "the selection already holds an equation or a field"));
    }
    let line: Vec<char> = body.paragraphs.get(a.0).map(|p| p.text().chars().collect()).unwrap_or_default();
    let picked = line.get(a.1..b.1.min(line.len())).unwrap_or_default();
    // Spaces at either end of the selection stay as text.
    let start = a.1 + picked.iter().take_while(|c| c.is_whitespace()).count();
    let source: String = picked.iter().collect::<String>().trim().to_string();
    let stop = start + source.chars().count();
    let run = math_run(&source, &ed::props_at(body, (a.0, start + 1)), follows_number(&line, start), alone_on_line(&line, start, stop))
        .ok_or_else(|| bad(ID, "that does not read as a whole equation"))?;
    edit_text(s, |body, t| {
        ed::delete(body, (a.0, start), (a.0, stop));
        let caret = (a.0, start + run.char_len());
        ed::insert_run(body, (a.0, start), run);
        t.anchor = caret;
        t.caret = caret;
    })?;
    ok()
}

/// The equation the text selection picks out: a selection that holds one equation and nothing
/// else but spaces (a double-click on an equation selects it whole). Its (paragraph, start, end).
fn selected_equation(body: &TextBody, t: &TextSel) -> Option<(usize, usize, usize)> {
    let (a, b) = t.ordered();
    if t.notes || a.0 != b.0 || a == b {
        return None;
    }
    let p = body.paragraphs.get(a.0)?;
    let mut found = None;
    let mut at = 0;
    for r in &p.runs {
        let (start, end) = (at, at + r.char_len());
        at = end;
        if end <= a.1 || b.1 <= start {
            continue;
        }
        match r.kind {
            RunKind::Math { .. } if found.is_none() && a.1 <= start && end <= b.1 => found = Some((a.0, start, end)),
            RunKind::Text if r.text.chars().skip(a.1.saturating_sub(start)).take(b.1.min(end) - start.max(a.1)).all(char::is_whitespace) => {}
            _ => return None,
        }
    }
    found
}

/// The OMML of the equation the text selection picks out, for the Equation dialog.
pub(crate) fn selected_equation_omml(s: &Session) -> Option<String> {
    let st = s.doc().ok()?;
    let t = st.selection.text.as_ref()?;
    let body = body_of(st, t)?;
    let (para, start, _) = selected_equation(body, t)?;
    let mut at = 0;
    body.paragraphs.get(para)?.runs.iter().find_map(|r| {
        let here = at;
        at += r.char_len();
        match &r.kind {
            RunKind::Math { omml } if here == start => Some(omml.clone()),
            _ => None,
        }
    })
}

/// The size, in points, text typed at `at` is drawn at: its own, else what the placeholder,
/// layout or master gives it.
fn size_at(s: &Session, t: &TextSel, body: &TextBody, at: (usize, usize), keep: &RunProps) -> Option<f64> {
    if keep.size.is_some() {
        return keep.size;
    }
    let st = s.doc().ok()?;
    let ctx = super::ctx_for(&st.doc, &st.selection)?;
    let shape = st.shape(t.shape)?;
    let para = body.paragraphs.get(at.0)?;
    deckcraft_model::resolve::run(&ctx, shape, para, keep).size
}

/// Insert ▸ Equation while typing: the equation goes in at the caret (in place of any selected
/// text), in the size and colour of the text around it, as one unit of the line.
pub(crate) fn insert_equation_at_caret(s: &mut Session, parsed: &Expr, id: &str) -> Result<Value> {
    let st = s.doc()?;
    let t = st.selection.text.clone().filter(|t| !t.notes).ok_or_else(|| bad(id, "click in the text first"))?;
    let body = body_of(st, &t).ok_or_else(|| bad(id, "the text being edited is gone"))?;
    let (a, b) = t.ordered();
    let keep = ed::props_at(body, if a == b { a } else { (a.0, a.1 + 1) });
    let size = size_at(s, &t, body, a, &keep);
    let line = |p: usize| -> Vec<char> { body.paragraphs.get(p).map(|q| q.text().chars().collect()).unwrap_or_default() };
    let (first, last) = (line(a.0), line(b.0));
    let alone = first.iter().take(a.1).all(|c| c.is_whitespace()) && last.iter().skip(b.1).all(|c| c.is_whitespace());
    let run = equation_run(parsed, &keep, size, alone);
    let len = run.char_len();
    edit_text(s, |body, t| {
        if body.paragraphs.is_empty() {
            body.paragraphs.push(deckcraft_model::text::Paragraph::default());
        }
        let at = if a == b { a } else { ed::delete(body, a, b) };
        ed::insert_run(body, at, run);
        let caret = (at.0, at.1 + len);
        t.anchor = caret;
        t.caret = caret;
    })?;
    Ok(serde_json::json!({"id": t.shape, "inline": true}))
}

/// Update in the Equation dialog for an equation picked out in the text: the new one takes its
/// place, in its size, colour and form (display or inline), and stays selected. `None` when the
/// text selection holds no equation.
pub(crate) fn replace_selected_equation(s: &mut Session, parsed: &Expr) -> Result<Option<Value>> {
    let st = s.doc()?;
    let Some(t) = st.selection.text.clone() else { return Ok(None) };
    let Some(body) = body_of(st, &t) else { return Ok(None) };
    let Some((para, start, end)) = selected_equation(body, &t) else { return Ok(None) };
    let old = ed::slice(body, (para, start), (para, end));
    let Some(old) = old.paragraphs.first().and_then(|p| p.runs.iter().find(|r| matches!(r.kind, RunKind::Math { .. }))).cloned() else {
        return Ok(None);
    };
    let display = matches!(&old.kind, RunKind::Math { omml } if omml.contains("oMathPara"));
    let size = size_at(s, &t, body, (para, start), &old.props);
    let mut run = equation_run(parsed, &old.props, size, display);
    run.props = old.props;
    let len = run.char_len();
    edit_text(s, |body, t| {
        ed::delete(body, (para, start), (para, end));
        ed::insert_run(body, (para, start), run);
        t.anchor = (para, start);
        t.caret = (para, start + len);
    })?;
    Ok(Some(serde_json::json!({"id": t.shape, "inline": true})))
}
