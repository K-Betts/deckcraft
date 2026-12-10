//! The maths edition's ribbon fit, as its earlier ribbon fitted (`git show 9ff0d5be:crates/ui-egui/src/ribbon/fold.rs`):
//! whole groups keep their labels from the start of the row while they fit, and the groups after them fold into one
//! "More" button at the row's end, whose popover shows them at full size. The framework's own fit
//! (`RibbonFit::Reduce`) takes the labels off every group before it folds any, and folds each group into a button of
//! its own; `RibbonFit` has no setting for this rule, so it lives here, over the framework's scrolling fit
//! (`RibbonFit::Scroll`, every group at full size), which this module keeps from ever needing to scroll.
//!
//! The tab functions call [`RibbonRow::group`] in order, as on the framework's row (this module's types stand in for
//! `craft::menu::ribbon`'s). Each group's right edge is learned from the ribbon's inspected record when it shows and
//! kept per tab, so the next pass knows how many leading groups fit; a group never measured shows (the row scrolls for
//! that one pass) and is measured, so the next pass folds. The More popover runs the tab function again, showing only
//! the groups the row left out, so no control is built twice in one place and nothing is lost in a narrow window.

use std::collections::HashMap;
use std::hash::Hash;

use craft::menu::RibbonOutput;
use craft::menu::ribbon::RibbonLook;
use craft::ui::buttons::{Arrangement, Button, ControlPlace, GroupLevel};
use craft::ui::contract::{Bind, Gap, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Divider;
use craft::ui::layout_components::Row;
use craft::ui::popover::Popover;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::env::{Env, Label, Word, with_env};
use craft::ui::runtime::memory::key_salt;
use egui::{Id, Rect, Ui};

use crate::icons::Icon;

/// A group of the ribbon, as `craft::menu::ribbon::RibbonGroup`, keeping its key for the fit.
pub(crate) struct RibbonGroup<'a> {
    inner: craft::menu::ribbon::RibbonGroup<'a>,
    key: u64,
}

impl<'a> RibbonGroup<'a> {
    /// A group identified by `key`, titled `title`, with `icon` on its button.
    pub(crate) fn new(key: impl Hash, title: impl Into<Label>, icon: IconSpec<'a>) -> Self {
        RibbonGroup { inner: craft::menu::ribbon::RibbonGroup::new(&key, title, icon), key: key_salt(&key) }
    }
}

enum Target<'r, 'a> {
    /// The ribbon's row: the groups before the cut.
    Ribbon(&'r mut craft::menu::ribbon::RibbonRow<'a>),
    /// The More popover's body: the groups from the cut on.
    Overflow(&'r mut Ui, RibbonLook),
}

/// The row a tab function fills: the ribbon's own row, or the More popover's body.
pub(crate) struct RibbonRow<'r, 'a> {
    target: Target<'r, 'a>,
    /// How many leading groups the ribbon's row shows.
    cut: usize,
    /// Every group's key, in the order the tab function added them.
    keys: Vec<u64>,
}

impl<'r, 'a> RibbonRow<'r, 'a> {
    fn new(target: Target<'r, 'a>, cut: usize) -> Self {
        RibbonRow { target, cut, keys: Vec::new() }
    }

    /// Adds `group`: on the ribbon's row when it comes before the cut, in the More popover when it comes after.
    pub(crate) fn group(&mut self, group: RibbonGroup<'_>, mut add: impl FnMut(&mut Ui)) -> &mut Self {
        let at = self.keys.len();
        self.keys.push(group.key);
        match &mut self.target {
            Target::Ribbon(row) if at < self.cut => {
                row.group(group.inner, |ui| {
                    // Every group stands the body's height, so each tab's row, and the canvas under it, keep one height
                    // whatever its tallest control.
                    craft::ui::layout::place_in_flow(ui, egui::vec2(0.0, BODY));
                    add(ui);
                });
            }
            Target::Overflow(ui, look) if at >= self.cut => {
                // A rule between the folded groups, as the card's spacing parts them on the row.
                if at > self.cut {
                    Divider::vertical().show(ui);
                }
                let look = *look;
                with_env(
                    ui,
                    |overrides| {
                        overrides.values.set(GroupLevel::Full);
                        overrides.values.set(ControlPlace::Ribbon);
                        overrides.values.set(look);
                    },
                    |ui| {
                        Row::new().gap(Gap::Tight).show(ui, |ui, _| add(ui));
                    },
                );
            }
            _ => {}
        }
        self
    }
}

/// The height every group's body stands: the tallest tab's controls (a two-line stacked label with its menu chevron)
/// at the ribbon's 22-point rows.
const BODY: f32 = 76.0;

/// The More group's key; its id lies beside the tab's groups'.
const MORE: &str = "deckcraft.ribbon.more";

/// The More group's width before it has been measured: the earlier ribbon's.
const MORE_W: f32 = 66.0;

/// What the fit knows of one tab's groups.
#[derive(Clone, Debug, Default)]
struct Learned {
    /// The tab's group keys in order, as the last pass added them.
    keys: Vec<u64>,
    /// Each measured group's right edge, from the first group's left edge.
    right: HashMap<u64, f32>,
    /// The More group's width, once measured.
    more: Option<f32>,
    /// The room the groups have, from the first group's left edge.
    room: Option<f32>,
}

fn switch_id() -> Id {
    Id::unique("deckcraft.ribbon.fold.on")
}

/// Whether the ribbon folds trailing groups into More. On in the app; off by default in unit tests, which were written
/// against the framework's own fit and reach every group's controls on the row, as the earlier ribbon's tests did.
pub(crate) fn enabled(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(switch_id())).unwrap_or(!cfg!(test))
}

/// Turns the fold on or off for `ctx` (tests).
#[cfg(test)]
pub(crate) fn set_enabled(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(switch_id(), on));
}

fn learned_id(tab: impl Hash) -> Id {
    Id::unique(("deckcraft.ribbon.fold", key_salt(&tab)))
}

/// How many of `learned`'s leading groups the row shows: all when they fit or any is unmeasured, else those that fit
/// before the More group.
fn cut(learned: &Learned) -> usize {
    let n = learned.keys.len();
    let Some(room) = learned.room else { return n };
    let rights: Option<Vec<f32>> = learned.keys.iter().map(|key| learned.right.get(key).copied()).collect();
    let Some(rights) = rights else { return n };
    if rights.last().is_none_or(|last| *last <= room) {
        return n;
    }
    let room = room - learned.more.unwrap_or(MORE_W);
    rights.iter().take_while(|right| **right <= room).count()
}

/// Shows the tab `tab` through `body` on the ribbon's `row`, folding the groups that do not fit into a More group.
pub(super) fn show_tab<T: Hash>(
    ctx: &egui::Context,
    row: &mut craft::menu::ribbon::RibbonRow<'_>,
    tab: &T,
    mut body: impl FnMut(&mut RibbonRow<'_, '_>),
) {
    let id = learned_id(tab);
    let mut learned: Learned = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let cut = if enabled(ctx) { cut(&learned) } else { usize::MAX };
    let mut fold = RibbonRow::new(Target::Ribbon(row), cut);
    body(&mut fold);
    let keys = std::mem::take(&mut fold.keys);
    if cut < keys.len() && enabled(ctx) {
        more(row, cut, &mut body);
    }
    if learned.keys != keys {
        learned.keys = keys;
        ctx.data_mut(|d| d.insert_temp(id, learned));
        ctx.request_repaint();
    }
}

/// The More group: one stacked button whose popover shows the groups from `cut` on at full size.
fn more(row: &mut craft::menu::ribbon::RibbonRow<'_>, cut: usize, body: &mut dyn FnMut(&mut RibbonRow<'_, '_>)) {
    let group = craft::menu::ribbon::RibbonGroup::new(MORE, Word::plain(tl!("More")), Icon::More.id().into());
    row.group(group, |ui| {
        let look = Env::of(ui).get::<RibbonLook>();
        let button = Button::new(Word::plain(tl!("More"))).icon(Icon::More.id()).arrangement(Arrangement::Stacked).show(ui);
        Popover::new(tl!("More tools"), Bind::kept()).overlay(|overlay| overlay.opened_by(&button.response, Trigger::Click)).show(ui, |ui, _| {
            Row::new().gap(Gap::Section).show(ui, |ui, _| body(&mut RibbonRow::new(Target::Overflow(ui, look), cut)));
        });
    });
}

/// Learns the shown groups' right edges and the room from this pass of the ribbon `base`, on tab `tab`.
///
/// `card` is the ribbon card's rect and `start` the room the row leaves before its first group.
pub(super) fn learn<T: Hash, K>(ctx: &egui::Context, base: Id, tab: &T, output: &RibbonOutput<K>, card: Rect, start: f32) {
    let Some(controls) = output.controls.as_deref() else { return };
    let id = learned_id(tab);
    let mut learned: Learned = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let rect = |key: u64| controls.elements.iter().find(|e| e.part.is_none() && e.id == base.with(("ribbon.group", key))).map(|e| e.rect);
    let Some(first) = learned.keys.first().and_then(|key| rect(*key)) else { return };
    let mut changed = false;
    let mut set = |slot: &mut Option<f32>, value: f32| {
        if slot.is_none_or(|was| (was - value).abs() > 0.5) {
            *slot = Some(value);
            changed = true;
        }
    };
    set(&mut learned.room, card.right() - start - first.left());
    if let Some(more) = rect(key_salt(&MORE)) {
        set(&mut learned.more, more.width());
    }
    for key in learned.keys.clone() {
        if let Some(group) = rect(key) {
            let mut slot = learned.right.get(&key).copied();
            set(&mut slot, group.right() - first.left());
            if let Some(right) = slot {
                learned.right.insert(key, right);
            }
        }
    }
    if changed {
        ctx.data_mut(|d| d.insert_temp(id, learned));
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::{Learned, cut};

    fn learned(rights: &[f32], room: f32) -> Learned {
        let keys: Vec<u64> = (0..rights.len() as u64).collect();
        Learned { right: keys.iter().copied().zip(rights.iter().copied()).collect(), keys, more: None, room: Some(room) }
    }

    /// Every group shows when they all fit, or while one has never been measured.
    #[test]
    fn all_groups_show_when_they_fit_or_are_unmeasured() {
        assert_eq!(cut(&learned(&[100.0, 200.0, 300.0], 300.0)), 3);
        let mut partly = learned(&[100.0, 200.0, 300.0], 150.0);
        partly.right.remove(&2);
        assert_eq!(cut(&partly), 3, "an unmeasured group shows so it can be measured");
        assert_eq!(cut(&Learned::default()), 0);
    }

    /// Whole groups from the start keep their place while they fit beside the More button; the rest fold.
    #[test]
    fn trailing_groups_fold_leaving_room_for_more() {
        let rights = [100.0, 200.0, 300.0, 400.0];
        assert_eq!(cut(&learned(&rights, 399.0)), 3, "the fourth group folds; More takes its room");
        assert_eq!(cut(&learned(&rights, 360.0)), 2);
        let mut measured = learned(&rights, 360.0);
        measured.more = Some(50.0);
        assert_eq!(cut(&measured), 3, "a measured More button takes its own width");
        assert_eq!(cut(&learned(&rights, 90.0)), 0);
    }
}

#[cfg(test)]
mod harness_tests {
    use deckcraft_engine::Session;
    use egui_kittest::kittest::Queryable;

    fn harness(width: f32) -> egui_kittest::Harness<'static, crate::SlideApp> {
        let mut h = crate::test_harness::harness_with(
            Session::with_new(),
            crate::Services::default(),
            egui_kittest::Harness::builder().with_size(egui::vec2(width, 800.0)),
            |_| {},
        );
        super::set_enabled(&h.ctx, true);
        h.run_steps(6);
        h
    }

    /// A wide window shows every Home group on the row; a narrow one folds the trailing groups into one More button,
    /// keeping the leading groups' labels (Cut, Copy).
    #[test]
    fn home_folds_trailing_groups_into_more_when_narrow() {
        let wide = harness(3000.0);
        assert!(wide.query_by_label("Selection Pane").is_some(), "every group shows at 3000 points");
        assert!(wide.query_by_role_and_label(egui::accesskit::Role::Button, "More").is_none(), "nothing to fold at 3000 points");
        let narrow = harness(1000.0);
        assert!(narrow.query_by_role_and_label(egui::accesskit::Role::Button, "More").is_some(), "Home folds at 1000 points");
        assert!(narrow.query_by_label("Selection Pane").is_none(), "Selection Pane is behind More");
        assert!(narrow.query_by_label("Cut").is_some() && narrow.query_by_label("Copy").is_some(), "the leading groups keep their labels");
    }
}
