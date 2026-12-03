//! User settings, stored as JSON in the app config dir. Contains no secrets and
//! no data about other players.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+L";
pub const DEFAULT_BUNDLE_PATH: &str = r"\\10.11.4.1\SmartLoLData\bundles\";
pub const DEFAULT_PROFILE_PATH: &str = r"\\10.11.4.1\SmartLoLData\profiles\";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Accelerator string understood by tauri-plugin-global-shortcut.
    pub hotkey: String,
    /// Name of the monitor the window was last sent to (informational; the
    /// window-state plugin restores the exact position).
    pub monitor: Option<String>,
    pub bundle_path: String,
    /// Folder holding `profile.sqlite` (owner + duo comfort/mastery).
    pub profile_path: String,
    /// Patch whose alert banner was dismissed (shown once per patch).
    pub dismissed_alert_patch: Option<String>,
    /// How much each part of the pick score counts.
    pub draft_weights: crate::draft::DraftWeights,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.into(),
            monitor: None,
            bundle_path: DEFAULT_BUNDLE_PATH.into(),
            profile_path: DEFAULT_PROFILE_PATH.into(),
            dismissed_alert_patch: None,
            draft_weights: Default::default(),
        }
    }
}

pub fn path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// Returns the settings and whether a settings file already existed (false on first run).
pub fn load(config_dir: &Path) -> (Settings, bool) {
    match std::fs::read_to_string(path(config_dir)) {
        Ok(s) => (serde_json::from_str(&s).unwrap_or_default(), true),
        Err(_) => (Settings::default(), false),
    }
}

pub fn save(config_dir: &Path, s: &Settings) -> std::io::Result<()> {
    std::fs::create_dir_all(config_dir)?;
    std::fs::write(path(config_dir), serde_json::to_string_pretty(s)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_falls_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Alt+F9"}"#).unwrap();
        assert_eq!(s.hotkey, "Alt+F9");
        assert_eq!(s.bundle_path, DEFAULT_BUNDLE_PATH);
        assert_eq!(s.monitor, None);
    }
}
