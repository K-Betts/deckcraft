//! A school's own material, built into a private web build so the web app matches the Mac app
//! without each teacher loading anything: the curriculum, own questions, subject packs, Teacher
//! Mode tools and lesson templates, and the Y11 revision hub's questions (their exam pictures served
//! beside the site).
//!
//! `packaging/web/deploy-private.sh` builds with `DECKCRAFT_WEB_SCHOOL` set to the Mac app's
//! settings folder (see `build.rs`). That material is usually the school's own and may use a
//! provider's or an exam board's wording, so such a build belongs on a private site
//! (`docs/web-hosting.md`), never on the public one, which is built without it.
//!
//! Published settings are taken when the browser has none, or when a new version is published;
//! what a teacher changed in the browser is kept until then (`deckcraft_ui_egui::maths::published`).

use deckcraft_engine::web_files;
use deckcraft_ui_egui::SlideApp;
use deckcraft_ui_egui::maths::published;

const SCHOOL: &str = include_str!(concat!(env!("OUT_DIR"), "/school.json"));
/// The lesson templates, `(file name, bytes)`.
const TEMPLATES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/school_templates.rs"));
/// Which published version this browser last took, by fingerprint.
const SEEN_KEY: &str = "deckcraft.builtInSchool";
/// Where the revision hub's exam pictures are on the site (put there by `deploy-private.sh`),
/// fetched one at a time as they are shown.
pub(crate) const EXAM_PICTURES: &str = "exam/derived/exam_crops";

/// Give `app` the published material it has not taken yet, and the templates.
pub fn apply(app: &mut SlideApp) {
    for (name, bytes) in TEMPLATES {
        web_files::provide(&format!("{}/{name}", deckcraft_engine::templates::WEB_DIR), bytes.to_vec());
    }
    if SCHOOL.trim().is_empty() {
        return;
    }
    let Ok(value) = serde_json::from_str::<serde_json::Value>(SCHOOL) else {
        log::error!("the published school material is damaged; it was not used");
        return;
    };
    // The revision hub's questions, when the site was published with them, as in the Mac app.
    let text = |k: &str| value.get(k).and_then(serde_json::Value::as_str);
    if text("hubBank").is_some() || text("hubExam").is_some() {
        if text("hubExam").is_some() {
            deckcraft_engine::web_files::fetch_on_demand(EXAM_PICTURES);
        }
        let hub = deckcraft_engine::hub_bank::from_parts(
            text("hubBank"),
            text("hubManifest"),
            text("hubExam"),
            deckcraft_engine::hub_bank::Pictures::Folder(EXAM_PICTURES.into()),
        );
        match hub {
            Ok(hub) => app.use_baked_hub(hub),
            Err(e) => log::error!("the published revision hub questions could not be used: {e}"),
        }
    }
    let id = published::fingerprint(SCHOOL);
    let store = crate::web::settings::storage();
    let seen = store.as_ref().and_then(|s| s.get_item(SEEN_KEY).ok().flatten());
    published::apply(app, &value, seen.as_deref() != Some(id.as_str()));
    if let Some(s) = store {
        let _ = s.set_item(SEEN_KEY, &id);
    }
}

/// Whether this build carries the school's material, i.e. is the private site (which also serves
/// the live question bank). The public build is made without it.
pub fn private() -> bool {
    !SCHOOL.trim().is_empty()
}

/// Key under which the live bank's last-applied questions are remembered in the browser.
const LIVE_KEY: &str = "deckcraft.liveBank";

/// Make this browser's questions match the school's live bank (`bank/api/live.json`).
pub fn apply_live(app: &mut SlideApp, live: &serde_json::Value) {
    let store = crate::web::settings::storage();
    let prev = store
        .as_ref()
        .and_then(|s| s.get_item(LIVE_KEY).ok().flatten())
        .and_then(|t| serde_json::from_str::<published::LiveState>(&t).ok())
        .unwrap_or_default();
    let state = published::apply_live(&mut app.ui.maths, live, &prev);
    if let (Some(s), Ok(text)) = (store, serde_json::to_string(&state)) {
        let _ = s.set_item(LIVE_KEY, &text);
    }
}
