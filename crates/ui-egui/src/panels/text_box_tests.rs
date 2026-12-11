//! Format Shape › Text Box and Size & Properties rows that follow PowerPoint for Mac: the six
//! Vertical alignment choices, autofit radios, margins in the user's units, the section on both
//! tabs, and Lock aspect ratio ticked by default for pictures.

use deckcraft_engine::Session;
use deckcraft_geom::Unit;
use deckcraft_model::text::{Anchor, AutoFit, BodyProps};
use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;

use crate::{Services, SlideApp};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn pane(session: Session, tab: &str) -> Harness<'static, SlideApp> {
    let mut h = crate::test_harness::harness_with(session, Services::default(), Harness::builder().with_size(egui::vec2(1800.0, 2200.0)), |_| {});
    h.state_mut().ui.pane = Some("format".into());
    h.state_mut().ui.format_tab = tab.into();
    h.run_steps(3);
    h
}

fn rectangle_pane(tab: &str, units: Unit) -> TestResult<Harness<'static, SlideApp>> {
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let id = session.execute("shape.insert", &json!({"preset": "rect", "rect": [40.0, 40.0, 120.0, 80.0]}))?["id"].clone();
    session.execute("edit.select", &json!({"ids": [id]}))?;
    session.prefs.units = units;
    Ok(pane(session, tab))
}

fn own_body(h: &Harness<'_, SlideApp>) -> TestResult<BodyProps> {
    let st = h.state().session.active().ok_or("no active document")?;
    let sh = st.selected_shapes().first().copied().ok_or("no selected shape")?;
    Ok(sh.text.as_ref().map(|t| t.body.clone()).unwrap_or_default())
}

fn pick(h: &mut Harness<'_, SlideApp>, combo: &str, option: &str) {
    h.get_by_role_and_label(Role::ComboBox, combo).click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::ListBoxOption, option).click();
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'_, SlideApp>, name: &str, text: &str) {
    h.get_by_role_and_label(Role::SpinButton, name).focus();
    h.run_steps(1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::SpinButton, name).type_text(text);
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

/// Regression: a rectangle keeps no anchor of its own and is drawn with its text in the middle,
/// but the pane showed Top. The list now reads the drawn value and offers PowerPoint's six.
#[test]
fn vertical_alignment_shows_the_drawn_anchor_and_sets_centered() -> TestResult {
    let mut h = rectangle_pane("text", Unit::Inches)?;
    let shown = h.get_by_role_and_label(Role::ComboBox, "Vertical alignment").value().unwrap_or_default();
    assert!(shown.contains("Middle"), "{shown}");
    h.get_by_role_and_label(Role::ComboBox, "Vertical alignment").click();
    h.run_steps(2);
    let options: Vec<String> = h.query_all_by_role(Role::ListBoxOption).filter_map(|n| n.accesskit_node().label()).collect();
    for name in ["Top", "Middle", "Bottom", "Top Centered", "Middle Centered", "Bottom Centered"] {
        assert!(options.iter().any(|o| o == name), "{name} missing from {options:?}");
    }
    h.get_by_role_and_label(Role::ListBoxOption, "Bottom Centered").click();
    h.run_steps(3);
    let body = own_body(&h)?;
    assert_eq!((body.anchor, body.anchor_ctr), (Some(Anchor::Bottom), Some(true)));
    pick(&mut h, "Vertical alignment", "Top");
    let body = own_body(&h)?;
    assert_eq!((body.anchor, body.anchor_ctr), (Some(Anchor::Top), Some(false)));
    Ok(())
}

#[test]
fn autofit_is_three_radios_in_powerpoints_order() -> TestResult {
    let mut h = rectangle_pane("text", Unit::Inches)?;
    let radios: Vec<String> = h.query_all_by_role(Role::RadioButton).filter_map(|n| n.accesskit_node().label()).collect();
    let wanted = ["Do not Autofit", "Shrink text on overflow", "Resize shape to fit text"];
    let found: Vec<&String> = radios.iter().filter(|r| wanted.contains(&r.as_str())).collect();
    assert_eq!(found, wanted.iter().collect::<Vec<_>>(), "{radios:?}");
    h.get_by_role_and_label(Role::RadioButton, "Shrink text on overflow").click();
    h.run_steps(3);
    assert!(matches!(own_body(&h)?.autofit, Some(AutoFit::Shrink { .. })));
    Ok(())
}

/// Margins read and take the measurement unit chosen in Preferences, as the size rows do.
#[test]
fn margins_show_and_take_centimetres() -> TestResult {
    let mut h = rectangle_pane("text", Unit::Centimeters)?;
    let left = h.get_by_role_and_label(Role::SpinButton, "Left margin").value().unwrap_or_default();
    assert!(left.ends_with("cm"), "{left}");
    // 7.2 pt = 0.254 cm.
    let shown = h.get_by_role_and_label(Role::SpinButton, "Left margin").accesskit_node().numeric_value().ok_or("no value")?;
    assert!((shown - 0.254).abs() < 1e-6, "{shown}");
    type_into(&mut h, "Bottom margin", "1");
    let body = own_body(&h)?;
    let bottom = body.inset_b.ok_or("no bottom margin")?;
    assert!((bottom - 72.0 / 2.54).abs() < 1e-6, "{bottom}");
    assert_eq!(body.inset_l, None, "other margins untouched");
    Ok(())
}

/// PowerPoint shows the Text Box section on Size & Properties too, after Position.
#[test]
fn size_and_properties_has_the_text_box_section() -> TestResult {
    let mut h = rectangle_pane("size", Unit::Inches)?;
    let position = h.get_by_role_and_label(Role::SpinButton, "Vertical position").rect().top();
    let margin = h.get_by_role_and_label(Role::SpinButton, "Left margin").rect().top();
    assert!(margin > position, "the Text Box rows come after Position");
    h.get_by_role_and_label(Role::CheckBox, "Wrap text in shape").click();
    h.run_steps(3);
    assert_eq!(own_body(&h)?.wrap, Some(false));
    Ok(())
}

fn picture_data() -> String {
    let png = deckcraft_render::Image { width: 2, height: 2, pixels: [255, 0, 0, 255].repeat(4) }.to_png();
    deckcraft_engine::cmd::base64_encode(&png)
}

/// As in PowerPoint, a picture's Lock aspect ratio starts ticked and a shape's starts clear;
/// with it ticked, typing a height keeps the picture's proportions, and unticking is saved.
#[test]
fn lock_aspect_ratio_starts_ticked_for_pictures() -> TestResult {
    let h = rectangle_pane("size", Unit::Inches)?;
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").accesskit_node().toggled(), Some(Toggled::False));
    let mut session = Session::with_new();
    session.execute("slide.new", &json!({"layout": "blank"}))?;
    let id = session.execute("insert.picture", &json!({"data": picture_data(), "name": "generated.png"}))?["id"].clone();
    session.execute("edit.select", &json!({"ids": [id]}))?;
    let mut h = pane(session, "size");
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").accesskit_node().toggled(), Some(Toggled::True));
    // Pictures have no Text Box section.
    assert_eq!(h.query_all_by_role_and_label(Role::SpinButton, "Left margin").count(), 0);
    let xfrm = |h: &Harness<'_, SlideApp>| -> TestResult<deckcraft_geom::Xfrm> {
        let st = h.state().session.active().ok_or("no document")?;
        let sh = st.selected_shapes().first().copied().ok_or("no shape")?;
        Ok(deckcraft_engine::cmd::xfrm_of(&st.doc, &st.selection, sh))
    };
    let before = xfrm(&h)?;
    type_into(&mut h, "Height", &format!("{}", before.h / 72.0 * 2.0));
    let after = xfrm(&h)?;
    assert!((after.w / after.h - before.w / before.h).abs() < 1e-6, "{before:?} -> {after:?}");
    // Unticking is saved on the picture (and so in the file), as one undo step.
    h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").click();
    h.run_steps(3);
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").accesskit_node().toggled(), Some(Toggled::False));
    let saved = |h: &Harness<'_, SlideApp>| -> TestResult<Option<bool>> {
        let st = h.state().session.active().ok_or("no document")?;
        Ok(st.selected_shapes().first().ok_or("no shape")?.lock_aspect)
    };
    assert_eq!(saved(&h)?, Some(false));
    h.state_mut().run("edit.undo", json!({}))?;
    h.run_steps(3);
    assert_eq!(saved(&h)?, None);
    assert_eq!(h.get_by_role_and_label(Role::CheckBox, "Lock aspect ratio").accesskit_node().toggled(), Some(Toggled::True));
    Ok(())
}
