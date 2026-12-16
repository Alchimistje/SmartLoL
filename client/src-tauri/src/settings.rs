//! User settings, stored as JSON in the app config dir. Contains no secrets and
//! no data about other players.

use std::collections::BTreeMap;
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
    /// My and my duo's Riot IDs; written to the profile share for the data plant.
    pub accounts: Accounts,
    /// Champions I flagged per lane ("TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"), in my order.
    pub pool: BTreeMap<String, Vec<i32>>,
    /// Keep the window above other windows (the game included, in borderless mode).
    pub always_on_top: bool,
    /// Start hidden with Windows; the window then shows itself when League starts.
    pub start_with_windows: bool,
    /// Import the rune page and item set when I lock a champion (and select the page).
    pub import_on_lock: bool,
}

/// Riot IDs as "Name#TAG@platform" (platform defaults to euw1 on the plant).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Accounts {
    pub me: Vec<String>,
    pub duo: Vec<String>,
}

impl Accounts {
    /// Trimmed, non-empty, de-duplicated.
    pub fn cleaned(&self) -> Accounts {
        let clean = |v: &[String]| {
            let mut out: Vec<String> = Vec::new();
            for a in v.iter().map(|a| a.trim()).filter(|a| a.contains('#')) {
                if !out.iter().any(|o| o.eq_ignore_ascii_case(a)) {
                    out.push(a.to_string());
                }
            }
            out
        };
        Accounts { me: clean(&self.me), duo: clean(&self.duo) }
    }
}

/// `accounts.json` in the profile folder, read by the data plant.
pub fn write_accounts(profile_dir: &str, a: &Accounts) -> std::io::Result<()> {
    let dir = Path::new(profile_dir.trim());
    std::fs::write(dir.join("accounts.json"), serde_json::to_string_pretty(&a.cleaned())?)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.into(),
            always_on_top: true,
            start_with_windows: true,
            import_on_lock: true,
            monitor: None,
            bundle_path: DEFAULT_BUNDLE_PATH.into(),
            profile_path: DEFAULT_PROFILE_PATH.into(),
            dismissed_alert_patch: None,
            draft_weights: Default::default(),
            accounts: Default::default(),
            pool: Default::default(),
        }
    }
}

pub fn path(config_dir: &Path) -> PathBuf {
    config_dir.join("settings.json")
}

/// How the settings file was found at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loaded {
    /// First run: no file yet.
    Missing,
    Ok,
    /// The file exists but can't be read: defaults are used for this run.
    Unreadable,
}

pub fn load(config_dir: &Path) -> (Settings, Loaded) {
    match std::fs::read_to_string(path(config_dir)) {
        Ok(s) => match serde_json::from_str(&s) {
            Ok(v) => (v, Loaded::Ok),
            Err(e) => {
                log::error!("settings.json unreadable ({e}); using defaults for this run");
                (Settings::default(), Loaded::Unreadable)
            }
        },
        Err(_) => (Settings::default(), Loaded::Missing),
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
        assert!(s.always_on_top, "on unless turned off");
        assert_eq!(s.bundle_path, DEFAULT_BUNDLE_PATH);
        assert_eq!(s.monitor, None);
        assert!(s.pool.is_empty());
    }

    #[test]
    fn cleans_accounts() {
        let a = Accounts { me: vec![" Me#EUW ".into(), "me#euw".into(), "nohash".into()], duo: vec!["".into()] };
        assert_eq!(a.cleaned(), Accounts { me: vec!["Me#EUW".into()], duo: vec![] });
    }
}
