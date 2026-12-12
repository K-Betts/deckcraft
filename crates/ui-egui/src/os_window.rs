//! The app id every DeckCraft OS window carries, so docks show the DeckCraft icon on them and
//! Wayland compositors' window rules can match them.

/// Matches the `.desktop` file and hicolor icon name, so Wayland docks pick up the icon.
pub const APP_ID: &str = "ai.storyteller.deckcraft";

/// Immutable startup identity. The desktop selects it before any UI service is created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchIdentity {
    Stable,
    NightlyV1,
}

static IDENTITY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn select_identity(identity: LaunchIdentity) -> Result<(), String> {
    let value = match identity {
        LaunchIdentity::Stable => 1,
        LaunchIdentity::NightlyV1 => 2,
    };
    IDENTITY
        .compare_exchange(0, value, std::sync::atomic::Ordering::AcqRel, std::sync::atomic::Ordering::Acquire)
        .map(|_| ())
        .map_err(|_| "the window launch identity was already selected".into())
}

pub fn identity() -> LaunchIdentity {
    if IDENTITY.load(std::sync::atomic::Ordering::Acquire) == 2 { LaunchIdentity::NightlyV1 } else { LaunchIdentity::Stable }
}

pub const fn id_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => APP_ID,
        LaunchIdentity::NightlyV1 => "ai.storyteller.deckcraft.nightly-v1",
    }
}

pub fn app_id() -> &'static str {
    id_for(identity())
}

pub const fn name_for(identity: LaunchIdentity) -> &'static str {
    match identity {
        LaunchIdentity::Stable => "DeckCraft",
        LaunchIdentity::NightlyV1 => "DeckCraft Nightly",
    }
}

pub const fn stable_services_for(identity: LaunchIdentity) -> bool {
    matches!(identity, LaunchIdentity::Stable)
}

pub fn stable_services_allowed() -> bool {
    stable_services_for(identity())
}

/// Replaces winit's default macOS app menu with one whose Quit (Cmd+Q) asks about unsaved
/// presentations first, as PowerPoint does (#60). winit's own Quit ends the process at once, so
/// edits were lost without a question; this Quit asks the main window to close instead, which runs
/// the same Save / Don't Save / Cancel prompt as the red close button. Call it once from the eframe
/// app creator (winit builds its menu before that). Does nothing on other platforms; on error
/// winit's menu stays and the error is returned for the log.
pub fn install_quit_menu(ctx: &egui::Context) -> Result<(), String> {
    craft::menu::mac::install_app_menu(ctx, name_for(identity())).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nightly_identity_is_distinct_and_never_enables_stable_services() {
        assert_ne!(id_for(LaunchIdentity::Stable), id_for(LaunchIdentity::NightlyV1));
        assert_ne!(name_for(LaunchIdentity::Stable), name_for(LaunchIdentity::NightlyV1));
        assert!(stable_services_for(LaunchIdentity::Stable));
        assert!(!stable_services_for(LaunchIdentity::NightlyV1));
    }
}
