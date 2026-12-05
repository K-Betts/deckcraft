//! The maths edition's part of the desktop host: Google Drive, in-app updates, the folder picker
//! and the maths tools' settings file. `main.rs` reaches it through one call each.

mod drive;
mod update;

use std::path::Path;

use deckcraft_ui_egui::SlideApp;
use deckcraft_ui_egui::maths::app::MathsServices;

/// The maths edition's host services.
pub fn services() -> MathsServices {
    MathsServices {
        pick_folder: Some(Box::new(|_: &str| rfd::FileDialog::new().pick_folder().map(|p| p.to_string_lossy().to_string()))),
        // Constructing the backend reads no keychain and opens no connection; that waits for
        // Preferences ▸ Use Google Drive and the Sign in button.
        updates: crate::app_dirs::config_dir()
            .map(|d| Box::new(update::backend(d.join("updates"))) as Box<dyn deckcraft_ui_egui::maths::update_ui::UpdateBackend>),
        drive: crate::app_dirs::config_dir()
            .map(|d| Box::new(drive::backend(d.join("drive-cache"))) as Box<dyn deckcraft_ui_egui::maths::drive_ui::DriveBackend>),
        // `DECKCRAFT_NO_PREFS` runs touch nothing in the settings folder.
        keep_handwriting: crate::app_dirs::config_dir().filter(|_| std::env::var_os("DECKCRAFT_NO_PREFS").is_none()).map(|d| {
            Box::new(move |text: Option<&str>| deckcraft_ui_egui::settings::save_handwriting(&d, text))
                as deckcraft_ui_egui::maths::handwriting::KeepFn
        }),
    }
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

/// Write the maths tools' settings to the settings folder `dir`.
pub fn save_prefs(app: &SlideApp, dir: &Path) {
    deckcraft_ui_egui::settings::save_maths_tools(dir, &app.maths.tools);
    // Saved after every change; this is a last try if that failed.
    if app.maths.handwriting.is_unsaved()
        && let Err(e) = deckcraft_ui_egui::settings::save_handwriting(dir, app.maths.handwriting.stored_text().as_deref())
    {
        log::warn!("{e}; handwriting not saved");
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use deckcraft_engine::Session;
    use deckcraft_ui_egui::Services;
    use deckcraft_ui_egui::maths::ink_profile::Guide;

    use super::*;

    #[test]
    fn the_handwriting_profile_survives_a_restart_and_unreadable_files_are_kept() {
        let dir = std::env::temp_dir().join(format!("deckcraft-host-handwriting-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = || SlideApp::new(Session::new(), Services::default());
        let mut first = app();
        let stroke = vec![egui::pos2(0.0, -10.0), egui::pos2(0.0, 0.0)];
        assert!(first.maths.handwriting.add_sample('1', &[stroke], Guide { baseline: 0.0, cap_height: 10.0 }));
        save_prefs(&first, &dir);
        let mut second = app();
        load_prefs(&mut second, &dir);
        assert_eq!(second.maths.handwriting.profile(), first.maths.handwriting.profile());
        let file = dir.join(deckcraft_ui_egui::settings::HANDWRITING_FILE);
        std::fs::write(&file, "from a newer version").unwrap();
        let mut third = app();
        load_prefs(&mut third, &dir);
        assert!(third.maths.handwriting.is_locked());
        save_prefs(&third, &dir);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "from a newer version");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
