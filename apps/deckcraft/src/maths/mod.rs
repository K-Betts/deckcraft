//! The maths edition's part of the desktop host: Google Drive, in-app updates, Ask AI
//! and the maths tools' settings file. `main.rs` reaches it through one call each.

mod ask_ai;
mod drive;
mod hub;
mod update;

use std::path::{Path, PathBuf};

use deckcraft_ui_egui::SlideApp;
use deckcraft_ui_egui::maths::app::MathsServices;

/// The maths edition's host services.
pub fn services() -> MathsServices {
    MathsServices {
        // Constructing the backend reads no keychain and opens no connection; that waits for
        // Preferences ▸ Use Google Drive and the Sign in button.
        updates: crate::app_dirs::config_dir()
            .map(|d| Box::new(update::backend(d.join("updates"))) as Box<dyn deckcraft_ui_egui::maths::update_ui::UpdateBackend>),
        // Off until the teacher switches it on in the Ask AI pane; nothing is read or sent before.
        ask_ai: Some(Box::new(ask_ai::backend()) as Box<dyn deckcraft_ui_egui::maths::ask_ai::AskAiBackend>),
        drive: crate::app_dirs::config_dir()
            .map(|d| Box::new(drive::backend(d.join("drive-cache"))) as Box<dyn deckcraft_ui_egui::maths::drive_ui::DriveBackend>),
        ..keepers(crate::app_dirs::config_dir().filter(|_| std::env::var_os("DECKCRAFT_NO_PREFS").is_none()))
    }
}

/// What writes the maths tools' settings and the handwriting profile into `dir` (`None`: nothing).
fn keepers(dir: Option<PathBuf>) -> MathsServices {
    MathsServices {
        keep_tools: dir.clone().map(|d| Box::new(move |tools: &_| deckcraft_ui_egui::settings::save_maths_tools(&d, tools)) as Box<dyn FnMut(&_)>),
        keep_handwriting: dir.map(|d| {
            Box::new(move |text: Option<&str>| deckcraft_ui_egui::settings::save_handwriting(&d, text))
                as deckcraft_ui_egui::maths::handwriting::KeepFn
        }),
        ..MathsServices::default()
    }
}

/// The Y11 revision hub's questions, when this build has them baked in (see `hub.rs`).
pub fn install_hub(app: &mut SlideApp) {
    hub::install(app);
}

/// Read the maths tools' settings from the settings folder `dir`.
pub fn load_prefs(app: &mut SlideApp, dir: &Path) {
    app.maths.tools = deckcraft_ui_egui::settings::load_maths_tools(dir);
    match deckcraft_ui_egui::settings::load_handwriting(dir) {
        Ok(Some(text)) => app.maths.handwriting.load(&text),
        Ok(None) => {}
        Err(e) => {
            log::warn!("{e}; the handwriting profile is left alone");
            app.maths.handwriting.lock();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use std::sync::Arc;

    use craft::host::Wake;
    use craft::settings::Location;
    use craft::ui::runtime::InstallSpec;
    use craft::window::system::NoWindows;
    use deckcraft_ui_egui::maths::ink_profile::Guide;

    use super::*;

    #[test]
    fn the_handwriting_profile_survives_a_restart_and_unreadable_files_are_kept() {
        let dir = std::env::temp_dir().join(format!("deckcraft-host-handwriting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = || {
            let ctx = egui::Context::default();
            let (platform, _panels) =
                crate::desktop_platform(InstallSpec::new(Default::default(), Arc::new(NoWindows)), Location::Memory, Wake::new(|| {}), None);
            SlideApp::new(&ctx, platform).unwrap()
        };
        let mut first = app();
        first.services.maths = keepers(Some(dir.clone()));
        let stroke = vec![egui::pos2(0.0, -10.0), egui::pos2(0.0, 0.0)];
        assert!(first.maths.handwriting.add_sample('1', &[stroke], Guide { baseline: 0.0, cap_height: 10.0 }));
        first.leave();
        let mut second = app();
        load_prefs(&mut second, &dir);
        assert_eq!(second.maths.handwriting.profile(), first.maths.handwriting.profile());
        assert!(dir.join(deckcraft_ui_egui::settings::MATHS_TOOLS_FILE).is_file(), "leaving saves the tool settings");
        let file = dir.join(deckcraft_ui_egui::settings::HANDWRITING_FILE);
        std::fs::write(&file, "from a newer version").unwrap();
        let mut third = app();
        load_prefs(&mut third, &dir);
        assert!(third.maths.handwriting.is_locked());
        third.services.maths = keepers(Some(dir.clone()));
        third.leave();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "from a newer version");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
