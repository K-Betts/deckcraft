//! The maths edition's ribbon groups. Subject packs add; they never move what is already there
//! (principle 4).

use super::fold::{RibbonGroup, RibbonRow};
use craft::keymap::CommandRef;
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Props as _, Show as _, ShowContainer as _};
use craft::ui::layout_components::Stack;
use serde_json::json;

use crate::SlideApp;
use crate::icons::Icon;
use crate::maths::packs;

/// Insert: Get Ready Starter, Practice Questions, Exam Question, Question Library, Questions, Graph and Ask AI (Maths pack).
pub(super) fn insert_group(app: &mut SlideApp, row: &mut RibbonRow<'_, '_>) {
    if !app.pack_on(packs::MATHS) {
        return;
    }
    let ask_ai = app.ask_ai_available();
    row.group(RibbonGroup::new("maths", "Maths", Icon::NewSlide.id().into()), |ui| {
        for (icon, label, id) in [
            (Icon::NewSlide, "Get Ready Starter", "getReady"),
            (Icon::NewSlide, "Practice Questions", "practice"),
            (Icon::NewSlide, "Exam Question", "examQuestion"),
            (Icon::OpenFolder, "Question Library", "examLibrary"),
            // Drawn as ordinary shapes; with one selected, these open on its settings.
            (Icon::Ruler, "Number Line", "numberLine"),
            (Icon::Gridlines, "Coordinate Grid", "coordinateGrid"),
        ] {
            Button::command(CommandRef::with_params("app.dialog", json!({"id": id})))
                .label(label)
                .icon(icon.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
        }
        // Questions: type a skill, choose how many, and the set goes in (the Questions pane
        // beside a set fine-tunes it).
        Button::command(CommandRef::with_params("app.dialog", json!({"id": crate::dialogs::maths::insert_questions::ID})))
            .label("Questions")
            .icon(Icon::NewSlide.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        // Graph of a function: type y = f(x), choose the axes; also opens on a selected graph.
        Button::command(CommandRef::with_params("app.dialog", json!({"id": crate::dialogs::maths::function_graph::ID})))
            .label("Graph")
            .icon(Icon::Chart.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        // Desktop only: the web version has no Ask AI.
        if ask_ai {
            Button::command("ai.pane").label("Ask AI").icon(Icon::Comment.id()).arrangement(Arrangement::Stacked).show(ui);
        }
    });
}

/// Animations: Reveal Steps (Maths pack).
pub(super) fn animations_group(app: &mut SlideApp, row: &mut RibbonRow<'_, '_>) {
    if !app.pack_on(packs::MATHS) {
        return;
    }
    row.group(RibbonGroup::new("revealSteps", "Maths", Icon::Numbering.id().into()), |ui| {
        Button::command("animation.steps").label("Reveal Steps").icon(Icon::Numbering.id()).arrangement(Arrangement::Stacked).show(ui);
    });
}

/// View: Teacher Mode, and whether its marks stay when the slide changes.
pub(super) fn view_group(app: &mut SlideApp, row: &mut RibbonRow<'_, '_>) {
    row.group(RibbonGroup::new("teacher", "Teacher", Icon::PlayFromCurrent.id().into()), |ui| {
        Button::command(CommandRef::with_params("show.teacher", json!({"on": true})))
            .label("Teacher Mode")
            .icon(Icon::PlayFromCurrent.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        Stack::new().show(ui, |ui, _| {
            Checkbox::new(Bind::given(app.ui.maths.keep_annotations_on_advance)).command("show.teacherKeep").label("Keep marks on advance").show(ui);
            Button::command(CommandRef::with_params("handwriting.train", json!({"on": true}))).label("Train handwriting…").show(ui);
        });
        Stack::new().show(ui, |ui, _| {
            Checkbox::new(Bind::given(app.ui.maths.colour_safe_pens)).command("show.teacherColourSafe").label("Colour-blind-safe pens").show(ui);
            Checkbox::new(Bind::given(app.ui.maths.projector_contrast)).command("show.projector").label("Projector contrast").show(ui);
        });
    });
}
