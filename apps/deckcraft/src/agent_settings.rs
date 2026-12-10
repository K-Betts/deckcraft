//! The agent settings of Preferences › AI Integrations, in `agents.json` in the settings folder
//! (`app_dirs.rs`). The desktop app writes them when they change (`app.agents`, `main.rs`); `deckcraft-cli`
//! (which shares this file) reads them on every tool call of plain `mcp`, for the closed-app choice
//! and the agent folders.

use std::io::Read as _;
use std::path::Path;

use craft::automation::agents::AgentSettings;
use serde_json::Value;

/// The file in the settings folder: `{"controlPort", "readRoot", "writeRoot", "whenAppClosed",
/// "allowAgentControl"}`, the framework's `AgentSettings`.
pub const SETTINGS_FILE: &str = "agents.json";

/// The largest settings file read; the settings are a few short strings.
const MAX_SETTINGS_FILE: u64 = 64 * 1024;

/// The maths edition's own switch, *Preferences › AI Integrations › Let AI apps use DeckCraft*, in
/// the settings folder: `{"letAiApps": true}`. Kept apart from `agents.json` (upstream's file, which
/// the app rewrites whole) so neither side loses the other's keys. Off when missing or unreadable.
pub const SWITCH_FILE: &str = "ai-apps.json";

/// Whether the person switched on *Let AI apps use DeckCraft* (saved in `dir`). Off unless the
/// file says `true`: the app promises no agent access unless it is switched on.
pub fn read_switch(dir: &Path) -> bool {
    let Ok(file) = std::fs::File::open(dir.join(SWITCH_FILE)) else { return false };
    let mut text = String::new();
    if file.take(MAX_SETTINGS_FILE + 1).read_to_string(&mut text).is_err() || text.len() as u64 > MAX_SETTINGS_FILE {
        return false;
    }
    serde_json::from_str::<Value>(&text).ok().and_then(|v| v.get("letAiApps").and_then(Value::as_bool)).unwrap_or(false)
}

/// Saves the switch in `dir` (created when missing), replacing the file in one step, so a
/// `deckcraft-cli mcp` reading it at the same time sees the old or the new value, never half.
#[allow(dead_code)] // The CLI shares this file and only reads the switch.
pub fn write_switch(dir: &Path, on: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{SWITCH_FILE}.{}.tmp", std::process::id()));
    std::fs::write(&partial, serde_json::json!({ "letAiApps": on }).to_string())?;
    std::fs::rename(&partial, dir.join(SWITCH_FILE)).inspect_err(|_| {
        let _ = std::fs::remove_file(&partial);
    })
}

/// Whether agents may use the open DeckCraft window now, for the settings folder `dir`: with the
/// suite's `AI-MCP` flag the ArtCraft Launcher's switch decides (upstream's rule); without it (this
/// fork has no launcher) the switch in Preferences › AI Integrations ([`read_switch`]).
#[allow(dead_code)] // The app follows the switch it holds; the CLI reads it here on every call.
pub fn allowed_now(dir: &Path) -> bool {
    use craft::automation::agents::{agents_allowed, launcher_allows, mcp_flag};
    let flag = mcp_flag();
    agents_allowed(flag, flag && launcher_allows("deckcraft"), read_switch(dir))
}

/// The agent settings saved in `dir`; the defaults when nothing is saved or the file can't be read,
/// so neither the app nor the CLI fails over them. One bad value resets only itself.
pub fn read_settings(dir: &Path) -> AgentSettings {
    let Ok(file) = std::fs::File::open(dir.join(SETTINGS_FILE)) else { return AgentSettings::default() };
    let mut text = String::new();
    if file.take(MAX_SETTINGS_FILE + 1).read_to_string(&mut text).is_err() || text.len() as u64 > MAX_SETTINGS_FILE {
        return AgentSettings::default();
    }
    let Ok(Value::Object(saved)) = serde_json::from_str::<Value>(&text) else { return AgentSettings::default() };
    let mut settings = AgentSettings::default();
    for (key, value) in saved {
        let Ok(Value::Object(mut one)) = serde_json::to_value(&settings) else { continue };
        if one.contains_key(&key) {
            one.insert(key, value);
            if let Ok(next) = serde_json::from_value(Value::Object(one)) {
                settings = next;
            }
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use craft::automation::agents::WhenAppClosed;

    // Settings saved by the app read back in the CLI, and a damaged file or value never fails it.
    #[test]
    fn saved_settings_read_back_and_bad_values_reset_alone() {
        let dir = std::env::temp_dir().join(format!("dc-agent-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read_settings(&dir), AgentSettings::default());
        let mut settings = AgentSettings::default();
        settings.read_root = "/in".into();
        settings.when_app_closed = WhenAppClosed::Headless;
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(SETTINGS_FILE), serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(read_settings(&dir), settings);
        std::fs::write(dir.join(SETTINGS_FILE), "not json").unwrap();
        assert_eq!(read_settings(&dir), AgentSettings::default());
        std::fs::write(dir.join(SETTINGS_FILE), r#"{"whenAppClosed": "error", "readRoot": 5, "unknown": true}"#).unwrap();
        let read = read_settings(&dir);
        assert_eq!(read.when_app_closed, WhenAppClosed::Error);
        assert_eq!(read.read_root, "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    // The maths edition's switch is off until saved on, reads back, and a damaged file is off.
    #[test]
    fn the_ai_apps_switch_is_off_until_saved_on() {
        let dir = std::env::temp_dir().join(format!("dc-ai-switch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!read_switch(&dir), "off when nothing is saved");
        write_switch(&dir, true).unwrap();
        assert!(read_switch(&dir));
        write_switch(&dir, false).unwrap();
        assert!(!read_switch(&dir));
        std::fs::write(dir.join(SWITCH_FILE), r#"{"letAiApps": "yes"}"#).unwrap();
        assert!(!read_switch(&dir), "only `true` switches it on");
        std::fs::write(dir.join(SWITCH_FILE), "{").unwrap();
        assert!(!read_switch(&dir));
        // Upstream's file is untouched by the switch.
        assert!(!dir.join(SETTINGS_FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
