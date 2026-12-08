//! The handwriting training screen: writing samples, saving after each, redo, skip and resume,
//! the ways in (command, Teacher Mode's pen), accuracy, export, import and delete.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::cell::RefCell;
use std::rc::Rc;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;

use crate::maths::handwriting::{EXPORT_NAME, KeepFn};
use crate::maths::handwriting_ui::{Page, SAMPLES_WANTED};
use crate::maths::ink_profile::{Guide, Profile};
use crate::maths::teacher_overlay::Tool;
use crate::{Services, SlideApp};
use deckcraft_engine::Session;

type Harness = egui_kittest::Harness<'static, SlideApp>;
/// Everything the host was asked to keep, oldest first.
type Kept = Rc<RefCell<Vec<Option<String>>>>;

fn keeper(kept: &Kept) -> KeepFn {
    let kept = kept.clone();
    Box::new(move |text: Option<&str>| {
        kept.borrow_mut().push(text.map(str::to_string));
        Ok(())
    })
}

fn harness_with(mut services: Services, size: egui::Vec2) -> (Harness, Kept) {
    let kept = Kept::default();
    if services.maths.keep_handwriting.is_none() {
        services.maths.keep_handwriting = Some(keeper(&kept));
    }
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 0})).unwrap();
    let mut app = SlideApp::new(s, services);
    app.ui.presenter_view = false;
    let mut h = egui_kittest::Harness::builder().with_size(size).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    (h, kept)
}

fn harness() -> (Harness, Kept) {
    harness_with(Services::default(), vec2(1200.0, 800.0))
}

fn open(h: &mut Harness) {
    h.state_mut().run("handwriting.train", json!({"on": true})).unwrap();
    h.run_steps(3);
}

fn pad(h: &Harness) -> Rect {
    h.state().maths.training.as_ref().unwrap().box_rect.unwrap()
}

fn button(h: &mut Harness, at: Pos2, pressed: bool) {
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    h.run_steps(1);
}

/// Draw one stroke in the writing box; points are fractions of the box.
fn write(h: &mut Harness, points: &[(f32, f32)]) {
    let r = pad(h);
    let at = |(x, y): (f32, f32)| pos2(r.min.x + x * r.width(), r.min.y + y * r.height());
    let first = at(points[0]);
    h.event(Event::PointerMoved(first));
    h.run_steps(1);
    button(h, first, true);
    for &p in &points[1..] {
        h.event(Event::PointerMoved(at(p)));
        h.run_steps(1);
    }
    button(h, at(*points.last().unwrap()), false);
    h.run_steps(1);
}

fn press(h: &mut Harness, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

const ONE: [(f32, f32); 3] = [(0.45, 0.35), (0.5, 0.23), (0.5, 0.66)];

fn samples(h: &Harness, symbol: char) -> usize {
    h.state().maths.handwriting.profile().samples(symbol).len()
}

fn current(h: &Harness) -> Option<char> {
    h.state().maths.training.as_ref().unwrap().current(h.state().maths.handwriting.profile())
}

/// A profile with `n` samples of each of `symbols`.
fn trained(symbols: &str, n: usize) -> Profile {
    let mut p = Profile::default();
    for (i, c) in symbols.chars().enumerate() {
        for j in 0..n {
            let x = 10.0 * i as f32 + j as f32;
            let stroke = vec![pos2(0.0, -100.0), pos2(20.0 + x, -50.0), pos2(5.0 * i as f32, 0.0)];
            assert!(p.add_sample(c, &[stroke], Guide { baseline: 0.0, cap_height: 100.0 }));
        }
    }
    p
}

#[test]
fn each_sample_is_saved_and_five_move_on_to_the_next_symbol() {
    let (mut h, kept) = harness();
    open(&mut h);
    h.get_by_label("Write the number 0");
    press(&mut h, "Skip symbol");
    h.get_by_label("Write the number 1");
    for n in 1..=SAMPLES_WANTED {
        write(&mut h, &ONE);
        assert_eq!(samples(&h, '1'), n - 1, "lifting the finger alone saves nothing");
        press(&mut h, "Next");
        assert_eq!(samples(&h, '1'), n);
        assert_eq!(kept.borrow().len(), n, "saved after every sample");
    }
    assert_eq!(current(&h), Some('2'));
    let stored = kept.borrow().last().cloned().flatten().unwrap();
    assert_eq!(Profile::from_json(&stored).unwrap(), *h.state().maths.handwriting.profile());
    assert!(!h.state().maths.handwriting.is_unsaved());
    // Frames that change nothing save nothing.
    h.run_steps(20);
    assert_eq!(kept.borrow().len(), SAMPLES_WANTED);
}

#[test]
fn a_stray_touch_is_not_a_sample_and_a_decimal_point_is() {
    let (mut h, _) = harness();
    open(&mut h);
    write(&mut h, &[(0.5, 0.5), (0.501, 0.5)]);
    press(&mut h, "Next");
    assert_eq!(h.state().maths.handwriting.profile().sample_count(), 0);
    h.get_by_label("That was only a touch. Write the number 0 again.");
    let t = h.state_mut().maths.training.as_mut().unwrap();
    t.choose(&Profile::default(), '.');
    h.run_steps(2);
    write(&mut h, &[(0.5, 0.65)]);
    press(&mut h, "Next");
    assert_eq!(samples(&h, '.'), 1);
}

#[test]
fn redo_last_takes_back_a_sample_and_training_resumes_where_it_was_left() {
    let (mut h, kept) = harness();
    open(&mut h);
    for _ in 0..SAMPLES_WANTED {
        write(&mut h, &ONE);
        press(&mut h, "Next");
    }
    assert_eq!(current(&h), Some('1'));
    press(&mut h, "Redo last");
    assert_eq!((samples(&h, '0'), current(&h)), (SAMPLES_WANTED - 1, Some('0')));
    press(&mut h, "Done");
    assert!(h.state().maths.training.is_none());
    open(&mut h);
    assert_eq!(current(&h), Some('0'), "the first symbol still short of samples");
    h.get_by_label("Sample 5 of 5");
    // A restart reads what was kept and carries on from there.
    let stored = kept.borrow().last().cloned().flatten().unwrap();
    let (mut again, kept) = harness();
    again.state_mut().maths.handwriting.load(&stored);
    open(&mut again);
    assert_eq!((samples(&again, '0'), current(&again)), (SAMPLES_WANTED - 1, Some('0')));
    assert!(kept.borrow().is_empty(), "reading the profile does not write it back");
}

#[test]
fn clear_empties_the_box_without_saving() {
    let (mut h, kept) = harness();
    open(&mut h);
    write(&mut h, &ONE);
    press(&mut h, "Clear");
    press(&mut h, "Next");
    assert!(kept.borrow().is_empty());
}

#[test]
fn retraining_a_symbol_keeps_the_old_samples_until_a_new_one_is_saved() {
    let (mut h, _) = harness();
    h.state_mut().maths.handwriting.replace(trained("5s", SAMPLES_WANTED));
    open(&mut h);
    press(&mut h, "My symbols");
    press(&mut h, "Symbol 5, 5 samples");
    assert_eq!((current(&h), samples(&h, '5')), (Some('5'), SAMPLES_WANTED));
    h.get_by_label("Sample 1 of 5");
    write(&mut h, &ONE);
    press(&mut h, "Next");
    assert_eq!((samples(&h, '5'), samples(&h, 's')), (1, SAMPLES_WANTED));
}

#[test]
fn the_accuracy_check_runs_only_when_asked_and_names_a_confused_symbol() {
    let (mut h, _) = harness();
    // The same shapes under two symbols can only be confused.
    let mut p = Profile::default();
    for c in ['2', '7'] {
        for j in 0..SAMPLES_WANTED - 1 {
            let s = vec![pos2(0.0, -100.0), pos2(60.0 + j as f32, -100.0), pos2(20.0, 0.0)];
            p.add_sample(c, &[s], Guide { baseline: 0.0, cap_height: 100.0 });
        }
    }
    h.state_mut().maths.handwriting.replace(p);
    open(&mut h);
    press(&mut h, "My symbols");
    assert!(h.query_by_label_contains("Estimated accuracy").is_none());
    h.get_by_label("Check accuracy").click();
    h.run_steps(5);
    h.get_by_label_contains("Estimated accuracy: about");
    h.get_by_label_contains("Your 2 is sometimes read as 7");
    press(&mut h, "Retrain 2");
    assert_eq!(current(&h), Some('2'));
    h.get_by_label("Sample 1 of 5");
}

#[test]
fn teacher_modes_pen_opens_training_and_the_show_waits_with_its_ink() {
    let (mut h, _) = harness();
    h.state_mut().run("show.teacher", json!({"on": true})).unwrap();
    h.run_steps(3);
    let overlay = h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap();
    overlay.set_tool(Tool::Pen);
    h.run_steps(2);
    let from = pos2(500.0, 300.0);
    h.event(Event::PointerMoved(from));
    h.run_steps(1);
    button(&mut h, from, true);
    h.event(Event::PointerMoved(pos2(650.0, 380.0)));
    h.run_steps(1);
    button(&mut h, pos2(650.0, 380.0), false);
    let overlay = h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap();
    assert_eq!(overlay.strokes.len(), 1);
    overlay.open_palette();
    overlay.options_open = true;
    h.run_steps(3);
    let train = h.get_by_label("Train my handwriting").rect();
    assert!(train.height() >= 44.0 && train.width() >= 44.0, "{train:?}");
    press(&mut h, "Train my handwriting");
    assert!(h.state().maths.training.is_some());
    let slide = h.state().show.as_ref().map(|s| s.state.slide);
    // Writing, and keys that would drive the show, stay on the training screen.
    write(&mut h, &ONE);
    h.key_press(Key::ArrowRight);
    h.key_press(Key::E);
    h.run_steps(3);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().maths.training.is_none(), "Escape closes training");
    let show = h.state().show.as_ref().expect("the show is still running");
    assert_eq!(Some(show.state.slide), slide);
    assert_eq!(show.teacher.as_ref().unwrap().strokes.len(), 1, "no ink was added or lost");
}

#[test]
fn deleting_needs_confirming_both_as_a_command_and_on_screen() {
    let (mut h, kept) = harness();
    h.state_mut().maths.handwriting.replace(trained("12", 2));
    assert!(h.state_mut().run("handwriting.delete", json!({})).is_err());
    assert!(h.state_mut().run("handwriting.delete", json!({"confirm": false})).is_err());
    open(&mut h);
    press(&mut h, "My symbols");
    h.get_by_label("Delete profile…").scroll_to_me();
    h.run_steps(3);
    press(&mut h, "Delete profile…");
    press(&mut h, "Cancel");
    assert_eq!(h.state().maths.handwriting.profile().sample_count(), 4);
    h.get_by_label("Delete profile…").scroll_to_me();
    h.run_steps(3);
    press(&mut h, "Delete profile…");
    press(&mut h, "Delete");
    assert!(h.state().maths.handwriting.profile().is_empty());
    assert_eq!(kept.borrow().last(), Some(&None), "the stored profile is removed");
}

#[test]
fn handwriting_that_cannot_be_read_is_never_written_over() {
    let (mut h, kept) = harness();
    h.state_mut().maths.handwriting.load(r#"{"version": 999, "symbols": {}}"#);
    assert!(h.state().maths.handwriting.is_locked());
    open(&mut h);
    assert!(h.query_by_label("Writing box").is_none());
    let other = trained("1", 1).to_json();
    assert!(h.state_mut().run("handwriting.import", json!({"json": other})).is_err());
    assert!(kept.borrow().is_empty());
    h.state_mut().run("handwriting.delete", json!({"confirm": true})).unwrap();
    h.run_steps(2);
    assert!(!h.state().maths.handwriting.is_locked());
    h.get_by_label("Writing box");
}

#[test]
fn a_failed_save_is_shown_on_the_screen() {
    let services = Services {
        maths: crate::maths::app::MathsServices {
            keep_handwriting: Some(Box::new(|_: Option<&str>| Err("the disk is full".into()))),
            ..Default::default()
        },
        ..Default::default()
    };
    let (mut h, _) = harness_with(services, vec2(1200.0, 800.0));
    open(&mut h);
    write(&mut h, &ONE);
    press(&mut h, "Next");
    h.get_by_label_contains("Not saved: the disk is full");
    assert!(h.state().maths.handwriting.is_unsaved());
}

#[test]
fn the_import_command_replaces_the_profile_and_refuses_other_files() {
    let (mut h, kept) = harness();
    h.state_mut().maths.handwriting.replace(trained("9", 1));
    for bad in ["", "not json", r#"{"version": 1}"#, r#"{"name": "a curriculum"}"#] {
        assert!(h.state_mut().run("handwriting.import", json!({"json": bad})).is_err(), "{bad}");
    }
    assert_eq!(samples(&h, '9'), 1);
    let new = trained("12", 3);
    let out = h.state_mut().run("handwriting.import", json!({"json": new.to_json()})).unwrap();
    assert_eq!(out, json!({"symbols": 2, "samples": 6}));
    assert_eq!(*h.state().maths.handwriting.profile(), new);
    assert_eq!(Profile::from_json(kept.borrow().last().unwrap().as_deref().unwrap()).unwrap(), new);
}

#[test]
fn a_chosen_file_is_imported_only_after_confirming_the_replacement() {
    let file = trained("34", 2).to_json();
    let services = Services {
        pick_open: Some(Box::new(|purpose: &str| {
            assert_eq!(purpose, "handwriting");
            Some("mine.json".into())
        })),
        read: Some(Box::new(move |_: &str| Ok(file.clone().into_bytes()))),
        ..Default::default()
    };
    let (mut h, _) = harness_with(services, vec2(1200.0, 800.0));
    h.state_mut().maths.handwriting.replace(trained("9", 1));
    h.state_mut().run("handwriting.import", json!({})).unwrap();
    h.run_steps(3);
    h.get_by_label("Replace your handwriting?");
    assert_eq!(samples(&h, '9'), 1);
    press(&mut h, "Replace");
    assert_eq!((samples(&h, '9'), samples(&h, '3')), (0, 2));
}

#[test]
fn a_browser_pick_arrives_through_the_inbox() {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let seen = asked.clone();
    let inbox = crate::Inbox::default();
    let services = Services {
        open_async: Some(Box::new(move |purpose: &str, id| seen.borrow_mut().push((purpose.to_string(), id)))),
        inbox: Some(inbox.clone()),
        ..Default::default()
    };
    let (mut h, _) = harness_with(services, vec2(1200.0, 800.0));
    h.state_mut().run("handwriting.import", json!({})).unwrap();
    h.run_steps(2);
    let (purpose, id) = asked.borrow().first().cloned().unwrap();
    assert_eq!(purpose, "handwriting");
    let bytes = trained("7", 2).to_json().into_bytes();
    inbox.lock().unwrap().push(crate::InboxEvent::File(crate::InboxFile { id, name: EXPORT_NAME.into(), bytes }));
    h.run_steps(4);
    assert_eq!(samples(&h, '7'), 2, "nothing to replace, so it is taken at once");
}

#[test]
fn export_writes_to_the_chosen_path_or_downloads() {
    let wrote = Rc::new(RefCell::new(Vec::<(String, Vec<u8>)>::new()));
    let (a, b) = (wrote.clone(), wrote.clone());
    let desktop = Services {
        pick_save: Some(Box::new(|name: &str| Some(format!("/chosen/{name}")))),
        write: Some(Box::new(move |path: &str, bytes: &[u8]| {
            a.borrow_mut().push((path.into(), bytes.to_vec()));
            Ok(())
        })),
        ..Default::default()
    };
    let web = Services {
        download: Some(Box::new(move |name: &str, bytes: &[u8]| b.borrow_mut().push((name.into(), bytes.to_vec())))),
        ..Default::default()
    };
    for (services, path) in [(desktop, format!("/chosen/{EXPORT_NAME}")), (web, EXPORT_NAME.to_string())] {
        let (mut h, _) = harness_with(services, vec2(1200.0, 800.0));
        assert!(h.state_mut().run("handwriting.export", json!({})).is_err(), "nothing to export yet");
        let p = trained("8", 2);
        h.state_mut().maths.handwriting.replace(p.clone());
        h.state_mut().run("handwriting.export", json!({})).unwrap();
        let (at, bytes) = wrote.borrow_mut().pop().unwrap();
        assert_eq!(at, path);
        assert_eq!(Profile::from_json(std::str::from_utf8(&bytes).unwrap()).unwrap(), p);
    }
}

#[test]
fn it_is_reachable_from_the_view_tab_outside_a_show() {
    let (mut h, _) = harness();
    h.state_mut().run("view.tab", json!({"tab": "View"})).unwrap();
    h.run_steps(3);
    press(&mut h, "Train handwriting…");
    assert!(h.state().maths.training.is_some());
    assert!(h.state().show.is_none());
}

/// Every control is a 44 point target and stays on the screen: a laptop, a 1080p board at twice
/// the scale, and a phone held upright.
#[test]
fn controls_are_big_enough_and_fit_small_screens() {
    for size in [vec2(1200.0, 800.0), vec2(960.0, 540.0), vec2(375.0, 667.0)] {
        let (mut h, _) = harness_with(Services::default(), size);
        open(&mut h);
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        for label in ["Write", "My symbols", "Done", "Clear", "Redo last", "Skip symbol", "Next"] {
            let r = h.get_by_label(label).rect();
            assert!(r.width() >= 44.0 && r.height() >= 44.0, "{size:?} {label}: {r:?}");
            assert!(screen.expand(0.5).contains_rect(r), "{size:?} {label}: {r:?}");
        }
        let pad = pad(&h);
        assert!(screen.contains_rect(pad) && pad.height() >= 120.0, "{size:?} {pad:?}");
        let clear = h.get_by_label("Clear").rect();
        assert!(pad.max.y <= clear.min.y || clear.max.x <= pad.min.x, "{size:?}: the buttons are under or beside the box");
        press(&mut h, "My symbols");
        assert_eq!(h.state().maths.training.as_ref().unwrap().page, Page::Symbols);
        let cell = h.get_by_label("Symbol 0, 0 samples");
        assert!(cell.rect().width() >= 44.0 && cell.accesskit_node().role() == egui::accesskit::Role::Button);
    }
}

/// Pictures of the screens to look at (not a check): run with
/// `HANDWRITING_SHOTS=dir cargo test -p deckcraft-ui-egui --lib -- --ignored look_at_handwriting`.
#[test]
#[ignore]
fn look_at_handwriting_training() {
    let dir = std::env::var("HANDWRITING_SHOTS").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().into_owned());
    for (size, tag) in [(vec2(1200.0, 800.0), "wide"), (vec2(960.0, 540.0), "board"), (vec2(375.0, 812.0), "phone")] {
        for mode in ["light", "dark"] {
            let (mut h, _) = harness_with(Services::default(), size);
            h.state_mut().run("view.appearance", json!({"mode": mode})).unwrap();
            h.state_mut().maths.handwriting.replace(trained("0123+", SAMPLES_WANTED));
            open(&mut h);
            h.state_mut().maths.training.as_mut().unwrap().choose(&Profile::default(), '4');
            h.run_steps(3);
            write(&mut h, &[(0.55, 0.22), (0.4, 0.52), (0.62, 0.52)]);
            write(&mut h, &[(0.56, 0.38), (0.56, 0.67)]);
            h.run_steps(3);
            h.render().unwrap().save(format!("{dir}/hw-{tag}-{mode}-write.png")).unwrap();
            press(&mut h, "My symbols");
            h.get_by_label("Check accuracy").click();
            h.run_steps(5);
            h.render().unwrap().save(format!("{dir}/hw-{tag}-{mode}-symbols.png")).unwrap();
            if tag == "board" {
                h.state_mut().run("handwriting.train", json!({"on": false})).unwrap();
                h.state_mut().run("show.teacher", json!({"on": true})).unwrap();
                h.run_steps(3);
                let overlay = h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap();
                overlay.open_palette();
                overlay.set_tool(Tool::Pen);
                overlay.options_open = true;
                h.run_steps(4);
                h.render().unwrap().save(format!("{dir}/hw-{tag}-{mode}-pen.png")).unwrap();
            }
        }
    }
}

/// Putting the finger down swaps a one-line message for the longer hint, which wraps on a narrow
/// screen: that must not resize the box and throw the new stroke away.
#[test]
fn a_stroke_started_after_a_message_survives_on_a_narrow_screen() {
    let (mut h, _) = harness_with(Services::default(), vec2(375.0, 667.0));
    open(&mut h);
    for _ in 0..SAMPLES_WANTED {
        write(&mut h, &ONE);
        press(&mut h, "Next");
    }
    h.get_by_label("Saved 0.");
    let before = pad(&h);
    write(&mut h, &ONE);
    h.run_steps(3);
    assert_eq!(pad(&h), before);
    press(&mut h, "Next");
    assert_eq!(samples(&h, '1'), 1);
    let kept = h.state().maths.handwriting.profile().samples('1')[0].strokes();
    assert!(kept.len() == 1 && kept[0].len() > 5, "the whole stroke was kept: {kept:?}");
}

#[test]
fn the_command_palette_offers_training_but_not_deleting() {
    let listed: Vec<&str> = crate::UI_COMMANDS
        .iter()
        .filter(|c| !deckcraft_engine::cmd::needs_arguments(c.3))
        .map(|c| c.0)
        .filter(|id| id.starts_with("handwriting."))
        .collect();
    assert_eq!(listed, ["handwriting.train", "handwriting.export", "handwriting.import"]);
}

/// The keys a teacher's habits might send while training.
fn habitual_keys(h: &mut Harness) {
    for (key, modifiers) in [
        (Key::Z, Modifiers::COMMAND),
        (Key::A, Modifiers::COMMAND),
        (Key::Delete, Modifiers::NONE),
        (Key::Backspace, Modifiers::NONE),
        (Key::N, Modifiers::COMMAND),
        (Key::M, Modifiers::COMMAND),
        (Key::D, Modifiers::COMMAND),
        (Key::ArrowRight, Modifiers::NONE),
        (Key::Space, Modifiers::NONE),
        (Key::E, Modifiers::NONE),
        (Key::F5, Modifiers::NONE),
    ] {
        h.key_press_modifiers(modifiers, key);
        h.run_steps(2);
    }
    h.event(Event::Cut);
    h.event(Event::Paste("pasted".into()));
    h.event(Event::Text("typed".into()));
    h.run_steps(3);
}

#[test]
fn keys_pressed_while_training_do_not_reach_the_deck_underneath() {
    let (mut h, _) = harness();
    h.state_mut().run("slide.new", json!({})).unwrap();
    h.run_steps(2);
    let look = |h: &Harness| {
        let d = h.state().session.active().unwrap();
        (format!("{:?}", d.doc), d.selection.slide, h.state().show.is_some())
    };
    let before = look(&h);
    open(&mut h);
    habitual_keys(&mut h);
    assert!(h.state().maths.training.is_some());
    assert_eq!(look(&h), before);
    // The same keys do reach the deck once training is closed.
    h.state_mut().run("handwriting.train", json!({"on": false})).unwrap();
    h.run_steps(2);
    habitual_keys(&mut h);
    assert_ne!(look(&h), before);
}

#[test]
fn a_host_with_nowhere_to_store_says_so_instead_of_claiming_it_saved() {
    let mut app = SlideApp::new(Session::new(), Services::default());
    let stroke = vec![pos2(0.0, -10.0), pos2(0.0, 0.0)];
    assert!(app.maths.handwriting.add_sample('1', &[stroke], Guide { baseline: 0.0, cap_height: 10.0 }));
    app.keep_handwriting();
    assert!(app.maths.handwriting.is_unsaved());
    assert!(app.maths.handwriting.save_error().is_some());
}

#[test]
fn stored_handwriting_with_no_usable_sample_locks_rather_than_being_written_over() {
    let mut app = SlideApp::new(Session::new(), Services::default());
    app.maths.handwriting.load(r#"{"version":1,"symbols":{"a":["x",[[0]]],"b":7}}"#);
    assert!(app.maths.handwriting.is_locked());
}

#[test]
fn on_a_short_wide_board_the_writing_box_stays_tall() {
    for size in [vec2(960.0, 540.0), vec2(844.0, 390.0)] {
        let (mut h, _) = harness_with(Services::default(), size);
        open(&mut h);
        let r = pad(&h);
        assert!(r.height() >= 0.65 * size.y, "{size:?}: {r:?}");
        assert!(r.max.x <= size.x && r.max.y <= size.y);
        for label in ["Next", "Clear", "Skip symbol"] {
            let node = h.get_by_label(label).rect();
            assert!(node.max.y <= size.y && node.max.x <= r.min.x, "{size:?} {label}: {node:?}");
        }
        // A message must be readable above the buttons, not cut off behind them.
        write(&mut h, &[(0.5, 0.45), (0.51, 0.46)]);
        press(&mut h, "Next");
        let message = h.get_by_label_contains("only a touch").rect();
        let clear = h.get_by_label("Clear").rect();
        assert!(message.max.y <= clear.min.y, "{size:?}: {message:?} under {clear:?}");
        write(&mut h, &[(0.5, 0.25), (0.5, 0.67)]);
        press(&mut h, "Next");
        assert_eq!(samples(&h, '0'), 1);
    }
}
