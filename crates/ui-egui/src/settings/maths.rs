//! The maths tools' settings file (`maths-tools.json`), beside the other local settings.

use std::path::Path;

pub use crate::maths::maths_tools::MathsToolsSettings;

pub const MATHS_TOOLS_FILE: &str = "maths-tools.json";

pub(super) const MAX_BYTES: u64 = 4 << 20;

/// The JSON in `path`, when it is a regular file of a sane size that holds a `T`.
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        log::warn!("{}: not a settings file; using the defaults", path.display());
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).inspect_err(|e| log::warn!("{}: {e}; using the defaults", path.display())).ok()
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Load local maths-tool preferences, defaulting when the file is missing or unusable.
pub fn load_maths_tools(dir: &Path) -> MathsToolsSettings {
    read(&dir.join(MATHS_TOOLS_FILE)).unwrap_or_default()
}

/// Save maths-tool preferences outside the presentation, beside the other local settings.
pub fn save_maths_tools(dir: &Path, settings: &MathsToolsSettings) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        log::warn!("{}: {e}; maths tools settings not saved", dir.display());
        return;
    }
    let path = dir.join(MATHS_TOOLS_FILE);
    if let Err(e) = serde_json::to_vec_pretty(settings).map_err(std::io::Error::other).and_then(|b| write_atomic(&path, &b)) {
        log::warn!("{}: {e}; maths tools settings not saved", path.display());
    }
}

/// The teacher's trained handwriting (see [`crate::maths::ink_profile`]).
pub const HANDWRITING_FILE: &str = "handwriting.json";

/// The text of the stored handwriting profile: `Ok(None)` when there is none, and an error when
/// there is something there that cannot be read (which must then be left alone).
pub fn load_handwriting(dir: &Path) -> Result<Option<String>, String> {
    let path = dir.join(HANDWRITING_FILE);
    let failed = |e: std::io::Error| format!("{}: {e}", path.display());
    let meta = match std::fs::metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(failed(e)),
    };
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(format!("{}: not a handwriting profile", path.display()));
    }
    std::fs::read_to_string(&path).map(Some).map_err(failed)
}

/// Write the handwriting profile through a temporary file, or remove it (`None`).
pub fn save_handwriting(dir: &Path, text: Option<&str>) -> Result<(), String> {
    let path = dir.join(HANDWRITING_FILE);
    let result = match text {
        Some(text) => std::fs::create_dir_all(dir).and_then(|()| write_atomic(&path, text.as_bytes())),
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    };
    result.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("deckcraft-settings-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn maths_tools_settings_round_trip_in_the_local_config_file() {
        let d = dir("maths-tools");
        let settings = MathsToolsSettings {
            enabled: [crate::maths::maths_tools::MathsTool::Calculator, crate::maths::maths_tools::MathsTool::Ruler].into_iter().collect(),
        };
        save_maths_tools(&d, &settings);
        assert_eq!(load_maths_tools(&d), settings);
        assert!(d.join(MATHS_TOOLS_FILE).is_file());
        assert!(!d.join("presentation.pptx").exists());
    }

    #[test]
    fn the_handwriting_file_is_written_whole_read_back_and_removed() {
        let d = dir("handwriting");
        assert_eq!(load_handwriting(&d), Ok(None));
        let folder = d.join("new");
        save_handwriting(&folder, Some("{\"version\":1}")).unwrap();
        save_handwriting(&folder, Some("{\"version\":1,\"symbols\":{}}")).unwrap();
        assert_eq!(load_handwriting(&folder).unwrap().as_deref(), Some("{\"version\":1,\"symbols\":{}}"));
        assert!(!folder.join("handwriting.json.tmp").exists());
        save_handwriting(&folder, None).unwrap();
        save_handwriting(&folder, None).unwrap();
        assert_eq!(load_handwriting(&folder), Ok(None));
        // Something unreadable is an error, so that the app leaves it alone.
        std::fs::write(d.join(HANDWRITING_FILE), [0xFF, 0xFE, 0x00]).unwrap();
        assert!(load_handwriting(&d).is_err());
        std::fs::write(d.join(HANDWRITING_FILE), vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(load_handwriting(&d).is_err());
    }
}
