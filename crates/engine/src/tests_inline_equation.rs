//! Equations inside a line of text ("1. Solve {equation} for x."): inserted at the caret,
//! changed in the Equation dialog, deleted and copied as one unit, and kept through a save.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::Session;
use deckcraft_model::text::{Paragraph, Run, RunKind};
use serde_json::json;

/// A session editing an empty title, with the as-you-type rules out of the way.
fn editing() -> (Session, u32) {
    let mut s = Session::with_new();
    s.prefs.ac_sentence_caps = false;
    s.prefs.ac_maths = false;
    let id = s.doc().unwrap().current_slide().unwrap().shapes[0].id.0;
    s.execute("text.edit", &json!({"id": id})).unwrap();
    (s, id)
}

fn type_in(s: &mut Session, text: &str) {
    s.execute("text.insert", &json!({"text": text})).unwrap();
}

fn para(s: &Session, id: u32) -> Paragraph {
    let sh = s.doc().unwrap().current_slide().unwrap().shapes.iter().find(|sh| sh.id.0 == id).unwrap();
    sh.text.as_ref().unwrap().paragraphs[0].clone()
}

/// The paragraph with each equation shown as `{its plain text}`.
fn shown(p: &Paragraph) -> String {
    p.runs.iter().map(|r| if matches!(r.kind, RunKind::Math { .. }) { format!("{{{}}}", r.text) } else { r.text.clone() }).collect()
}

fn maths(p: &Paragraph) -> Vec<&Run> {
    p.runs.iter().filter(|r| matches!(r.kind, RunKind::Math { .. })).collect()
}

fn omml(r: &Run) -> &str {
    match &r.kind {
        RunKind::Math { omml } => omml,
        _ => "",
    }
}

/// "1. Solve {(3x+5)/2 = 20} for x." typed and inserted the way a teacher would.
fn solve_line() -> (Session, u32) {
    let (mut s, id) = editing();
    type_in(&mut s, "1. Solve ");
    s.execute("insert.equation", &json!({"linear": "(3x+5)/(2)=20"})).unwrap();
    type_in(&mut s, " for x.");
    (s, id)
}

#[test]
fn insert_equation_while_typing_puts_it_in_the_line_at_the_caret() {
    let (s, id) = solve_line();
    let p = para(&s, id);
    let shown = shown(&p);
    assert!(shown.starts_with("1. Solve {") && shown.ends_with("} for x."), "{shown}");
    let shapes = &s.doc().unwrap().current_slide().unwrap().shapes;
    assert!(!shapes.iter().any(|sh| sh.name == "Equation"), "no separate equation box");
    let m = maths(&p);
    assert_eq!(m.len(), 1);
    // Among words it is an inline equation, the form PowerPoint keeps for maths in a sentence.
    assert!(omml(m[0]).starts_with("<m:oMath ") && !omml(m[0]).contains("oMathPara"), "{}", omml(m[0]));
    assert!(omml(m[0]).contains("<m:f>"), "a real fraction");
}

#[test]
fn the_equation_takes_the_size_of_the_text_around_it() {
    let (mut s, id) = solve_line();
    let text_size = s.execute("format.state", &json!({})).unwrap()["size"].as_f64().unwrap();
    let p = para(&s, id);
    let o = omml(maths(&p)[0]).to_string();
    let sz: f64 = o.split("sz=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|n| n.parse().ok()).expect("a size in the maths");
    assert!((sz / 100.0 - text_size).abs() < 0.01, "maths at {sz}, text at {text_size}");
}

#[test]
fn an_equation_in_an_empty_line_is_a_display_equation() {
    let (mut s, id) = editing();
    s.execute("insert.equation", &json!({"linear": "x^2"})).unwrap();
    assert!(omml(maths(&para(&s, id))[0]).contains("oMathPara"), "alone on its line, as PowerPoint makes one");
}

#[test]
fn insert_equation_replaces_the_selected_text() {
    let (mut s, id) = editing();
    type_in(&mut s, "Solve x for x.");
    s.execute("text.select", &json!({"anchor": [0, 6], "caret": [0, 7]})).unwrap();
    s.execute("insert.equation", &json!({"linear": "sqrt(x)"})).unwrap();
    assert_eq!(shown(&para(&s, id)), "Solve {√𝑥} for x.");
}

#[test]
fn backspace_takes_the_whole_equation_and_undo_brings_it_back() {
    let (mut s, id) = editing();
    type_in(&mut s, "1. Solve ");
    s.execute("insert.equation", &json!({"linear": "(1)/(2)x=4"})).unwrap();
    let with = shown(&para(&s, id));
    s.execute("text.delete", &json!({"dir": "backward"})).unwrap();
    assert_eq!(shown(&para(&s, id)), "1. Solve ", "one press, one equation");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(shown(&para(&s, id)), with);
}

#[test]
fn double_click_selects_the_equation_and_update_changes_only_it() {
    let (mut s, id) = editing();
    type_in(&mut s, "Is ");
    s.execute("insert.equation", &json!({"linear": "x^2"})).unwrap();
    type_in(&mut s, " more than ");
    s.execute("insert.equation", &json!({"linear": "sqrt(x)"})).unwrap();
    type_in(&mut s, "?");
    assert!(s.execute("equation.source", &json!({})).unwrap().is_null(), "a caret alone picks no equation");
    // A click on the second equation: the caret lands at its start.
    let start = para(&s, id).text().find('√').map(|b| para(&s, id).text()[..b].chars().count()).unwrap();
    s.execute("text.selectWord", &json!({"at": [0, start]})).unwrap();
    let source = s.execute("equation.source", &json!({})).unwrap();
    assert_eq!(source["linear"], "sqrt(x)");
    assert_eq!(source["inline"], true);
    s.execute("insert.equation", &json!({"linear": "sqrt(x+1)", "replace": true})).unwrap();
    let p = para(&s, id);
    assert_eq!(shown(&p), "Is {𝑥²} more than {√(𝑥 + 1)}?");
    assert!(!omml(maths(&p)[1]).contains("oMathPara"), "still inline");
    assert_eq!(s.execute("equation.source", &json!({})).unwrap()["linear"], "sqrt(x+1)", "still selected, so it can be changed again");
}

#[test]
fn copy_and_paste_carry_the_equation_whole() {
    let (mut s, id) = solve_line();
    let p = para(&s, id);
    let end = p.char_len();
    s.execute("text.select", &json!({"anchor": [0, 3], "caret": [0, end]})).unwrap();
    s.execute("edit.copy", &json!({})).unwrap();
    s.execute("text.select", &json!({"anchor": [0, end], "caret": [0, end]})).unwrap();
    type_in(&mut s, " ");
    s.execute("edit.paste", &json!({})).unwrap();
    let after = para(&s, id);
    let m = maths(&after);
    assert_eq!(m.len(), 2, "{}", shown(&after));
    assert_eq!(omml(m[0]), omml(m[1]), "the copy is the same equation");
}

#[test]
fn an_inline_equation_survives_saving_and_reopening() {
    let (s, id) = solve_line();
    let doc = &s.doc().unwrap().doc;
    let bytes = deckcraft_pptx::export(doc).unwrap();
    let back = deckcraft_pptx::import(&bytes).unwrap();
    let find =
        |d: &deckcraft_model::Presentation| d.slides[0].shapes.iter().find(|sh| sh.id.0 == id).unwrap().text.as_ref().unwrap().paragraphs[0].clone();
    let (before, after) = (find(doc), find(&back));
    assert_eq!(shown(&after), shown(&before));
    let (m0, m1) = (maths(&before), maths(&after));
    assert_eq!(m1.len(), 1);
    assert!(omml(m1[0]).contains("<m:f>") && !omml(m1[0]).contains("oMathPara"), "{}", omml(m1[0]));
    // Opened and saved again, the slide's XML no longer changes (the first reopening only spells
    // out the size the equation was already drawn at on its stand-in text).
    let slide = |b: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(b)).unwrap();
        std::io::read_to_string(z.by_name("ppt/slides/slide1.xml").unwrap()).unwrap()
    };
    let again = deckcraft_pptx::export(&back).unwrap();
    let third = deckcraft_pptx::export(&deckcraft_pptx::import(&again).unwrap()).unwrap();
    let (x1, x2, x3) = (slide(&bytes), slide(&again), slide(&third));
    assert!(x1.contains("<a14:m") && x1.contains("for x."), "the equation and the words are both in the file");
    let choice = |x: &str| x.split("<mc:Fallback>").next().unwrap_or_default().to_string();
    assert_eq!(choice(&x1), choice(&x2), "the equation branch is written the same after reopening");
    assert_eq!(x2, x3, "reopened and saved again, the slide is unchanged");
    assert_eq!(deckcraft_text::equation::from_omml(omml(m0[0])), deckcraft_text::equation::from_omml(omml(m1[0])));
}

#[test]
fn a_broken_inline_equation_shows_its_stand_in_text() {
    let (mut s, id) = editing();
    type_in(&mut s, "Solve ");
    s.execute("insert.equation", &json!({"linear": "x^2"})).unwrap();
    type_in(&mut s, " now");
    // Damage the maths, as a malformed file might.
    {
        let st = s.doc_mut().unwrap();
        let mut d = (*st.doc).clone();
        let slide = std::sync::Arc::make_mut(&mut d.slides[0]);
        let sh = slide.shapes.iter_mut().find(|sh| sh.id.0 == id).unwrap();
        let r = sh.text.as_mut().unwrap().paragraphs[0].runs.iter_mut().find(|r| matches!(r.kind, RunKind::Math { .. })).unwrap();
        r.kind = RunKind::Math { omml: "<m:oMath><m:f><m:num>".into() };
        st.doc = std::sync::Arc::new(d);
    }
    let st = s.doc().unwrap();
    let img = deckcraft_render::render_slide(&st.doc, 0, &deckcraft_render::RenderOpts { scale: 0.5, ..Default::default() });
    assert!(img.pixels.chunks(4).any(|px| px[0] < 128), "the line is still drawn");
    s.execute("text.selectWord", &json!({"at": [0, 6]})).unwrap();
    assert!(s.execute("equation.source", &json!({})).unwrap().is_null(), "nothing to open, and no crash");
}
