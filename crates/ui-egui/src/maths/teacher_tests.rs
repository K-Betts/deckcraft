//! Teacher Mode inside the running slide show: entry and exit, what a slide change clears, and
//! that drawing does not also turn the page.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::maths::teacher_overlay::{TeacherOverlay, Tool};
use crate::{Services, SlideApp};
use deckcraft_engine::Session;

fn harness() -> egui_kittest::Harness<'static, SlideApp> {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 0})).unwrap();
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).with_step_dt(1.0 / 60.0),
        |app| {
            // The presenter view is a second window; the harness would embed it over the slide.
            app.ui.presenter_view = false;
        },
    );
    h.run_steps(2);
    h
}

fn teacher(h: &mut egui_kittest::Harness<'static, SlideApp>) {
    h.state_mut().run("show.teacher", json!({"on": true})).unwrap();
    h.run_steps(3);
}

fn slide(h: &egui_kittest::Harness<'static, SlideApp>) -> Option<usize> {
    h.state().show.as_ref().map(|s| s.state.slide)
}

fn overlay<'a>(h: &'a mut egui_kittest::Harness<'static, SlideApp>) -> &'a mut TeacherOverlay {
    h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap()
}

fn drag(h: &mut egui_kittest::Harness<'static, SlideApp>, from: Pos2, to: Pos2) {
    let btn = |pressed| Event::PointerButton { pos: from, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.event(Event::PointerMoved(from));
    h.run_steps(1);
    h.event(btn(true));
    h.run_steps(1);
    for i in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (i as f32 / 6.0)));
        h.run_steps(1);
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

#[test]
fn the_command_starts_a_show_with_the_overlay_and_turns_it_off() {
    let mut h = harness();
    assert!(h.state().show.is_none());
    teacher(&mut h);
    assert!(h.state().show.as_ref().is_some_and(|s| s.teacher.is_some()));
    h.state_mut().run("show.teacher", json!({"on": false})).unwrap();
    h.run_steps(2);
    assert!(h.state().show.as_ref().is_some_and(|s| s.teacher.is_none()), "the plain show carries on");
}

#[test]
fn the_shortcut_enters_teacher_mode_and_f5_stays_the_plain_show() {
    let mut h = harness();
    h.key_press(Key::F5);
    h.run_steps(3);
    assert!(h.state().show.as_ref().is_some_and(|s| s.teacher.is_none()), "F5 is the ordinary slide show");
    h.state_mut().run("show.end", json!({})).unwrap();
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::T);
    h.run_steps(3);
    assert!(h.state().show.as_ref().is_some_and(|s| s.teacher.is_some()));
}

#[test]
fn escape_leaves_teacher_mode() {
    let mut h = harness();
    teacher(&mut h);
    h.key_press(Key::Escape);
    h.run_steps(3);
    assert!(h.state().show.is_none());
}

#[test]
fn the_overlay_pen_and_laser_shortcuts_are_off_in_teacher_mode() {
    let mut h = harness();
    teacher(&mut h);
    h.key_press_modifiers(Modifiers::COMMAND, Key::P);
    h.key_press_modifiers(Modifiers::COMMAND, Key::L);
    h.run_steps(2);
    let show = h.state().show.as_ref().unwrap();
    assert!(show.blank_name().is_none() && show.teacher.is_some());
    assert!(!show.pen_on() && !show.laser_on());
}

#[test]
fn advancing_clears_marks_but_keeps_timers() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 360.0));
    assert_eq!(overlay(&mut h).strokes.len(), 1, "the drag drew a stroke");
    assert_eq!(slide(&h), Some(0), "drawing did not turn the page");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(slide(&h), Some(1));
    let o = overlay(&mut h);
    assert!(o.strokes.is_empty());
    assert_eq!(o.timers.len(), 1);
}

#[test]
fn pen_ink_is_sized_by_the_slide_not_the_screen_pixels() {
    // The harness window is 1200 by 800 points, so the slide is a little shorter than the laptop
    // slide the pen sizes are for, and the ink a little thinner.
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let pen = overlay(&mut h).pen_width;
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 360.0));
    let w = overlay(&mut h).strokes[0].width;
    let slide = 1200.0 * 9.0 / 16.0;
    let expected = pen * slide / crate::maths::teacher_overlay::INK_REFERENCE_HEIGHT;
    assert!((w - expected).abs() < 0.2, "a stroke is {w} points wide, expected about {expected}");
}

#[test]
fn the_keep_setting_holds_marks_across_slides() {
    let mut h = harness();
    h.state_mut().run("show.teacherKeep", json!({"on": true})).unwrap();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 360.0));
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(slide(&h), Some(1));
    assert_eq!(overlay(&mut h).strokes.len(), 1);
}

#[test]
fn a_click_turns_the_page_with_the_pointer_but_not_with_a_drawing_tool() {
    let mut h = harness();
    teacher(&mut h);
    let at = pos2(600.0, 300.0);
    let click = |h: &mut egui_kittest::Harness<'static, SlideApp>| {
        h.event(Event::PointerMoved(at));
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
            h.run_steps(1);
        }
        h.run_steps(2);
    };
    overlay(&mut h).set_tool(Tool::Pen);
    click(&mut h);
    assert_eq!(slide(&h), Some(0), "a pen tap leaves a dot, not a page turn");
    assert_eq!(overlay(&mut h).strokes.len(), 1);
    overlay(&mut h).set_tool(Tool::Pointer);
    click(&mut h);
    assert_eq!(slide(&h), Some(1), "the pointer tool clicks through to the show");
}

#[test]
fn undo_takes_back_the_last_stroke() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 360.0));
    drag(&mut h, pos2(300.0, 500.0), pos2(500.0, 560.0));
    assert_eq!(overlay(&mut h).strokes.len(), 2);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert_eq!(overlay(&mut h).strokes.len(), 1);
}

#[test]
fn the_revealer_edge_drags_and_survives_until_the_slide_changes() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Revealer);
    h.run_steps(2);
    assert_eq!(overlay(&mut h).revealer.map(|r| r.cover), Some(1.0));
    // The shade starts over everything, so its edge is at the top of the screen.
    drag(&mut h, pos2(600.0, 4.0), pos2(600.0, 200.0));
    let cover = overlay(&mut h).revealer.map(|r| r.cover).unwrap();
    assert!((0.7..0.8).contains(&cover), "{cover}");
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert!(overlay(&mut h).revealer.is_none());
}

#[test]
fn the_eraser_removes_ink_under_the_pointer() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 300.0));
    overlay(&mut h).set_tool(Tool::Eraser);
    drag(&mut h, pos2(400.0, 290.0), pos2(420.0, 290.0));
    let o = overlay(&mut h);
    assert!(o.strokes.len() == 2, "the stroke is split around the gap, not removed");
    assert!(o.strokes.iter().all(|s| s.points.iter().all(|p| p.x < 388.0 || p.x > 432.0)), "ink under the eraser is gone");
}

fn touch(h: &mut egui_kittest::Harness<'static, SlideApp>, id: u64, phase: egui::TouchPhase, pos: Pos2) {
    h.event(Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(id), phase, pos, force: None });
}

#[test]
fn four_fingers_wipe_ink_even_with_the_pointer_tool() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(700.0, 300.0));
    overlay(&mut h).set_tool(Tool::Pointer);
    assert!(!overlay(&mut h).strokes.is_empty());
    let hand = |dx: f32| [pos2(480.0 + dx, 300.0), pos2(510.0 + dx, 290.0), pos2(540.0 + dx, 290.0), pos2(570.0 + dx, 300.0)];
    for (i, p) in hand(0.0).into_iter().enumerate() {
        touch(&mut h, i as u64, egui::TouchPhase::Start, p);
    }
    h.run_steps(2);
    for (i, p) in hand(30.0).into_iter().enumerate() {
        touch(&mut h, i as u64, egui::TouchPhase::Move, p);
    }
    h.run_steps(2);
    for (i, p) in hand(30.0).into_iter().enumerate() {
        touch(&mut h, i as u64, egui::TouchPhase::End, p);
    }
    h.run_steps(2);
    assert!(overlay(&mut h).strokes.iter().all(|s| s.points.iter().all(|p| p.x < 460.0 || p.x > 620.0)), "the swept patch is clean");
    assert!(overlay(&mut h).strokes.len() == 2, "ink either side of the hand stays");
}

fn click_at(h: &mut egui_kittest::Harness<'static, SlideApp>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn tab_centre(h: &egui_kittest::Harness<'static, SlideApp>) -> Pos2 {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_palette_tab"))).expect("the tab is drawn").center()
}

#[test]
fn the_palette_starts_away_and_the_left_tab_brings_it_out_and_puts_it_back() {
    let mut h = harness();
    teacher(&mut h);
    let palette = |h: &egui_kittest::Harness<'static, SlideApp>| {
        h.ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("teacher_palette"))))
    };
    assert!(!palette(&h), "out of the way on entry");
    let tab = h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_palette_tab"))).expect("tab");
    assert!(tab.min.x < 12.0 && tab.center().x < 40.0, "the tab sits on the left edge");
    for _ in 0..(5 * 60) {
        h.step();
    }
    assert!(!palette(&h), "it does not appear by itself either");
    let c = tab_centre(&h);
    click_at(&mut h, c);
    assert!(palette(&h), "the tab brings the palette out");
    for _ in 0..(5 * 60) {
        h.step();
    }
    assert!(palette(&h), "and it stays out while idle");
    let c = tab_centre(&h);
    click_at(&mut h, c);
    assert!(!palette(&h), "the tab puts it away again");
}

#[test]
fn a_new_timer_opens_its_dials_and_start_runs_the_dialled_time() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(3);
    assert_eq!(overlay(&mut h).timers[0].setup, Some([0, 5, 0]), "five minutes is the quick setting");
    h.get_by_label("10").click();
    h.run_steps(3);
    h.get_by_label("Start").click();
    h.run_steps(3);
    let t = &overlay(&mut h).timers[0];
    assert!(t.running && t.setup.is_none());
    assert_eq!(t.duration, 600.0);
}

#[test]
fn the_timer_is_a_small_card_not_a_bar_across_the_screen() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(3);
    let setting = h.ctx.memory(|m| m.area_rect(egui::Id::unique(("teacher_timer", 1u64)))).expect("timer card");
    assert!(setting.width() < 420.0 && setting.height() < 340.0, "setting: {setting:?}");
    h.get_by_label("Start").click();
    h.run_steps(3);
    let running = h.ctx.memory(|m| m.area_rect(egui::Id::unique(("teacher_timer", 1u64)))).expect("timer card");
    assert!(running.width() < 520.0 && running.height() < 260.0, "running: {running:?}");
}

#[test]
fn maths_tools_appear_in_teacher_mode_only_with_the_maths_pack_on() {
    let mut h = harness();
    teacher(&mut h);
    assert!(!overlay(&mut h).maths, "a fresh install is subject-neutral");
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.run_steps(2);
    assert!(overlay(&mut h).maths);
    h.state_mut().run("app.pack", json!({"id": "maths", "on": false})).unwrap();
    h.run_steps(2);
    assert!(!overlay(&mut h).maths, "switching it off puts the palette back as it was");
}

#[test]
fn palette_controls_are_at_least_a_fingertip_wide() {
    const { assert!(crate::maths::teacher_overlay::TOUCH_TARGET >= 44.0) };
}

#[test]
fn a_running_timer_is_digits_only_until_it_is_tapped_or_paused() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(3);
    h.get_by_label("Start").click();
    h.run_steps(3);
    assert!(overlay(&mut h).timers[0].running);
    h.event(Event::PointerMoved(pos2(1100.0, 700.0)));
    h.run_steps(3);
    assert!(h.query_by_label("Reset").is_none(), "no chrome while it counts");
    assert!(h.query_by_label("Pause").is_none());
    overlay(&mut h).timers[0].toggle();
    h.run_steps(3);
    assert!(h.query_by_label("Resume").is_some(), "paused brings the controls back");
    assert!(h.query_by_label("Reset").is_some());
}

#[test]
fn the_digits_turn_amber_then_red_and_grow_with_the_screen() {
    use crate::maths::teacher_overlay::{timer_digit_size, timer_ink};
    let white = egui::Color32::WHITE;
    assert_eq!(timer_ink(120.0, true), white);
    assert_ne!(timer_ink(30.0, true), white);
    assert_ne!(timer_ink(10.0, true), timer_ink(30.0, true), "red is not amber");
    assert_eq!(timer_ink(5.0, false), white, "a paused timer keeps its calm colour");
    assert!(timer_digit_size(1080.0) > timer_digit_size(540.0));
    assert!(timer_digit_size(300.0) >= 72.0 && timer_digit_size(5000.0) <= 200.0);
}

#[test]
fn timer_digits_stay_on_one_line_for_every_value() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(3);
    h.get_by_label("Start").click();
    h.run_steps(3);
    let id = egui::Id::unique(("teacher_timer", 1u64));
    let tall = h.ctx.memory(|m| m.area_rect(id)).unwrap().height();
    overlay(&mut h).timers[0].remaining = 48.0;
    h.run_steps(3);
    let later = h.ctx.memory(|m| m.area_rect(id)).unwrap().height();
    assert_eq!(tall, later, "5:00 and 0:48 occupy the same box (the old row wrapped to two lines)");
}

#[test]
#[ignore = "writes screenshots for review"]
fn screenshot_timer() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(4);
    h.render().unwrap().save(std::env::temp_dir().join("deckcraft-teacher-timer.png")).unwrap();
}

fn click(h: &mut egui_kittest::Harness<'static, SlideApp>, at: Pos2) {
    h.event(Event::PointerMoved(at));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

#[test]
fn the_arrow_on_the_left_edge_brings_the_tools_out() {
    let mut h = harness();
    teacher(&mut h);
    assert!(!overlay(&mut h).palette_open);
    click(&mut h, pos2(14.0, 400.0));
    assert!(overlay(&mut h).palette_open, "clicking the arrow brings the tools out");
}

#[test]
fn a_tools_colours_pop_out_when_it_is_chosen_and_tuck_away_after_a_pick() {
    let mut o = TeacherOverlay::new();
    assert!(!o.options_open);
    o.set_tool(Tool::Pen);
    assert!(o.options_open, "choosing the pen shows its colours");
    // Picking a colour tucks them away (the palette code does this on a swatch click).
    o.options_open = false;
    o.set_tool(Tool::Pen);
    assert!(o.options_open, "choosing the pen again brings them back");
    o.set_tool(Tool::Pen);
    assert!(!o.options_open, "and once more puts them away");
    o.set_tool(Tool::Highlighter);
    assert!(o.options_open, "a different tool opens its own");
}

#[test]
fn clicking_a_colour_in_the_running_palette_closes_the_options() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).palette_open = true;
    overlay(&mut h).set_tool(Tool::Pen);
    h.run_steps(3);
    let before = overlay(&mut h).pen_colour;
    let swatch = h.get_all_by_label("Blue").next().expect("a blue swatch");
    swatch.click();
    h.run_steps(3);
    assert!(!overlay(&mut h).options_open, "the colours tuck away after a pick");
    assert_ne!(overlay(&mut h).pen_colour, before);
}

#[test]
fn the_maths_tools_button_is_on_the_toolbar_once() {
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    teacher(&mut h);
    overlay(&mut h).palette_open = true;
    h.run_steps(3);
    assert_eq!(h.query_all_by_label("Maths tools").count(), 1);
}

#[test]
fn writing_is_still_there_after_leaving_teacher_mode_and_coming_back() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 360.0));
    assert_eq!(overlay(&mut h).strokes.len(), 1);
    h.state_mut().run("show.end", json!({})).unwrap();
    h.run_steps(2);
    assert!(h.state().show.is_none());
    teacher(&mut h);
    assert_eq!(overlay(&mut h).strokes.len(), 1, "the writing came back with the slide");
}

#[test]
fn the_toolbar_tucks_away_when_left_alone_and_a_double_tapped_grip_keeps_it_out() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).auto_hide_secs = 0.5;
    overlay(&mut h).open_palette();
    overlay(&mut h).set_tool(Tool::Pen);
    h.event(Event::PointerMoved(pos2(1100.0, 700.0)));
    h.run_steps(10);
    assert!(overlay(&mut h).palette_open, "not yet: it was only just left alone");
    h.run_steps(60);
    assert!(!overlay(&mut h).palette_open, "left alone for a while, the toolbar tucks away");
    assert!(!overlay(&mut h).options_open, "and takes the pen's colours with it");
    assert_eq!(overlay(&mut h).tool, Tool::Pen, "the pen is still the pen");
    // Brought back and kept: it stays however long it is left.
    overlay(&mut h).open_palette();
    overlay(&mut h).pinned = true;
    h.run_steps(90);
    assert!(overlay(&mut h).palette_open);
}

#[test]
fn using_the_toolbar_holds_off_the_tuck_away() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).auto_hide_secs = 0.5;
    overlay(&mut h).open_palette();
    h.run_steps(2);
    // The pointer rests on the toolbar: that is using it.
    let on_bar = overlay(&mut h).palette_rect_for_test().center();
    h.event(Event::PointerMoved(on_bar));
    h.run_steps(90);
    assert!(overlay(&mut h).palette_open);
}

#[test]
fn the_pens_choices_pop_out_beside_the_tool_and_drawing_puts_them_away() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).open_palette();
    overlay(&mut h).set_tool(Tool::Pen);
    h.run_steps(3);
    assert!(overlay(&mut h).options_open);
    let pop = h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_options"))).expect("the popover");
    let bar = overlay(&mut h).palette_rect_for_test();
    assert!(pop.min.x >= bar.max.x, "beside the toolbar, not inside it: {pop:?} vs {bar:?}");
    assert!(pop.height() < 80.0, "one row, as in the mock-up");
    // Choosing a width leaves it for the colour; drawing closes it.
    drag(&mut h, pos2(600.0, 400.0), pos2(800.0, 400.0));
    assert!(!overlay(&mut h).options_open);
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_options"))).is_none() || !overlay(&mut h).options_open);
}

#[test]
fn a_timer_can_be_made_bigger_or_smaller_and_the_next_one_keeps_the_size() {
    use crate::maths::teacher_overlay::{TIMER_SCALE_MAX, TIMER_SCALE_MIN};
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).add_timer();
    h.run_steps(3);
    h.get_by_label("Start").click();
    h.run_steps(3);
    overlay(&mut h).timers[0].toggle();
    h.run_steps(3);
    let size =
        |h: &egui_kittest::Harness<'static, SlideApp>| h.ctx.memory(|m| m.area_rect(egui::Id::unique(("teacher_timer", 1u64)))).unwrap().height();
    let before = size(&h);
    h.get_by_label("Smaller digits").click();
    h.run_steps(3);
    h.get_by_label("Smaller digits").click();
    h.run_steps(3);
    assert!(overlay(&mut h).timers[0].scale < 0.8, "{}", overlay(&mut h).timers[0].scale);
    assert!(size(&h) < before, "the card follows the digits (the buttons keep the width)");
    overlay(&mut h).add_timer();
    assert!(overlay(&mut h).timers[1].scale < 0.8, "a new timer starts at the size the teacher last chose");
    // It cannot be lost off either end.
    let t = &mut overlay(&mut h).timers[0];
    for _ in 0..40 {
        t.resize(1.2);
    }
    assert_eq!(t.scale, TIMER_SCALE_MAX);
    for _ in 0..80 {
        t.resize(1.0 / 1.2);
    }
    assert_eq!(t.scale, TIMER_SCALE_MIN);
}

#[test]
fn dragging_a_ruler_moves_it_and_does_not_draw() {
    use crate::maths::maths_tools::MathsTool;
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.state_mut().maths.tools.enabled = MathsTool::ALL.into_iter().collect();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    overlay(&mut h).maths_tools_panel.open_tool(MathsTool::Ruler);
    h.run_steps(3);
    let centre = overlay(&mut h).maths_tools_panel.centre_of(MathsTool::Ruler).expect("it is on the board");
    drag(&mut h, centre, centre + egui::vec2(120.0, 90.0));
    let moved = overlay(&mut h).maths_tools_panel.centre_of(MathsTool::Ruler).unwrap();
    assert!(((moved - centre) - egui::vec2(120.0, 90.0)).length() < 8.0, "{centre:?} -> {moved:?}");
    assert!(overlay(&mut h).strokes.is_empty(), "the drag was the ruler's, not the pen's");
    // Clear board still takes ink.
    drag(&mut h, pos2(300.0, 600.0), pos2(500.0, 600.0));
    assert_eq!(overlay(&mut h).strokes.len(), 1);
}

#[test]
fn typing_goes_to_the_calculator_only_while_the_pointer_is_over_it() {
    use crate::maths::maths_tools::MathsTool;
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.state_mut().maths.tools.enabled = MathsTool::ALL.into_iter().collect();
    teacher(&mut h);
    overlay(&mut h).maths_tools_panel.open_tool(MathsTool::Calculator);
    h.run_steps(3);
    let rect = h.ctx.memory(|m| m.area_rect(egui::Id::unique(("maths_tool", MathsTool::Calculator)))).expect("the calculator");
    h.event(Event::PointerMoved(rect.center()));
    h.run_steps(3);
    assert!(overlay(&mut h).keyboard_captured());
    h.key_press(Key::Num5);
    h.event(Event::Text("5".into()));
    h.run_steps(3);
    assert_eq!(overlay(&mut h).maths_tools_panel.calculator().calc.tokens.len(), 1, "the 5 went to the calculator");
    assert_eq!(slide(&h), Some(0), "and nothing else acted on the key");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(slide(&h), Some(0), "Enter is the calculator's equals here, not 'next slide'");
    // Off the calculator the show has its keys back.
    h.event(Event::PointerMoved(pos2(300.0, 600.0)));
    h.run_steps(3);
    assert!(!overlay(&mut h).keyboard_captured());
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(slide(&h), Some(1));
}

#[test]
fn the_whiteboard_is_a_blank_page_with_its_own_marks_and_the_slide_comes_back_as_it_was() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 300.0), pos2(500.0, 300.0));
    assert_eq!(overlay(&mut h).strokes.len(), 1);
    overlay(&mut h).set_whiteboard(true);
    h.run_steps(2);
    assert!(overlay(&mut h).strokes.is_empty(), "a fresh page: the slide's ink is put by");
    drag(&mut h, pos2(300.0, 400.0), pos2(500.0, 400.0));
    drag(&mut h, pos2(300.0, 500.0), pos2(500.0, 500.0));
    assert_eq!(overlay(&mut h).strokes.len(), 2);
    overlay(&mut h).set_whiteboard(false);
    assert_eq!(overlay(&mut h).strokes.len(), 1, "back on the slide with its one line");
    overlay(&mut h).set_whiteboard(true);
    assert_eq!(overlay(&mut h).strokes.len(), 2, "and the board kept what was written on it");
}

#[test]
fn the_whiteboard_button_toggles_and_the_arrows_bring_the_slide_back_instead_of_turning_it() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).open_palette();
    h.run_steps(3);
    h.get_by_label("Blank whiteboard").click();
    h.run_steps(3);
    assert!(overlay(&mut h).whiteboard.is_some());
    h.get_by_label("Next").click();
    h.run_steps(3);
    assert!(overlay(&mut h).whiteboard.is_none(), "Next returns to the slide");
    assert_eq!(slide(&h), Some(0), "without moving on");
}

#[test]
fn a_click_on_the_whiteboard_does_not_turn_the_page_and_choosing_black_swaps_a_black_pen() {
    use crate::maths::teacher_overlay::Board;
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).pen_colour = egui::Color32::BLACK;
    overlay(&mut h).set_whiteboard(true);
    click_at(&mut h, pos2(600.0, 400.0));
    assert_eq!(slide(&h), Some(0));
    overlay(&mut h).set_board_kind(Board::Black);
    assert_eq!(overlay(&mut h).whiteboard, Some(Board::Black));
    assert_eq!(overlay(&mut h).pen_colour, egui::Color32::WHITE);
    h.key_press(Key::ArrowRight);
    h.run_steps(3);
    assert_eq!(slide(&h), Some(1), "a key still turns the slide, which also leaves the board");
    assert!(overlay(&mut h).whiteboard.is_none());
}

#[test]
fn picking_a_maths_tool_closes_the_chooser_and_the_bar_is_gone_within_two_seconds() {
    use crate::maths::maths_tools::MathsTool;
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.state_mut().maths.tools.enabled = MathsTool::ALL.into_iter().collect();
    teacher(&mut h);
    overlay(&mut h).open_palette();
    overlay(&mut h).maths_tools_panel.open = true;
    h.run_steps(3);
    h.get_by_label("Calculator").click();
    h.run_steps(3);
    assert!(!overlay(&mut h).maths_tools_panel.open, "the chooser closes as soon as a tool is picked");
    assert!(overlay(&mut h).palette_open, "the bar waits a moment");
    // The pointer resting on the bar does not keep it: two seconds at the most.
    let on_bar = overlay(&mut h).palette_rect_for_test().center();
    h.event(Event::PointerMoved(on_bar));
    h.run_steps(60);
    assert!(overlay(&mut h).palette_open, "a second in, still there");
    h.run_steps(90);
    assert!(!overlay(&mut h).palette_open, "gone after two");
    assert!(overlay(&mut h).maths_tools_panel.has_visible_widgets(), "the calculator stays");
}

/// Writes pictures of the teacher overlay to `$DECKCRAFT_SHOTS` for a human to look at:
/// `DECKCRAFT_SHOTS=/some/dir cargo test -p deckcraft-ui-egui --lib screenshots_for_review -- --ignored`.
#[test]
#[ignore = "writes screenshots for review"]
fn screenshots_for_review() {
    use crate::maths::calculator::Key;
    use crate::maths::maths_tools::MathsTool;
    let dir = std::path::PathBuf::from(std::env::var("DECKCRAFT_SHOTS").unwrap_or_else(|_| "out".into()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut h = harness();
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    h.state_mut().maths.tools.enabled = MathsTool::ALL.into_iter().collect();
    teacher(&mut h);
    let shot = |h: &mut egui_kittest::Harness<'static, SlideApp>, name: &str| {
        h.run_steps(4);
        h.render().unwrap().save(dir.join(name)).unwrap();
    };
    // The toolbar out with the pen's choices beside it.
    overlay(&mut h).open_palette();
    overlay(&mut h).set_tool(Tool::Pen);
    shot(&mut h, "1-pen-popover.png");
    // Then tucked away, only the pen's tab left.
    overlay(&mut h).collapse_palette();
    shot(&mut h, "2-collapsed.png");
    // Instruments and the calculator on the board, with a timer.
    {
        let o = overlay(&mut h);
        o.open_palette();
        o.set_tool(Tool::Pointer);
        o.maths_tools_panel.open_tool(MathsTool::Ruler);
        o.maths_tools_panel.open_tool(MathsTool::Protractor);
        o.maths_tools_panel.open_tool(MathsTool::Calculator);
        let calc = o.maths_tools_panel.calculator();
        for k in [
            Key::Digit(1),
            Key::Frac,
            Key::Digit(3),
            Key::Right,
            Key::Right,
            Key::Plus,
            Key::Sqrt,
            Key::Digit(1),
            Key::Digit(2),
            Key::Right,
            Key::Equals,
        ] {
            calc.press(k);
        }
        o.add_timer();
    }
    shot(&mut h, "3-board.png");
    {
        let o = overlay(&mut h);
        o.maths_tools_panel.open = true;
        o.timers[0].setup = None;
        o.timers[0].running = true;
        o.timers[0].scale = 0.4;
    }
    shot(&mut h, "4-chooser-small-timer.png");
    // Turned instruments, a compass and the grid and number line cards.
    {
        let o = overlay(&mut h);
        o.maths_tools_panel = Default::default();
        o.collapse_palette();
        let m = &mut o.maths_tools_panel;
        m.set_pose(MathsTool::Ruler, pos2(520.0, 330.0), 0.35, 1.0);
        m.set_pose(MathsTool::Protractor, pos2(360.0, 600.0), -0.2, 0.9);
        m.set_pose(MathsTool::Compass, pos2(820.0, 560.0), -0.6, 1.0);
        m.open_tool(MathsTool::CoordinateGrid);
        m.open_tool(MathsTool::NumberLine);
        o.timers.clear();
    }
    shot(&mut h, "5-instruments-cards.png");
    // The calculator's home menu and a solved table, then the whiteboard.
    {
        let o = overlay(&mut h);
        o.maths_tools_panel = Default::default();
        o.maths_tools_panel.open_tool(MathsTool::Calculator);
        o.maths_tools_panel.calculator().press(Key::Home);
    }
    shot(&mut h, "6-calc-home.png");
    {
        let d = overlay(&mut h).maths_tools_panel.calculator();
        d.press(Key::Digit(3));
        for k in [Key::Digit(2), Key::X, Key::Square, Key::Minus, Key::Digit(1)] {
            d.press(k);
        }
        for _ in 0..4 {
            d.press(Key::Ok);
        }
    }
    shot(&mut h, "7-calc-table.png");
    {
        let o = overlay(&mut h);
        o.maths_tools_panel = Default::default();
        o.maths_tools_panel.set_pose(MathsTool::Ruler, pos2(600.0, 420.0), 0.0, 1.0);
        o.open_palette();
        o.set_board_kind(crate::maths::teacher_overlay::Board::Squared);
        o.set_whiteboard(true);
    }
    shot(&mut h, "8-whiteboard.png");
    // The calculator close up: a surd sum, an integral being typed, the CATALOG and SETTINGS menus.
    let calc_shot = |h: &mut egui_kittest::Harness<'static, SlideApp>, keys: &[Key], name: &str| {
        {
            let o = overlay(h);
            o.set_whiteboard(false);
            o.maths_tools_panel = Default::default();
            o.maths_tools_panel.open_tool(MathsTool::Calculator);
            let d = o.maths_tools_panel.calculator();
            for k in keys {
                d.press(*k);
            }
        }
        h.run_steps(4);
        h.render().unwrap().save(dir.join(name)).unwrap();
    };
    use Key::{Digit as D, Right};
    calc_shot(
        &mut h,
        &[D(1), D(0), Key::Sqrt, D(2), Right, Key::Plus, D(1), D(5), Key::Times, D(3), Key::Sqrt, D(3), Key::Equals],
        "9-calc-surds.png",
    );
    calc_shot(
        &mut h,
        &[Key::Integral, Key::Func(crate::maths::calculator::Func::Ln), Key::X, Key::RParen, Right, D(1), Right, Key::E],
        "10-calc-integral.png",
    );
    calc_shot(&mut h, &[Key::Catalog], "11-calc-catalog.png");
    calc_shot(&mut h, &[Key::Settings, D(1)], "12-calc-settings.png");
    // The other apps.
    let app_shot = |h: &mut egui_kittest::Harness<'static, SlideApp>, n: usize, keys: &[Key], name: &str| {
        {
            let o = overlay(h);
            o.set_whiteboard(false);
            o.maths_tools_panel = Default::default();
            o.maths_tools_panel.open_tool(MathsTool::Calculator);
            let d = o.maths_tools_panel.calculator();
            d.press(Key::Home);
            d.home_sel = n;
            d.press(Key::Ok);
            for k in keys {
                d.press(*k);
            }
        }
        h.run_steps(4);
        h.render().unwrap().save(dir.join(name)).unwrap();
    };
    app_shot(&mut h, 1, &[D(1), D(1), Key::Ok, D(3), Key::Ok, D(5), Key::Ok, Key::Equals, D(1)], "13-stats-results.png");
    app_shot(&mut h, 9, &[D(4), Key::Ok, Key::EqSign, Key::Var(0), D(1), Key::Times, D(2), Key::Ok, D(7), Key::Right], "14-sheet.png");
    app_shot(&mut h, 12, &[Key::Tools, D(2), D(1), Key::Var(5), Key::Plus, D(1), Key::Equals], "15-basen.png");
    app_shot(&mut h, 3, &[D(1), D(1), D(1), D(2), Key::Ok, Key::Ok, Key::Ok], "16-equation-menu.png");
}

/// A board whose browser reports a short screen (a 1080p television at 2x is 960 by 540 points):
/// the toolbar wraps into a second column but stays a narrow bar, and its tab can still close it.
#[test]
fn on_a_short_screen_the_toolbar_wraps_narrow_and_its_tab_closes_it() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(960.0, 540.0)).with_step_dt(1.0 / 60.0),
        |app| {
            app.ui.presenter_view = false;
            app.ui.maths.packs.insert(crate::maths::packs::MATHS.to_string());
        },
    );
    h.run_steps(2);
    teacher(&mut h);
    overlay(&mut h).open_palette();
    h.run_steps(3);
    let bar = overlay(&mut h).palette_rect_for_test();
    assert!(bar.width() < 200.0, "two columns of buttons at most, not the whole screen: {bar:?}");
    assert!(bar.height() <= 540.0, "{bar:?}");
    let tab = h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_palette_tab"))).expect("the tab");
    assert!(tab.max.x <= 960.0 && tab.min.x >= bar.max.x - 1.0, "the tab is beside the bar, on screen: {tab:?}");
    h.event(Event::PointerMoved(tab.center()));
    h.run_steps(1);
    h.event(Event::PointerButton { pos: tab.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.run_steps(1);
    h.event(Event::PointerButton { pos: tab.center(), button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert!(!overlay(&mut h).palette_open, "the tab put the toolbar away");
}

/// Press, follow `path` one point per frame, then hold still for `hold` frames and release.
fn stroke_then_hold(h: &mut egui_kittest::Harness<'static, SlideApp>, path: &[Pos2], hold: usize) {
    let btn = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.event(Event::PointerMoved(path[0]));
    h.run_steps(1);
    h.event(btn(path[0], true));
    h.run_steps(1);
    for &p in &path[1..] {
        h.event(Event::PointerMoved(p));
        h.run_steps(1);
    }
    h.run_steps(hold);
}

fn release(h: &mut egui_kittest::Harness<'static, SlideApp>, at: Pos2) {
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
}

/// A wobbly, hand-drawn polyline through `corners`, closed when `close` is set.
fn rough(corners: &[Pos2], close: bool) -> Vec<Pos2> {
    let mut all = corners.to_vec();
    if close {
        all.push(corners[0]);
    }
    let mut out = vec![];
    for (n, w) in all.windows(2).enumerate() {
        for k in 0..20 {
            let t = k as f32 / 20.0;
            let wobble = (((n * 20 + k) as f32 * 1.7).sin()) * 1.5;
            out.push(w[0].lerp(w[1], t) + egui::vec2(wobble, -wobble));
        }
    }
    out.push(*all.last().unwrap());
    out
}

fn circle_path(c: Pos2, r: f32) -> Vec<Pos2> {
    (0..=48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            c + egui::vec2(r * a.cos(), r * a.sin() * 0.98) + egui::vec2((i as f32 * 2.3).sin(), (i as f32 * 1.9).cos()) * 1.5
        })
        .collect()
}

#[test]
fn holding_the_pen_still_snaps_a_rough_line_a_circle_and_a_rectangle() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 45);
    release(&mut h, *line.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (0, 1), "the line became one shape");
    assert_eq!(o.shapes[0].kind, crate::maths::teacher_overlay::ShapeKind::Line);

    let circle = circle_path(pos2(800.0, 500.0), 90.0);
    stroke_then_hold(&mut h, &circle, 45);
    release(&mut h, *circle.last().unwrap());
    assert_eq!(overlay(&mut h).shapes.last().unwrap().kind, crate::maths::teacher_overlay::ShapeKind::Ellipse);

    let rect = rough(&[pos2(200.0, 450.0), pos2(450.0, 450.0), pos2(450.0, 650.0), pos2(200.0, 650.0)], true);
    stroke_then_hold(&mut h, &rect, 45);
    release(&mut h, *rect.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!(o.shapes.last().unwrap().kind, crate::maths::teacher_overlay::ShapeKind::Rect);
    assert_eq!((o.strokes.len(), o.shapes.len()), (0, 3));
}

#[test]
fn the_draft_snaps_while_the_pen_is_still_down() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 10);
    assert!(!overlay(&mut h).is_snapped_for_test(), "not yet: only a sixth of a second");
    h.run_steps(30);
    assert!(overlay(&mut h).is_snapped_for_test(), "snapped while still held");
    // Carrying on drawing drops the snap and keeps the freehand stroke.
    let more = [pos2(620.0, 330.0), pos2(640.0, 380.0), pos2(650.0, 420.0)];
    stroke_then_hold_continue(&mut h, &more);
    assert!(!overlay(&mut h).is_snapped_for_test());
    release(&mut h, more[2]);
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0), "the freehand stroke stayed as drawn");
}

fn stroke_then_hold_continue(h: &mut egui_kittest::Harness<'static, SlideApp>, path: &[Pos2]) {
    for &p in path {
        h.event(Event::PointerMoved(p));
        h.run_steps(1);
    }
}

#[test]
fn moving_through_without_pausing_never_snaps() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 0);
    release(&mut h, *line.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
}

#[test]
fn with_snap_shapes_off_holding_still_leaves_the_stroke_alone() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    overlay(&mut h).snap_shapes = false;
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 60);
    release(&mut h, *line.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
}

#[test]
fn the_highlighter_never_snaps() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Highlighter);
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 60);
    release(&mut h, *line.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
}

#[test]
fn a_held_squiggle_that_is_no_shape_stays_as_drawn() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let scribble: Vec<Pos2> =
        (0..80).map(|i| pos2(300.0 + i as f32 * 4.0, 400.0 + (i as f32 * 0.9).sin() * 40.0 * (i as f32 * 0.13).cos())).collect();
    stroke_then_hold(&mut h, &scribble, 45);
    release(&mut h, *scribble.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
}

#[test]
fn undo_takes_back_a_snapped_shape_in_one_step_and_the_eraser_still_works_on_it() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 200.0), pos2(500.0, 260.0));
    let line = rough(&[pos2(300.0, 500.0), pos2(600.0, 512.0)], false);
    stroke_then_hold(&mut h, &line, 45);
    release(&mut h, *line.last().unwrap());
    assert_eq!(overlay(&mut h).shapes.len(), 1);
    // The eraser cuts the snapped line.
    overlay(&mut h).set_tool(Tool::Eraser);
    drag(&mut h, pos2(440.0, 506.0), pos2(460.0, 506.0));
    let o = overlay(&mut h);
    assert!(o.shapes.is_empty() && !o.strokes.is_empty(), "the shape was cut into ink");
    o.undo();
    o.undo();
    assert!(o.shapes.is_empty() && o.strokes.len() == 1, "the cut pieces share the line's place in the undo order");
}

#[test]
fn undo_removes_a_snapped_shape_as_one_mark() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    drag(&mut h, pos2(300.0, 200.0), pos2(500.0, 260.0));
    let line = rough(&[pos2(300.0, 500.0), pos2(600.0, 512.0)], false);
    stroke_then_hold(&mut h, &line, 45);
    release(&mut h, *line.last().unwrap());
    assert_eq!((overlay(&mut h).strokes.len(), overlay(&mut h).shapes.len()), (1, 1));
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    assert_eq!((overlay(&mut h).strokes.len(), overlay(&mut h).shapes.len()), (1, 0), "only the snapped shape went");
}

#[test]
fn a_snapped_triangle_is_one_closed_stroke() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let tri = rough(&[pos2(400.0, 300.0), pos2(600.0, 600.0), pos2(200.0, 600.0)], true);
    stroke_then_hold(&mut h, &tri, 45);
    release(&mut h, *tri.last().unwrap());
    let o = overlay(&mut h);
    assert_eq!((o.strokes.len(), o.shapes.len()), (1, 0));
    let pts = &o.strokes[0].points;
    assert_eq!(pts.first(), pts.last(), "closed");
    assert!(pts.len() > 20, "edges are filled in so painting keeps the corners sharp");
}

#[test]
fn a_stale_snap_never_paints_over_a_later_shape_draft() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    let line = rough(&[pos2(300.0, 300.0), pos2(600.0, 312.0)], false);
    stroke_then_hold(&mut h, &line, 45);
    assert!(overlay(&mut h).is_snapped_for_test());
    // The tool changes mid-stroke (a keyboard shortcut): the draft goes and the snap must go with it.
    overlay(&mut h).set_tool(Tool::Shape);
    h.run_steps(2);
    assert!(!overlay(&mut h).is_snapped_for_test());
}

#[test]
fn the_still_radius_grows_on_big_boards_but_never_shrinks() {
    use crate::maths::teacher_overlay::still_radius;
    assert_eq!(still_radius(1.0), 3.0);
    assert_eq!(still_radius(0.5), 3.0, "small windows keep the physical finger tolerance");
    assert_eq!(still_radius(2.0), 6.0);
}

// "Tidy writing" on the board.

use crate::maths::ink_tests::{Strokes, trained, write};
use crate::maths::teacher_overlay::{EraseMode, ShapeKind, Stroke, TidyReady};

const SIZE: f32 = 60.0;

/// A Teacher Mode show with a trained profile and the pen out.
fn writer() -> egui_kittest::Harness<'static, SlideApp> {
    let mut h = harness();
    h.state_mut().run("handwriting.import", json!({"json": trained().to_json()})).unwrap();
    teacher(&mut h);
    overlay(&mut h).set_tool(Tool::Pen);
    h.run_steps(2);
    h
}

fn ink(h: &mut egui_kittest::Harness<'static, SlideApp>, strokes: &[Vec<Pos2>]) {
    for s in strokes {
        overlay(h).ink_for_test(s);
    }
}

fn tidy(h: &mut egui_kittest::Harness<'static, SlideApp>) {
    let ctx = h.ctx.clone();
    overlay(h).tidy_writing(&ctx, &trained(), 0.0);
    h.run_steps(2);
}

fn typed(h: &mut egui_kittest::Harness<'static, SlideApp>) -> Vec<String> {
    overlay(h).texts.iter().map(|t| t.text.clone()).collect()
}

fn two_lines(h: &mut egui_kittest::Harness<'static, SlideApp>) -> Vec<Stroke> {
    ink(h, &write("12 + 3", pos2(300.0, 250.0), SIZE, 1));
    ink(h, &write("45", pos2(300.0, 500.0), SIZE, 2));
    overlay(h).strokes.clone()
}

#[test]
fn tidy_turns_writing_into_text_and_one_undo_brings_it_back_exactly() {
    let mut h = writer();
    let before = two_lines(&mut h);
    let colour = overlay(&mut h).pen_colour;
    tidy(&mut h);
    assert_eq!(typed(&mut h), ["12 + 3", "45"]);
    let o = overlay(&mut h);
    assert!(o.strokes.is_empty());
    assert_eq!(o.notice_for_test(), Some("Tidied 2 lines"));
    for t in &o.texts {
        assert_eq!(t.colour, colour);
        assert!((250.0 - SIZE..520.0).contains(&t.area.center().y), "{:?}", t.area);
        assert!((290.0..330.0).contains(&t.area.min.x), "{:?}", t.area);
        assert!(t.size > SIZE && t.size < SIZE * 2.0, "capitals as tall as the writing: {}", t.size);
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run_steps(2);
    let o = overlay(&mut h);
    assert!(o.texts.is_empty());
    assert_eq!(o.strokes, before);
    tidy(&mut h);
    assert_eq!(typed(&mut h).len(), 2, "an undone tidy can be asked for again");
}

#[test]
fn undo_after_tidy_still_goes_newest_first() {
    let mut h = writer();
    let before = two_lines(&mut h);
    tidy(&mut h);
    ink(&mut h, &[vec![pos2(800.0, 600.0), pos2(950.0, 640.0)]]);
    let o = overlay(&mut h);
    o.undo();
    assert_eq!((o.strokes.len(), o.texts.len()), (0, 2), "the later stroke went first");
    o.undo();
    assert_eq!(o.strokes, before);
    o.undo();
    assert_eq!(o.strokes, before[..before.len() - 1], "then the last stroke written");
}

#[test]
fn a_second_tidy_only_adds_new_writing_and_unread_ink_stays() {
    let mut h = writer();
    two_lines(&mut h);
    let scribble: Vec<Pos2> = (0..60).map(|i| pos2(700.0 + i as f32 * 3.0, 600.0 + (i as f32 * 1.3).sin() * 40.0)).collect();
    ink(&mut h, std::slice::from_ref(&scribble));
    tidy(&mut h);
    assert_eq!(overlay(&mut h).notice_for_test(), Some("Tidied 2 lines, left 1 stroke as written"));
    let first = overlay(&mut h).texts.clone();
    tidy(&mut h);
    assert_eq!(overlay(&mut h).texts, first);
    assert_eq!(overlay(&mut h).notice_for_test(), Some("Nothing to tidy: left 1 stroke as written"));
    ink(&mut h, &write("73", pos2(700.0, 350.0), SIZE, 3));
    tidy(&mut h);
    assert_eq!(typed(&mut h), ["12 + 3", "45", "73"]);
    overlay(&mut h).undo();
    assert_eq!(overlay(&mut h).texts, first, "only the second press is undone");
    assert_eq!(overlay(&mut h).strokes[0].points, scribble);
}

#[test]
fn a_power_added_to_tidied_text_stays_as_ink() {
    let power = write("3", pos2(0.0, 0.0), SIZE * 0.55, 5);
    let at = |dx: f32, dy: f32| -> Strokes { power.iter().map(|s| s.iter().map(|p| *p + egui::vec2(dx, dy)).collect()).collect() };
    let mut h = writer();
    ink(&mut h, &write("12", pos2(300.0, 300.0), SIZE, 4));
    let end = overlay(&mut h).strokes.iter().flat_map(|s| s.points.iter()).map(|p| p.x).fold(0.0, f32::max);
    // Alone on the board it reads as a digit; beside tidied writing it is a power.
    ink(&mut h, &at(900.0, 600.0));
    tidy(&mut h);
    assert_eq!(typed(&mut h), ["12", "3"]);
    h.state_mut().show.as_mut().unwrap().teacher.as_mut().unwrap().clear();
    ink(&mut h, &write("12", pos2(300.0, 300.0), SIZE, 4));
    tidy(&mut h);
    ink(&mut h, &at(end + 8.0, 300.0 - SIZE * 0.75));
    tidy(&mut h);
    assert_eq!(typed(&mut h), ["12"], "{:?}", overlay(&mut h).notice_for_test());
    assert_eq!(overlay(&mut h).strokes.len(), 1);
}

#[test]
fn tidy_never_makes_a_power_part_of_the_line() {
    let mut h = writer();
    ink(&mut h, &write("x", pos2(300.0, 300.0), SIZE, 6));
    let end = overlay(&mut h).strokes.iter().flat_map(|s| s.points.iter()).map(|p| p.x).fold(0.0, f32::max);
    ink(&mut h, &write("2", pos2(end + 6.0, 300.0 - SIZE * 0.5), SIZE * 0.5, 7));
    let before = overlay(&mut h).strokes.clone();
    tidy(&mut h);
    assert!(overlay(&mut h).texts.is_empty(), "{:?}", typed(&mut h));
    assert_eq!(overlay(&mut h).strokes, before);
}

#[test]
fn writing_either_side_of_a_snapped_fraction_bar_stays_as_ink() {
    let mut h = writer();
    ink(&mut h, &write("12", pos2(300.0, 300.0), SIZE, 8));
    ink(&mut h, &write("45", pos2(300.0, 400.0), SIZE, 9));
    let o = overlay(&mut h);
    o.set_tool(Tool::Shape);
    o.shape_kind = ShapeKind::Line;
    drag(&mut h, pos2(290.0, 320.0), pos2(390.0, 320.0));
    assert_eq!(overlay(&mut h).shapes.len(), 1);
    tidy(&mut h);
    assert!(overlay(&mut h).texts.is_empty(), "{:?}", typed(&mut h));
}

#[test]
fn highlighter_shapes_and_two_colour_lines_are_left_alone() {
    let mut h = writer();
    overlay(&mut h).set_tool(Tool::Highlighter);
    ink(&mut h, &write("45", pos2(300.0, 300.0), SIZE, 10));
    tidy(&mut h);
    assert!(overlay(&mut h).texts.is_empty());
    assert_eq!(overlay(&mut h).notice_for_test(), Some("No pen writing to tidy"));

    overlay(&mut h).clear();
    overlay(&mut h).set_tool(Tool::Pen);
    ink(&mut h, &write("45", pos2(300.0, 300.0), SIZE, 10));
    overlay(&mut h).ink_is_shape_for_test();
    tidy(&mut h);
    assert!(overlay(&mut h).texts.is_empty());

    overlay(&mut h).clear();
    let line = write("45", pos2(300.0, 300.0), SIZE, 10);
    let (first, rest) = line.split_at(1);
    ink(&mut h, first);
    overlay(&mut h).pen_colour = egui::Color32::BLUE;
    ink(&mut h, rest);
    tidy(&mut h);
    assert!(overlay(&mut h).texts.is_empty(), "{:?}", typed(&mut h));
    assert_eq!(overlay(&mut h).strokes.len(), line.len());
}

#[test]
fn both_erasers_and_a_flat_hand_remove_typed_text() {
    for mode in [EraseMode::Pixel, EraseMode::Stroke] {
        let mut h = writer();
        two_lines(&mut h);
        tidy(&mut h);
        let at = overlay(&mut h).texts[1].area.center();
        let o = overlay(&mut h);
        o.erase_mode = mode;
        o.erase_at(pos2(1100.0, 700.0));
        assert_eq!(o.texts.len(), 2, "a miss leaves it");
        o.erase_at(at);
        assert_eq!(typed(&mut h), ["12 + 3"], "{mode:?}");
        // Undo brings back only what was not rubbed out.
        let o = overlay(&mut h);
        o.undo();
        assert!(o.texts.is_empty() && o.strokes.iter().flat_map(|s| s.points.iter()).all(|p| p.y < 350.0));
    }
    let mut h = writer();
    two_lines(&mut h);
    tidy(&mut h);
    let at = overlay(&mut h).texts[0].area.center();
    overlay(&mut h).palm_wipe(Some(at));
    assert_eq!(typed(&mut h), ["45"]);
}

#[test]
fn typed_text_clears_and_stays_with_its_slide_and_board() {
    let mut h = writer();
    overlay(&mut h).on_slide_change(0);
    two_lines(&mut h);
    tidy(&mut h);
    let o = overlay(&mut h);
    o.set_whiteboard(true);
    assert!(o.texts.is_empty(), "the board has its own marks");
    o.set_whiteboard(false);
    assert_eq!(o.texts.len(), 2);
    o.on_slide_change(1);
    assert!(o.texts.is_empty());
    o.on_slide_change(0);
    assert_eq!(o.texts.len(), 2);
    o.clear();
    assert!(o.texts.is_empty() && o.strokes.is_empty());
}

#[test]
fn the_tidy_button_waits_for_training_and_then_works() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).open_palette();
    overlay(&mut h).set_tool(Tool::Pen);
    h.run_steps(3);
    assert_eq!(overlay(&mut h).tidy_ready, TidyReady::Untrained);
    ink(&mut h, &write("45", pos2(500.0, 300.0), SIZE, 11));
    h.get_by_label("Tidy writing").click();
    h.run_steps(3);
    assert!(overlay(&mut h).texts.is_empty(), "disabled until trained");

    h.state_mut().run("handwriting.import", json!({"json": trained().to_json()})).unwrap();
    h.run_steps(3);
    assert_eq!(overlay(&mut h).tidy_ready, TidyReady::Ready);
    h.get_by_label("Tidy writing").click();
    h.run_steps(3);
    assert_eq!(typed(&mut h), ["45"]);
    assert_eq!(slide(&h), Some(0), "the press did not turn the page");
    h.run_steps(300);
    assert_eq!(overlay(&mut h).notice_for_test(), None, "the message goes away");
}

#[test]
#[ignore = "writes pictures for review; set TIDY_SHOTS"]
fn look_at_tidy() {
    let Ok(dir) = std::env::var("TIDY_SHOTS") else { return };
    for (name, board) in [("white", crate::maths::teacher_overlay::Board::White), ("black", crate::maths::teacher_overlay::Board::Black)] {
        let mut h = writer();
        overlay(&mut h).set_board_kind(board);
        overlay(&mut h).set_whiteboard(true);
        overlay(&mut h).set_tool(Tool::Pen);
        let working = write("12 + 3 = 15", pos2(200.0, 250.0), SIZE, 1);
        ink(&mut h, &working);
        ink(&mut h, &write("(4 × 5) ÷ 2", pos2(200.0, 420.0), SIZE, 2));
        ink(&mut h, &write("cos x", pos2(200.0, 590.0), SIZE, 3));
        overlay(&mut h).open_palette();
        h.run_steps(3);
        h.render().unwrap().save(format!("{dir}/{name}-before.png")).unwrap();
        tidy(&mut h);
        // The writing again, faintly and just below, to compare size and line.
        overlay(&mut h).set_tool(Tool::Highlighter);
        ink(&mut h, &working);
        h.run_steps(3);
        h.render().unwrap().save(format!("{dir}/{name}-after.png")).unwrap();
        for (size, w, wide) in [("phone", 390.0, 844.0), ("board", 960.0, 540.0)] {
            for (state, import) in [("untrained", false), ("ready", true)] {
                let mut h = harness();
                h.set_size(egui::vec2(w, wide));
                if import {
                    h.state_mut().run("handwriting.import", json!({"json": trained().to_json()})).unwrap();
                }
                teacher(&mut h);
                overlay(&mut h).set_board_kind(board);
                overlay(&mut h).set_whiteboard(true);
                overlay(&mut h).open_palette();
                overlay(&mut h).set_tool(Tool::Pen);
                overlay(&mut h).options_open = true;
                h.run_steps(4);
                h.render().unwrap().save(format!("{dir}/{name}-{size}-{state}.png")).unwrap();
            }
        }
    }
}

#[test]
fn a_really_snapped_triangle_is_not_read_as_writing() {
    let mut h = writer();
    let tri = rough(&[pos2(400.0, 300.0), pos2(600.0, 600.0), pos2(200.0, 600.0)], true);
    stroke_then_hold(&mut h, &tri, 45);
    release(&mut h, *tri.last().unwrap());
    assert_eq!(overlay(&mut h).strokes.len(), 1);
    tidy(&mut h);
    assert_eq!(overlay(&mut h).notice_for_test(), Some("No pen writing to tidy"));
}

#[test]
fn the_pieces_of_an_erased_snapped_line_are_not_read_as_writing() {
    let mut h = writer();
    let line = rough(&[pos2(300.0, 500.0), pos2(600.0, 512.0)], false);
    stroke_then_hold(&mut h, &line, 45);
    release(&mut h, *line.last().unwrap());
    assert_eq!(overlay(&mut h).shapes.len(), 1);
    overlay(&mut h).erase_at(pos2(450.0, 506.0));
    assert_eq!((overlay(&mut h).strokes.len(), overlay(&mut h).shapes.len()), (2, 0));
    tidy(&mut h);
    assert_eq!(overlay(&mut h).notice_for_test(), Some("No pen writing to tidy"));
}

#[test]
fn small_letters_are_typed_no_taller_than_they_were_written() {
    let mut h = writer();
    ink(&mut h, &write("cos", pos2(300.0, 300.0), SIZE, 3));
    let written: Vec<Pos2> = overlay(&mut h).strokes.iter().flat_map(|s| s.points.clone()).collect();
    let written = egui::Rect::from_points(&written);
    tidy(&mut h);
    assert_eq!(typed(&mut h), ["cos"]);
    let area = overlay(&mut h).texts[0].area;
    assert!(area.height() <= 1.2 * written.height(), "typed {} against {}", area.height(), written.height());
}

fn short_board() -> egui_kittest::Harness<'static, SlideApp> {
    // A 1080p board at 2x: 960 by 540 points, as a big classroom TV is usually run.
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.go", &json!({"index": 0})).unwrap();
    let mut h = crate::test_harness::harness_set_up(
        s,
        Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(960.0, 540.0)).with_step_dt(1.0 / 60.0),
        |app| app.ui.presenter_view = false,
    );
    h.run_steps(2);
    h.state_mut().run("app.pack", json!({"id": "maths", "on": true})).unwrap();
    teacher(&mut h);
    overlay(&mut h).pinned = true;
    overlay(&mut h).open_palette();
    overlay(&mut h).maths_tools_panel.toggle();
    h.run_steps(3);
    h
}

#[test]
fn every_maths_tool_is_offered_to_begin_with_as_on_the_mac() {
    let h = short_board();
    for tool in crate::maths::maths_tools::MathsTool::ALL {
        assert_eq!(h.query_all_by_label(tool.label()).count(), 1, "{} has a tile", tool.label());
    }
}

#[test]
fn choosing_tools_on_a_short_board_stays_on_screen_and_clear_of_the_toolbar_tab() {
    let mut h = short_board();
    h.get_by_label("Choose tools").click();
    h.run_steps(5);
    let r = overlay(&mut h).maths_tools_panel.chooser_rect().expect("the chooser is out");
    assert!(r.min.y >= 0.0 && r.max.y <= 540.0, "the chooser runs off the screen: {r:?}");
    assert!(r.width() < 480.0, "the chooser is a card, not a sheet across the screen: {r:?}");
    let tab = h.ctx.memory(|m| m.area_rect(egui::Id::unique("teacher_palette_tab"))).expect("the tab");
    assert!(!r.intersects(tab), "the chooser covers the tab that puts the toolbar away: {r:?} over {tab:?}");
    // Its close button still works once it is expanded.
    h.get_by_label("Close the maths tools").click();
    h.run_steps(3);
    assert!(!overlay(&mut h).maths_tools_panel.open);
}

#[test]
fn a_tap_on_the_board_puts_the_maths_tools_away_and_does_nothing_else() {
    let mut h = short_board();
    overlay(&mut h).set_tool(Tool::Pen);
    overlay(&mut h).maths_tools_panel.open = true;
    h.run_steps(3);
    let page = slide(&h);
    click(&mut h, pos2(800.0, 400.0));
    assert!(!overlay(&mut h).maths_tools_panel.open, "the tap put the chooser away");
    assert!(overlay(&mut h).strokes.is_empty(), "and left no dot of ink");
    assert_eq!(slide(&h), page);
    // The next tap writes as usual.
    click(&mut h, pos2(800.0, 400.0));
    assert_eq!(overlay(&mut h).strokes.len(), 1);
}

/// View ▸ Teacher ▸ Colour-blind-safe pens: the pens and highlighters switch to the Okabe–Ito
/// colours, and a colour already chosen moves to its partner (red to vermilion and back).
#[test]
fn colour_safe_pens_switch_the_colours_on_offer_and_the_chosen_one() {
    use crate::maths::teacher_overlay::{HIGHLIGHT_COLOURS, PEN_COLOURS, SAFE_HIGHLIGHT_COLOURS, SAFE_PEN_COLOURS, highlight_colour};
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).pen_colour = PEN_COLOURS[2].1;
    assert_eq!(h.state_mut().run("show.teacherColourSafe", json!({"on": true})).unwrap(), json!({"on": true}));
    h.run_steps(2);
    assert!(h.state().ui.maths.colour_safe_pens);
    let o = overlay(&mut h);
    assert!(o.colour_safe());
    assert_eq!(o.pen_colour, SAFE_PEN_COLOURS[2].1, "green became bluish green");
    assert_eq!(o.highlight_colour, highlight_colour(SAFE_HIGHLIGHT_COLOURS[0].1));

    h.state_mut().run("show.teacherColourSafe", json!({})).unwrap();
    h.run_steps(2);
    let o = overlay(&mut h);
    assert!(!o.colour_safe());
    assert_eq!(o.pen_colour, PEN_COLOURS[2].1, "and back");
    assert_eq!(o.highlight_colour, highlight_colour(HIGHLIGHT_COLOURS[0].1));
}

/// The switch beside the colours in Teacher Mode changes the same setting, so it is remembered.
#[test]
fn the_colour_safe_switch_in_teacher_mode_changes_the_setting() {
    let mut h = harness();
    teacher(&mut h);
    overlay(&mut h).palette_open = true;
    overlay(&mut h).press_colour_safe_for_test();
    h.run_steps(3);
    assert!(h.state().ui.maths.colour_safe_pens);
    assert!(overlay(&mut h).colour_safe());
}

/// The colour-blind-safe pens really are further apart for red-green colour-blind pupils than
/// the usual red, blue and green.
#[test]
fn colour_safe_pens_stay_apart_for_red_green_colour_blindness() {
    use crate::maths::teacher_overlay::{PEN_COLOURS, SAFE_PEN_COLOURS};
    use deckcraft_model::colour_vision::{Vision, closest};
    let rgb = |c: egui::Color32| deckcraft_color::Rgba::rgb(c.r(), c.g(), c.b());
    let usual: Vec<_> = PEN_COLOURS.iter().take(3).map(|(_, c)| rgb(*c)).collect();
    let safe: Vec<_> = SAFE_PEN_COLOURS.iter().take(3).map(|(_, c)| rgb(*c)).collect();
    // Green-blind (deuteranopia, the commonest): red and green nearly meet; the safe pens do not.
    let (d_safe, d_usual) = (closest(&safe, Vision::Deutan), closest(&usual, Vision::Deutan));
    assert!(d_safe > 2.0 * d_usual, "deutan: {d_safe:.1} vs {d_usual:.1}");
    // Red-blind: the usual pens hold up better, and the safe ones are still further apart.
    let (p_safe, p_usual) = (closest(&safe, Vision::Protan), closest(&usual, Vision::Protan));
    assert!(p_safe > p_usual && p_safe >= 30.0, "protan: {p_safe:.1} vs {p_usual:.1}");
}

/// Both settings are saved with the rest of the maths settings, off on a fresh install.
#[test]
fn projector_and_colour_safe_settings_are_saved() {
    let fresh: crate::maths::app::MathsUi = serde_json::from_value(json!({})).unwrap();
    assert!(!fresh.projector_contrast && !fresh.colour_safe_pens);
    let on = crate::maths::app::MathsUi { projector_contrast: true, colour_safe_pens: true, ..Default::default() };
    let v = serde_json::to_value(&on).unwrap();
    assert_eq!((v["projectorContrast"].as_bool(), v["colourSafePens"].as_bool()), (Some(true), Some(true)));
    assert_eq!(serde_json::from_value::<crate::maths::app::MathsUi>(v).unwrap(), on);
}
