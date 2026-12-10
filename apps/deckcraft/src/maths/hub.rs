//! The Y11 revision hub's questions, when this build has them baked in (`DECKCRAFT_HUB_BANK`, see
//! `build_hub.rs`): its practice questions, its exam questions and their pictures, all inside the
//! app. A build without them (every public one) has the built-in practice questions and no exam
//! questions.

use deckcraft_engine::hub_bank::{self, Pictures};
use deckcraft_ui_egui::SlideApp;

#[allow(clippy::all)]
mod baked {
    include!(concat!(env!("OUT_DIR"), "/hub_baked.rs"));

    /// The picture called `name`, from the pictures packed into the app.
    pub fn picture(name: &str) -> Option<&'static [u8]> {
        let at = INDEX.binary_search_by(|(n, _, _)| (*n).cmp(name)).ok()?;
        let (_, start, len) = INDEX.get(at)?;
        BLOB.get(*start..start.checked_add(*len)?)
    }
}

/// Whether this build has the hub's questions in it.
pub fn present() -> bool {
    baked::QUESTIONS.is_some() || baked::EXAM.is_some()
}

/// Give `app` the baked questions, when there are some. A damaged bake is logged, never fatal: the
/// app then runs as a public build does.
pub fn install(app: &mut SlideApp) {
    if !present() {
        return;
    }
    match hub_bank::from_parts(baked::QUESTIONS, baked::MANIFEST, baked::EXAM, Pictures::Baked(baked::picture)) {
        Ok(mut hub) => {
            hub.baked = true;
            log::info!("revision hub questions built in: {} practice, {} exam", hub.from_hub, hub.exam.len());
            app.use_baked_hub(hub);
        }
        Err(e) => log::error!("the built-in revision hub questions could not be used: {e}"),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_picture_is_none_not_a_crash() {
        assert!(super::baked::picture("no-such-picture.png").is_none());
        assert!(super::baked::picture("").is_none());
    }

    /// Only does something in a build with `DECKCRAFT_HUB_BANK` set (try it with a made-up folder).
    #[test]
    fn a_baked_bank_reads_back_with_a_picture_for_every_exam_question() {
        if !super::present() {
            return;
        }
        let hub = super::hub_bank::from_parts(
            super::baked::QUESTIONS,
            super::baked::MANIFEST,
            super::baked::EXAM,
            super::Pictures::Baked(super::baked::picture),
        )
        .map_err(|e| e.to_string());
        assert!(hub.is_ok(), "{hub:?}");
        let Ok(hub) = hub else { return };
        assert!(hub.from_hub + hub.exam.len() > 0);
        assert!(hub.exam.iter().all(|i| hub.pictures.get(&i.crop_name()).is_ok_and(|b| b.starts_with(b"\x89PNG"))));
    }
}
