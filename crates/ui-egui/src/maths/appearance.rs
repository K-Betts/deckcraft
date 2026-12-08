//! Appearance: follow the computer's light or dark setting, or choose one.

use crate::theme::Brightness;

/// `"system"`, `"light"` or `"dark"`: how the appearance is being chosen.
pub fn appearance_mode(follow_system: bool, b: Brightness) -> &'static str {
    match (follow_system, b) {
        (true, _) => "system",
        (false, Brightness::Dark) => "dark",
        (false, Brightness::Light) => "light",
    }
}
