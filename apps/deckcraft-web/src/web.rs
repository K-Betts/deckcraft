//! The browser shell: platform services, the embedding page, and the eframe web runner.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use craft::automation::control::ControlChannel;
use craft::host::target::ShellInfo;
use craft::host::{AppInfo, Host, Wake};
use craft::platform::browser_files::BrowserFiles;
use craft::platform::open::{DroppedFile, FileIntake, IntakeSender};
use craft::settings::Location;
use craft::ui::runtime::InstallSpec;
use craft::ui::runtime::env::SystemReader;
use craft::ui::shell::embed;
use craft::web_host::link::{WindowLink, role_token};
use craft::window::policy::Frame;
use craft::window::system::SystemWindows;
use deckcraft_ui_egui::{Platform, SlideApp};
use wasm_bindgen::JsCast as _;

pub(crate) mod settings;

const CANVAS_ID: &str = "deckcraft_canvas";
const LOADING_ID: &str = "deckcraft_loading";

/// Start the browser shell: install logging, locate the canvas, launch the eframe runner,
/// build the sample or blank deck, and replace the loading element when launch finishes.
pub fn start() {
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    craft::font_catalog::app::start(craft::font_catalog::app::AppFonts { store_poll: None, ..Default::default() });
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
            log::error!("missing <canvas id=\"{CANVAS_ID}\">");
            return;
        };
        // Host modes (`craft-web-host`): `?host=parent`, a same-origin page framing DeckCraft,
        // opens presentations in it and stores what it saves (`host`); `data-host="page"` on the
        // canvas opts a page in that runs DeckCraft in its own document. The presenter popup is
        // never the framed page.
        let hash = web_sys::window().and_then(|window| window.location().hash().ok()).unwrap_or_default();
        let hosted = role_token(&hash).is_none();
        let bridge = if hosted { crate::host::Bridge::detect(&canvas) } else { None };
        if hosted && bridge.is_none() && query_param("host").as_deref() == Some("parent") {
            log::warn!("?host=parent needs a framing page on the same origin; saves download instead");
        }
        let app_bridge = bridge.clone();
        let mut options = eframe::WebOptions::default();
        if query_has("webgl")
            && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
        {
            create.instance_descriptor.backends = eframe::wgpu::Backends::GL;
        }
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    if let Some(rs) = &cc.wgpu_render_state {
                        log::info!("deckcraft-web {}: wgpu backend {:?}", env!("CARGO_PKG_VERSION"), rs.adapter.get_info().backend);
                    }
                    let shell_info = ShellInfo::default();
                    let repaint = cc.egui_ctx.clone();
                    let install = InstallSpec::new(shell_info, Arc::new(SystemWindows))
                        .system(SystemReader::start(move || repaint.request_repaint()))
                        .app_id(deckcraft_ui_egui::os_window::app_id());
                    // A window the presenter view opened, to show the presentation (`presenter`).
                    let audience = match role_token(&hash) {
                        Some(_) => Some(crate::presenter::AudienceLink::connect(&cc.egui_ctx).map_err(std::io::Error::other)?),
                        None => None,
                    };
                    let wake = cc.egui_ctx.clone();
                    let files = BrowserFiles::new(move || wake.request_repaint());
                    let files = if app_bridge.is_some() { files.page_saves(craft::web_host::files::page_save) } else { files };
                    let host = Host::builder(AppInfo { id: "deckcraft", name: "DeckCraft", version: env!("CARGO_PKG_VERSION") })
                        .files(Arc::new(files))
                        .i18n(deckcraft_ui_egui::i18n::host_i18n())
                        .build();
                    let wake = cc.egui_ctx.clone();
                    let (intake, drops) = FileIntake::new(Wake::new(move || wake.request_repaint()));
                    let platform = Platform {
                        install,
                        host,
                        settings: Location::Memory,
                        intake: Some(intake),
                        audio_out: None,
                        control: Some(ControlChannel::new(crate::api::install(cc.egui_ctx.clone()))),
                        frame: Frame::Native,
                        at_exit: None,
                    };
                    if let Some(bridge) = &app_bridge {
                        bridge.listen(cc.egui_ctx.clone());
                    }
                    let mut app = SlideApp::new(&cc.egui_ctx, platform).map_err(|error| std::io::Error::other(error.to_string()))?;
                    app.services.presenter = audience.clone().map(|link| Box::new(link) as Box<dyn WindowLink>);
                    app.services.maths.keep_handwriting = Some(Box::new(settings::keep_handwriting));
                    let mut saved = settings::Settings::load(&mut app);
                    crate::school::apply(&mut app);
                    if audience.is_none() {
                        saved.save_now(&app);
                    }
                    let exam_ready = Rc::new(Cell::new(false));
                    if crate::school::exam_library() {
                        load_exam_library(exam_ready.clone(), cc.egui_ctx.clone());
                    }
                    let live_bank = Rc::new(RefCell::new(None));
                    if crate::school::private() {
                        load_live_bank(live_bank.clone(), cc.egui_ctx.clone());
                    }
                    // A teacher opens the app to make or open a deck, so it starts on the Home
                    // screen with an empty presentation behind it; `?sample` loads the demo deck.
                    // In host mode the parent sends the presentation to edit; no sample meanwhile.
                    if app_bridge.is_some() {
                        if let Err(e) = app.start_for_host() {
                            log::error!("new presentation: {e}");
                        }
                    } else if query_has("sample") {
                        if let Err(e) = deckcraft_engine::sample::open_sample(&mut app.session) {
                            log::error!("sample deck: {e}");
                        }
                    } else if let Err(e) = app.run("file.new", serde_json::json!({})) {
                        log::error!("new presentation: {e}");
                    } else if audience.is_none() && !query_has("show") {
                        let _ = app.run("app.home", serde_json::json!({"on": true}));
                    }
                    if query_has("show") {
                        app.start_show(0, false);
                    }
                    // Start-up check of the presenter tab and its presentation window.
                    if query_has("presenttest") && audience.is_none() {
                        app.ui.presenter_view = true;
                        app.start_show(0, false);
                    }
                    let smoke = query_has("smoke").then(crate::smoke::Smoke::default);
                    if app_bridge.is_some()
                        && let Some(author) = query_param("author")
                    {
                        crate::host::Bridge::set_author(&mut app, &author);
                    }
                    Ok(Box::new(WebShell {
                        app,
                        bridge: app_bridge,
                        drops,
                        saved,
                        exam_ready,
                        live_bank,
                        audience,
                        remote: None,
                        connected_logged: false,
                        smoke,
                    }))
                }),
            )
            .await;
        // Ready only once the runner is up: starting can still fail after the app is made.
        if let Some(bridge) = &bridge {
            match &result {
                Ok(()) => bridge.post_ready(),
                Err(e) => bridge.post_failed(&format!("{e:?}")),
            }
        }
        if let Some(el) = document.get_element_by_id(LOADING_ID) {
            match result {
                Ok(()) => el.remove(),
                Err(e) => {
                    el.set_text_content(None);
                    for text in [format!("DeckCraft failed to start: {e:?}"), "A browser with WebGPU or WebGL2 is required.".to_owned()] {
                        match document.create_element("p") {
                            Ok(paragraph) => {
                                paragraph.set_text_content(Some(&text));
                                if let Err(error) = el.append_child(&paragraph) {
                                    log::error!("couldn't display startup failure: {error:?}");
                                }
                            }
                            Err(error) => log::error!("couldn't display startup failure: {error:?}"),
                        }
                    }
                }
            }
        }
    });
}

fn query() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

fn query_param(key: &str) -> Option<String> {
    web_sys::UrlSearchParams::new_with_str(&query()).ok()?.get(key)
}

/// Whether the URL has the flag `key` (`?show`, `&blank=1`). A whole parameter, never a substring:
/// `?author=` is free text.
fn query_has(key: &str) -> bool {
    web_sys::UrlSearchParams::new_with_str(&query()).is_ok_and(|q| q.has(key))
}

/// Opens the embedding page's files before app logic and reports dirtiness afterwards.
struct WebShell {
    app: SlideApp,
    /// The parent page that keeps the files (`?host=parent`).
    bridge: Option<crate::host::Bridge>,
    /// Feeds the files dropped on the canvas into the app's intake once the browser has read them.
    drops: IntakeSender,
    /// Saved to local storage as they change.
    saved: settings::Settings,
    /// The published exam question library has arrived: point the Question Library at it.
    exam_ready: Rc<Cell<bool>>,
    /// The live school question bank has arrived (`load_live_bank`): apply it.
    live_bank: Rc<RefCell<Option<serde_json::Value>>>,
    /// This window only shows the presentation: the presenter tab that opened it sends the deck.
    audience: Option<crate::presenter::AudienceLink>,
    /// This tab is the presenter view while the presentation plays in the window it opened.
    remote: Option<crate::presenter::Presenter>,
    /// "Presenter view connected" has been logged for this show (the start-up check looks for it).
    connected_logged: bool,
    /// `?smoke`: the start-up check a headless browser runs (`smoke`).
    smoke: Option<crate::smoke::Smoke>,
}

impl eframe::App for WebShell {
    /// Delegate one eframe logic pass to the wrapped application, opening the files the parent
    /// page sent first and telling it about unsaved changes after.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.exam_ready.take() {
            self.app.ui.maths.exam_library_dir = crate::school::EXAM_DIR.to_string();
        }
        if let Some(live) = self.live_bank.borrow_mut().take() {
            crate::school::apply_live(&mut self.app, &live);
        }
        if let Some(bridge) = &self.bridge {
            bridge.open_files(&mut self.app);
        }
        self.windowed(ctx);
        fetch_wanted(ctx);
        if let Some(s) = self.smoke.as_mut() {
            s.tick(&mut self.app, ctx);
        }
        if self.remote.is_none() {
            self.app.logic(ctx);
        } else {
            // The editor sleeps behind the presenter view, so its shortcuts cannot change the deck.
            embed::logic(ctx, || self.app.close_decision());
        }
        if let Some(bridge) = &self.bridge {
            bridge.report_dirty(&self.app);
        }
        if self.audience.is_none() {
            self.saved.save(&self.app, ctx);
        }
    }

    /// Delegate only this pass's input to the app's framework hooks. Browsers read dropped files
    /// only asynchronously: this pass's drops are taken here and reach the app's intake, in drop
    /// order, once read. A file that cannot be read arrives without bytes, which the app reports.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let dropped = std::mem::take(&mut raw.dropped_files);
        if !dropped.is_empty() {
            let drops = self.drops.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let mut files = Vec::with_capacity(dropped.len());
                for file in dropped {
                    let name = file.path().file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let bytes = match file.bytes_async().await {
                        Ok(bytes) => Some(bytes.into()),
                        Err(error) => {
                            log::error!("couldn't read dropped file {name}: {error}");
                            None
                        }
                    };
                    files.push(DroppedFile { path: None, name, bytes });
                }
                drops.dropped(files);
            });
        }
        self.app.raw_input_hook(ctx, raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        match self.remote.as_mut() {
            Some(presenter) => presenter.show(ui),
            None => self.app.ui(ui),
        }
    }
}

impl WebShell {
    /// Presenter View on: the tab the teacher is working in becomes the presenter view and the
    /// presentation plays in a second window to drag onto the projector. If the browser blocks
    /// the window, the show plays in this tab as it does without Presenter View.
    fn windowed(&mut self, ctx: &egui::Context) {
        if let Some(link) = &self.audience {
            if self.app.show.is_none()
                && let Some((from, data)) = link.deck()
            {
                match self.app.run("file.openBytes", serde_json::json!({"name": "show.deckcraft", "data": data})) {
                    Ok(_) => {
                        self.app.start_show_in_window(from);
                        log::info!("presentation window: show started at slide {}", from + 1);
                    }
                    Err(e) => log::error!("presentation window: the deck could not be opened: {e}"),
                }
            }
            return;
        }
        if self.remote.is_none()
            && let Some((from, bytes)) = self.app.take_show_for_window()
        {
            log::info!("presenter view: opening the presentation window");
            match crate::presenter::Presenter::open(ctx, from, &bytes) {
                Ok(presenter) => self.remote = Some(presenter),
                Err(e) => {
                    log::warn!("presenter view: the presentation window could not be opened: {e}");
                    self.app.ui.presenter_view = false;
                    self.app.start_show(from, false);
                    self.app.set_status(format!("{e} The show plays in this tab; allow popups, then turn Presenter View on again."));
                }
            }
        }
        let Some(presenter) = self.remote.as_mut() else {
            self.connected_logged = false;
            return;
        };
        let over = presenter.tick(ctx);
        if presenter.connected() && !self.connected_logged {
            self.connected_logged = true;
            log::info!("presenter view: connected to the presentation window");
        }
        // The window never answered, or the show is over: back to the editor.
        if let Err(why) = over {
            let slide = presenter.slide();
            self.remote = None;
            if let Some(why) = why {
                self.app.set_status(why);
            }
            if let Some(slide) = slide {
                let _ = self.app.run("slide.go", serde_json::json!({"index": slide}));
            }
            ctx.request_repaint();
        }
    }
}

/// The exam question library beside a private site: its questions now, each picture when it is
/// first shown (they are too many to download at once). Only counts are logged, never contents.
fn load_exam_library(ready: Rc<Cell<bool>>, ctx: egui::Context) {
    use deckcraft_engine::web_files;
    wasm_bindgen_futures::spawn_local(async move {
        let dir = crate::school::EXAM_DIR;
        let items = format!("{dir}/items/exam/library.json");
        let crops = format!("{dir}/derived/exam_crops");
        let names =
            fetch_bytes(&format!("{dir}/crops.json")).await.and_then(|b| serde_json::from_slice::<Vec<String>>(&b).map_err(|e| e.to_string()));
        match (fetch_bytes(&items).await, names) {
            (Ok(bytes), Ok(names)) => {
                log::info!("exam question library: {} pictures", names.len());
                web_files::provide(&items, bytes);
                web_files::list(&crops, names);
                web_files::fetch_on_demand(&crops);
                ready.set(true);
                ctx.request_repaint();
            }
            (Err(e), _) | (_, Err(e)) => log::error!("the exam question library could not be loaded: {e}"),
        }
    });
}

/// The school's live question bank (`bank/api/live.json` on a private site, edited by the staff
/// question-bank page). Absent on the public site, which is fine: nothing is logged as an error.
fn load_live_bank(slot: Rc<RefCell<Option<serde_json::Value>>>, ctx: egui::Context) {
    wasm_bindgen_futures::spawn_local(async move {
        match fetch_bytes("bank/api/live.json").await.and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).map_err(|e| e.to_string())) {
            Ok(v) => {
                *slot.borrow_mut() = Some(v);
                ctx.request_repaint();
            }
            Err(e) => log::info!("no live school question bank: {e}"),
        }
    });
}

/// Fetch the files something asked the browser's file store for (`deckcraft_engine::web_files`).
fn fetch_wanted(ctx: &egui::Context) {
    use deckcraft_engine::web_files;
    for path in web_files::take_wanted() {
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            match fetch_bytes(&path).await {
                Ok(bytes) => web_files::provide(&path, bytes),
                Err(e) => {
                    log::warn!("{e}");
                    web_files::failed(&path);
                }
            }
            ctx.request_repaint();
        });
    }
}

/// The bytes at `url`, relative to the page (so a private site's password goes with the request).
async fn fetch_bytes(url: &str) -> Result<Vec<u8>, String> {
    use wasm_bindgen_futures::JsFuture;
    let js = |e: wasm_bindgen::JsValue| format!("{url}: {e:?}");
    let window = web_sys::window().ok_or("no window")?;
    let resp: web_sys::Response =
        JsFuture::from(window.fetch_with_str(url)).await.map_err(js)?.dyn_into().map_err(|_| format!("{url}: not a response"))?;
    if !resp.ok() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    let buf = JsFuture::from(resp.array_buffer().map_err(js)?).await.map_err(js)?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

#[cfg(test)]
mod wasm_smoke_tests {
    use deckcraft_engine::Session;

    wasm_bindgen_test::wasm_bindgen_test_configure!(run_in_browser);

    // Run with wasm-bindgen-test-runner in a real browser. wasm panic=abort means a panic here
    // would stop the test process; the hostile requests below must return Results instead.
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn malformed_commands_return_errors_and_the_session_remains_usable() {
        let mut session = Session::new();

        assert!(session.execute("file.new", &serde_json::json!({})).is_ok(), "a presentation must be active before shape commands");

        let bad_font = session.execute("font.add", &serde_json::json!({"data": "AAAA"}));
        assert!(bad_font.is_err(), "invalid font data must return an error");

        let bad_geometry = session.execute("shape.insert", &serde_json::json!({"preset": "not-a-shape"}));
        assert!(bad_geometry.is_err(), "unknown geometry must return an error");

        let valid = session.execute("shape.insert", &serde_json::json!({"preset": "rect", "rect": [0, 0, 10, 10]}));
        assert!(valid.is_ok(), "a valid command must still work after malformed requests");
    }
}
