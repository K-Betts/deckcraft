//! Maths typed as text becoming a real equation: as you type, and from a selection.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::Session;
use deckcraft_model::text::{Paragraph, RunKind};
use serde_json::json;

/// A session editing an empty title, with the other as-you-type rules out of the way.
fn editing() -> (Session, u32) {
    let mut s = Session::with_new();
    s.prefs.ac_sentence_caps = false;
    let id = s.doc().unwrap().current_slide().unwrap().shapes[0].id.0;
    s.execute("text.edit", &json!({"id": id})).unwrap();
    (s, id)
}

fn type_in(s: &mut Session, text: &str) {
    for c in text.chars() {
        s.execute("text.insert", &json!({"text": c.to_string()})).unwrap();
    }
}

fn paras(s: &Session, id: u32) -> Vec<Paragraph> {
    let sh = s.doc().unwrap().current_slide().unwrap().shapes.iter().find(|sh| sh.id.0 == id).unwrap();
    sh.text.as_ref().unwrap().paragraphs.clone()
}

/// The paragraph with each equation shown as `{its plain text}`.
fn shown(p: &Paragraph) -> String {
    p.runs.iter().map(|r| if matches!(r.kind, RunKind::Math { .. }) { format!("{{{}}}", r.text) } else { r.text.clone() }).collect()
}

fn typed(text: &str) -> String {
    let (mut s, id) = editing();
    type_in(&mut s, text);
    shown(&paras(&s, id)[0])
}

fn caret(s: &Session) -> (usize, usize) {
    s.doc().unwrap().selection.text.as_ref().unwrap().caret
}

#[test]
fn a_power_or_root_becomes_an_equation_at_the_space() {
    assert_eq!(typed("area x^2 is"), "area {𝑥²} is");
    assert_eq!(typed("x^2"), "x^2", "nothing until the space");
    assert_eq!(typed("sqrt(16) "), "{√16} ");
    assert_eq!(typed("x^2, then"), "{𝑥²}, then");
    assert_eq!(typed("x^2. "), "{𝑥²}. ");
    assert!(typed("x^2.5 ").starts_with('{'), "a decimal power is one equation");
    let (mut s, id) = editing();
    type_in(&mut s, "x^2 is");
    assert_eq!(caret(&s), (0, paras(&s, id)[0].char_len()), "the caret stays at the end");
    let p = &paras(&s, id)[0];
    assert!(matches!(&p.runs[0].kind, RunKind::Math { omml } if omml.contains("<m:sSup>")), "{p:?}");
    assert_eq!(p.runs[1].props.font, None, "the words after are not in the maths font");
}

#[test]
fn ordinary_text_is_left_alone() {
    for text in ["and/or ", "12/11/26 ", "km/h ", "^_^ ", "a ^ b ", "x^ ", "^2 ", "(x^2 ", "http://a.com/x^2 ", "word^2 ", "sqrt() ", "file_name "] {
        assert!(!typed(text).contains('{'), "{text:?} became {}", typed(text));
    }
}

#[test]
fn enter_converts_the_last_word_of_the_line() {
    let (mut s, id) = editing();
    type_in(&mut s, "y=x^2\n");
    let p = paras(&s, id);
    assert!(shown(&p[0]).starts_with('{'), "{}", shown(&p[0]));
    assert_eq!(caret(&s), (1, 0));
}

#[test]
fn backspace_straight_after_gives_back_what_was_typed() {
    let (mut s, id) = editing();
    type_in(&mut s, "a x^2 ");
    s.execute("text.delete", &json!({"dir": "backward"})).unwrap();
    assert_eq!(shown(&paras(&s, id)[0]), "a x^2 ");
    assert_eq!(caret(&s), (0, 6));
    // A second Backspace is an ordinary one.
    s.execute("text.delete", &json!({"dir": "backward"})).unwrap();
    assert_eq!(shown(&paras(&s, id)[0]), "a x^2");
}

#[test]
fn it_can_be_turned_off() {
    for (key, value) in [("maths", false), ("on", false)] {
        let (mut s, id) = editing();
        s.execute("text.autocorrect", &json!({key: value})).unwrap();
        type_in(&mut s, "x^2 ");
        assert_eq!(shown(&paras(&s, id)[0]), "x^2 ", "{key}");
    }
    assert_eq!(Session::with_new().execute("text.autocorrect", &json!({})).unwrap()["maths"], true);
}

#[test]
fn an_equation_in_a_line_is_one_thing_to_the_cursor_and_the_delete_keys() {
    let (mut s, id) = editing();
    type_in(&mut s, "a x^2 b");
    // "a ", two characters of equation, " b".
    s.execute("text.select", &json!({"anchor": [0, 4], "caret": [0, 4]})).unwrap();
    s.execute("text.move", &json!({"to": "left"})).unwrap();
    assert_eq!(caret(&s), (0, 2), "left steps over the equation");
    s.execute("text.move", &json!({"to": "right"})).unwrap();
    assert_eq!(caret(&s), (0, 4), "right too");
    s.execute("text.delete", &json!({"dir": "backward"})).unwrap();
    assert_eq!(shown(&paras(&s, id)[0]), "a  b");
    assert_eq!(caret(&s), (0, 2));

    let (mut s, id) = editing();
    type_in(&mut s, "a x^2 b");
    s.execute("text.select", &json!({"anchor": [0, 2], "caret": [0, 2]})).unwrap();
    s.execute("text.delete", &json!({"dir": "forward"})).unwrap();
    assert_eq!(shown(&paras(&s, id)[0]), "a  b");

    let (mut s, id) = editing();
    type_in(&mut s, "x^2 ");
    s.execute("text.select", &json!({"anchor": [0, 2], "caret": [0, 2]})).unwrap();
    type_in(&mut s, "y");
    assert_eq!(shown(&paras(&s, id)[0]), "{𝑥²}y ");
    assert_eq!(paras(&s, id)[0].runs[1].props.font, None, "typing beside it is not in the maths font");
}

#[test]
fn a_selection_becomes_one_equation() {
    let (mut s, id) = editing();
    s.prefs.autocorrect = false;
    type_in(&mut s, "Solve x^2 + 5x + 6 = 0 now");
    s.execute("text.select", &json!({"anchor": [0, 6], "caret": [0, 22]})).unwrap();
    s.execute("text.toEquation", &json!({})).unwrap();
    let p = &paras(&s, id)[0];
    assert_eq!(p.runs.len(), 3, "{p:?}");
    assert_eq!((p.runs[0].text.as_str(), p.runs[2].text.as_str()), ("Solve ", " now"));
    assert!(matches!(&p.runs[1].kind, RunKind::Math { omml } if omml.contains("<m:sSup>") && omml.contains('6')), "{p:?}");
    assert_eq!(caret(&s), (0, 6 + p.runs[1].char_len()));
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(shown(&paras(&s, id)[0]), "Solve x^2 + 5x + 6 = 0 now");

    s.execute("text.edit", &json!({"id": id})).unwrap();
    s.execute("text.select", &json!({"anchor": [0, 3], "caret": [0, 3]})).unwrap();
    assert!(s.execute("text.toEquation", &json!({})).is_err(), "nothing selected");
}

#[test]
fn the_shortcut_converts_the_selection() {
    let (mut s, id) = editing();
    type_in(&mut s, "a/b");
    s.execute("text.selectAll", &json!({})).unwrap();
    s.key("=", crate::Mods { cmd: true, alt: true, ..Default::default() }).unwrap();
    assert!(shown(&paras(&s, id)[0]).starts_with('{'), "{}", shown(&paras(&s, id)[0]));
}

#[test]
fn a_typed_equation_survives_saving() {
    let (mut s, _) = editing();
    type_in(&mut s, "area x^2 cm");
    let doc = deckcraft_pptx::import(&deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap()).unwrap();
    let found = doc.slides[0].shapes.iter().filter_map(|sh| sh.text.as_ref()).flat_map(|t| &t.paragraphs[0].runs);
    let kinds: Vec<bool> = found.map(|r| matches!(r.kind, RunKind::Math { .. })).collect();
    assert_eq!(kinds, [false, true, false]);
}

/// Units are upright, as the plain letters of the equation's text show; variables are italic.
#[test]
fn units_stay_upright() {
    for (text, want) in [
        ("cm^2 ", "{cm²} "),
        ("mm^3 ", "{mm³} "),
        ("km^2 ", "{km²} "),
        ("12cm^2 ", "{12cm²} "),
        ("12 m^2 ", "12 {m²} "),
        ("2.5 m^3 ", "2.5 {m³} "),
        ("5m^2 ", "{5m²} "),
        // On its own, m is a variable.
        ("y=m^2 ", "{𝑦 = 𝑚²} "),
        ("m^2 ", "{𝑚²} "),
        ("xm^2 ", "{𝑥𝑚²} "),
    ] {
        assert_eq!(typed(text), want, "{text:?}");
    }
}

#[test]
fn units_are_still_upright_after_saving() {
    let (mut s, _) = editing();
    type_in(&mut s, "12 m^2 and cm^2 ");
    let doc = deckcraft_pptx::import(&deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap()).unwrap();
    let runs = doc.slides[0].shapes.iter().filter_map(|sh| sh.text.as_ref()).flat_map(|t| &t.paragraphs[0].runs);
    for omml in runs.filter_map(|r| match &r.kind {
        RunKind::Math { omml } => Some(omml),
        _ => None,
    }) {
        let again = crate::equation::to_omml(&crate::equation::from_omml(omml).unwrap());
        assert!(again.contains(r#"<m:sty m:val="p"/></m:rPr><m:t>"#), "{again}");
    }
}
