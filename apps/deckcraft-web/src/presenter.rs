//! Presenter View in the browser. The tab the teacher works in becomes the presenter view (notes,
//! current and next slide, timer) and opens a second window to drag onto the projector. That
//! window is this same app: it asks for the deck, plays it, and owns playback; the tab only shows
//! its snapshots and sends it commands.

use std::cell::RefCell;
use std::rc::Rc;

use craft::i18n::Word;
use craft::ui::contract::{Politeness, Props as _, Show as _};
use craft::ui::notices::{Notice, NoticeLayout};
use craft::ui::primitives::{CachedTexture, Revision, TextureStore, TextureStoreOptions};
use craft::ui::runtime::env::WindowKey;
use craft::ui::shell::AppShell;
use craft::web_host::link::{LinkError, LinkLimits, LinkState, WindowLink};
use craft::web_host::popup::{PopupOpener, PopupPeer};
use deckcraft_ui_egui::presenter::{Command, Preview, Snapshot, SnapshotDelta, merge};
// PLAN: assumed pub const SHOW_SCOPE: craft::ui::runtime::commands::CommandScope in presenter_view (show-w7)
use deckcraft_ui_egui::presenter_view::{NextPic, PresenterModel, PreviewPic, SHOW_SCOPE, presenter_body};
use deckcraft_ui_egui::show::{Blank, GridSource};

const MAX_SNAPSHOT: usize = 16 * 1024 * 1024;
/// The biggest deck handed to the presentation window.
const MAX_DECK: usize = 512 * 1024 * 1024;
/// How long (milliseconds) the presentation window has to ask for the deck.
const PATIENCE: f64 = 30_000.0;

fn limits(max_in: usize, max_out: usize) -> LinkLimits {
    let mut limits = LinkLimits::default();
    limits.max_in = max_in;
    limits.max_out = max_out;
    limits.max_queued = 64;
    limits
}

/// The presentation window's end of the link, shared by the app (which sends snapshots and takes
/// commands through it) and the web shell (which waits on it for the deck).
#[derive(Clone)]
pub struct AudienceLink(Rc<RefCell<PopupPeer>>);

impl AudienceLink {
    /// Connect to the presenter tab that opened this window.
    pub fn connect(ctx: &egui::Context) -> Result<Self, String> {
        let wake = ctx.clone();
        let peer = PopupPeer::connect("deckcraft", limits(MAX_DECK, MAX_SNAPSHOT), move || wake.request_repaint())
            .ok_or_else(|| "The presenter tab is unavailable".to_owned())?;
        Ok(Self(Rc::new(RefCell::new(peer))))
    }

    /// The slide to start on and the deck (base64), once the presenter tab has sent them.
    pub fn deck(&self) -> Option<(usize, String)> {
        let payloads = self.0.borrow_mut().take();
        payloads.iter().find_map(|payload| {
            let value: serde_json::Value = serde_json::from_str(payload).ok()?;
            let from = usize::try_from(value.get("from")?.as_u64()?).ok()?;
            Some((from, value.get("deck")?.as_str()?.to_owned()))
        })
    }
}

impl WindowLink for AudienceLink {
    fn open(&mut self) -> Result<(), LinkError> {
        Ok(())
    }

    fn state(&self) -> LinkState {
        self.0.borrow().state()
    }

    fn post(&mut self, payload: &str) -> Result<(), LinkError> {
        self.0.borrow_mut().post(payload)
    }

    fn take(&mut self) -> Vec<String> {
        self.0.borrow_mut().take()
    }

    fn take_ready(&mut self) -> bool {
        self.0.borrow_mut().take_ready()
    }

    /// The show is over: so is this window.
    fn close(&mut self) {
        self.0.borrow_mut().close();
        if let Some(window) = web_sys::window() {
            let _ = window.close();
        }
    }
}

// Separate variants keep slide zero distinct from either large preview.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Picture {
    Current,
    Next,
    Slide(usize),
}

/// The presenter view in the teacher's tab, with its own show command scope and no playback state.
pub struct Presenter {
    link: PopupOpener,
    /// The deck, until the presentation window has asked for it.
    deck: String,
    asked: bool,
    opened_at: f64,
    snapshot: Option<Snapshot>,
    /// The number of the last delta received.
    seq: Option<u64>,
    textures: TextureStore<Picture>,
    current_revision: u64,
    next_revision: u64,
    slides_revision: u64,
}

impl Presenter {
    /// Open the presentation window and show `deck` there from slide `from`. Must run while the
    /// browser still counts the teacher's click, or the window is blocked.
    pub fn open(ctx: &egui::Context, from: usize, deck: &[u8]) -> Result<Self, String> {
        let wake = ctx.clone();
        let mut link = PopupOpener::new("deckcraft", "popup,width=1100,height=700", limits(MAX_SNAPSHOT, MAX_DECK), move || wake.request_repaint())
            .map_err(|_| "The presentation window is unavailable.".to_owned())?;
        link.open().map_err(|_| "The browser blocked the presentation window.".to_owned())?;
        // The slide to start on, and a `.deckcraft` file in base64.
        let deck = serde_json::json!({"from": from, "deck": deckcraft_engine::cmd::base64_encode(deck)}).to_string();
        Ok(Self {
            link,
            deck,
            asked: false,
            opened_at: js_sys::Date::now(),
            snapshot: None,
            seq: None,
            textures: TextureStore::in_context(ctx, "deckcraft.popup", TextureStoreOptions::frames()),
            current_revision: 0,
            next_revision: 0,
            slides_revision: 0,
        })
    }

    /// Hand over the deck when asked, and take what the presentation window sent. `Err` when the
    /// show is over: `Err(None)` normally, `Err(Some(why))` when something went wrong.
    pub fn tick(&mut self, ctx: &egui::Context) -> Result<(), Option<String>> {
        if self.link.take_ready() {
            if self.link.post(&self.deck).is_err() {
                self.link.close();
                return Err(Some("The presentation is too big for a second window.".to_owned()));
            }
            self.asked = true;
        }
        self.receive(ctx);
        if self.link.state() == LinkState::Closed {
            return Err(None);
        }
        if !self.asked && js_sys::Date::now() - self.opened_at > PATIENCE {
            self.link.close();
            return Err(Some("The presentation window did not open.".to_owned()));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
        Ok(())
    }

    /// The slide the show last reported.
    pub fn slide(&self) -> Option<usize> {
        self.snapshot.as_ref().map(|s| s.slide)
    }

    /// Whether the presentation window is sending its pictures.
    pub fn connected(&self) -> bool {
        self.snapshot.is_some()
    }

    /// Draw the presenter view over the whole page.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        AppShell::new(WindowKey::main()).page(true, SHOW_SCOPE, |_| None, |ui, cx, view: &mut Self| view.page(ui, cx)).show(ui, self);
    }

    fn receive(&mut self, ctx: &egui::Context) {
        // take drains only this pass's arrivals; a second pass sees no replay of earlier deltas.
        for payload in self.link.take() {
            let Some(delta) = SnapshotDelta::from_payload(&payload) else { continue };
            if self.seq.is_some_and(|seq| delta.seq != seq.wrapping_add(1)) {
                // A full inbox dropped a delta, which may have carried an image: ask for every image again.
                let _ = self.link.post(&Command::Resync.to_payload());
            }
            self.seq = Some(delta.seq);
            if delta.current_changed {
                self.current_revision = self.current_revision.wrapping_add(1);
                self.textures.forget(ctx, &Picture::Current);
            }
            if delta.next_changed {
                self.next_revision = self.next_revision.wrapping_add(1);
                self.textures.forget(ctx, &Picture::Next);
            }
            if delta.snapshot.slides.is_some() {
                self.slides_revision = self.slides_revision.wrapping_add(1);
                self.textures.retain(ctx, |key| !matches!(key, Picture::Slide(_)));
            }
            self.snapshot = Some(merge(self.snapshot.as_ref(), delta));
        }
    }

    fn picture(&self, ctx: &egui::Context, key: Picture, revision: u64, preview: Option<&Preview>) -> Option<CachedTexture> {
        let preview = preview?;
        let revision = Revision::new(revision);
        self.textures.state(ctx, &key, revision).shown().or_else(|| Some(self.textures.put(ctx, key, revision, preview.image()?)))
    }

    fn page(&mut self, ui: &mut egui::Ui, cx: &mut craft::ui::contract::BodyCx<'_>) {
        if self.snapshot.is_none() {
            Notice::new(craft::theme::variant::Tone::Info, Word::plain(""))
                .id_salt("audience-link-state")
                .title(Word::plain(deckcraft_ui_egui::tl!("Waiting for the presentation window…")))
                .layout(NoticeLayout::Centred)
                .announce(Politeness::Polite)
                .show(ui);
            return;
        }
        let Some(snapshot) = &self.snapshot else { return };
        let current = self.picture(ui.ctx(), Picture::Current, self.current_revision, snapshot.current.as_ref());
        let next = self.picture(ui.ctx(), Picture::Next, self.next_revision, snapshot.next.as_ref());
        // Slide(0), Slide(1), Slide(2) remain tiles 1, 2, 3; a malformed image must not shift later picks.
        let slides: Vec<_> = snapshot
            .slides
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
            .map(|(index, preview)| self.picture(ui.ctx(), Picture::Slide(index), self.slides_revision, Some(preview)))
            .collect::<Option<_>>()
            .unwrap_or_default();
        let model = PresenterModel {
            aspect: snapshot.aspect,
            slide: snapshot.slide,
            total: snapshot.total,
            ended: snapshot.ended,
            elapsed: snapshot.elapsed,
            paused: snapshot.paused,
            notes: &snapshot.notes,
            notes_px: snapshot.notes_px,
            blank: match snapshot.blank.as_deref() {
                Some("black") => Some(Blank::Black),
                Some("white") => Some(Blank::White),
                _ => None,
            },
            grid: snapshot.grid,
            zoom_armed: snapshot.zoom_armed,
            zoomed: snapshot.zoomed,
            zoom_frame: None,
            current: current.as_ref().map_or(PreviewPic::Pending, PreviewPic::Shown),
            next: if let Some(next) = &next {
                NextPic::Shown(next)
            } else if snapshot.slide.saturating_add(1) >= snapshot.total {
                NextPic::End
            } else {
                NextPic::Pending
            },
            slides: GridSource::Pictures(&slides),
        };
        let mut out = Vec::new();
        presenter_body(ui, cx, &model, &mut out);
        for command in out {
            let _ = self.link.post(&command.to_payload());
        }
    }
}
