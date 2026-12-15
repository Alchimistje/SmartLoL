//! Data plant health, read from `<profile share>/plant_status.json` (written by
//! the NAS plant every minute). Lets the UI warn when the Riot key expired or
//! the plant stopped, instead of silently showing stale data.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;

use crate::state::AppState;

pub const CHECK_EVERY: Duration = Duration::from_secs(120);
/// The plant writes its status every ~60 s; older than this = not running.
const STALE_AFTER_S: f64 = 10.0 * 60.0;
/// The plant exports the profile every ~30 min; older than this = the export is failing.
const PROFILE_STALE_AFTER_S: f64 = 3.0 * 3600.0;

#[derive(Debug, Clone, Deserialize)]
struct StatusFile {
    updated_ts: f64,
    key_ok: bool,
    key_rejected_since: Option<f64>,
    own_crawled_ts: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlantHealth {
    /// "ok", "key" (Riot key rejected), "offline" (no recent status), "profile" (running, but the
    /// profile export stopped) or "unknown" (no status file).
    pub state: String,
    /// Unix seconds: when the key was first rejected.
    pub key_rejected_since: Option<f64>,
    /// Unix seconds: last status write.
    pub updated_ts: Option<f64>,
    /// Unix seconds: last time own/duo match lists were fetched.
    pub own_crawled_ts: Option<f64>,
    /// Unix seconds: last write of `profile.sqlite` on the share.
    pub profile_ts: Option<f64>,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

pub fn read(share_dir: &Path, now: f64) -> PlantHealth {
    let parsed: Option<StatusFile> = fs::read_to_string(share_dir.join("plant_status.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let Some(s) = parsed else {
        return PlantHealth { state: "unknown".into(), ..Default::default() };
    };
    let profile_ts = fs::metadata(share_dir.join("profile.sqlite"))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64());
    let state = if now - s.updated_ts > STALE_AFTER_S {
        "offline"
    } else if !s.key_ok {
        "key"
    } else if profile_ts.is_some_and(|t| now - t > PROFILE_STALE_AFTER_S) {
        "profile"
    } else {
        "ok"
    };
    PlantHealth {
        state: state.into(),
        key_rejected_since: s.key_rejected_since,
        updated_ts: Some(s.updated_ts),
        own_crawled_ts: s.own_crawled_ts,
        profile_ts,
    }
}

pub async fn run(app: AppHandle, state: AppState, share: impl Fn() -> String + Send + 'static) {
    loop {
        let dir = share();
        let health = tokio::task::spawn_blocking(move || read(Path::new(&dir), now()))
            .await
            .unwrap_or_default();
        if state.snapshot().plant.as_ref() != Some(&health) {
            state.update(&app, |g| g.snapshot.plant = Some(health));
        }
        tokio::time::sleep(CHECK_EVERY).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmp(name: &str, body: Option<&str>) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smartlol-plant-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        if let Some(b) = body {
            fs::write(d.join("plant_status.json"), b).unwrap();
        }
        d
    }

    #[test]
    fn states() {
        let ok = tmp("ok", Some(r#"{"updated_ts":1000,"key_ok":true,"key_rejected_since":null,"own_crawled_ts":900}"#));
        let h = read(&ok, 1060.0);
        assert_eq!(h.state, "ok");
        assert_eq!(h.own_crawled_ts, Some(900.0));
        assert_eq!(read(&ok, 1000.0 + 11.0 * 60.0).state, "offline");

        let key = tmp("key", Some(r#"{"updated_ts":1000,"key_ok":false,"key_rejected_since":500,"own_crawled_ts":null}"#));
        let h = read(&key, 1010.0);
        assert_eq!(h.state, "key");
        assert_eq!(h.key_rejected_since, Some(500.0));

        // A profile that stopped updating while the plant runs.
        let stale = tmp("stale", Some(r#"{"updated_ts":1797000000,"key_ok":true,"key_rejected_since":null,"own_crawled_ts":null}"#));
        fs::write(stale.join("profile.sqlite"), b"x").unwrap();
        let written = read(&stale, 0.0).profile_ts.unwrap();
        assert_eq!(read(&stale, written + 60.0).state, "offline", "status file is older still");
        let fresh_status = format!(r#"{{"updated_ts":{},"key_ok":true,"key_rejected_since":null,"own_crawled_ts":null}}"#, written + 4.0 * 3600.0);
        fs::write(stale.join("plant_status.json"), fresh_status).unwrap();
        assert_eq!(read(&stale, written + 4.0 * 3600.0 + 30.0).state, "profile");
        assert_eq!(read(&stale, written + 60.0).state, "ok");

        assert_eq!(read(&tmp("none", None), 0.0).state, "unknown");
        assert_eq!(read(&tmp("bad", Some("{nope")), 0.0).state, "unknown");
    }
}
