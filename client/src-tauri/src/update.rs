//! Self-update from the GitHub repo's latest release.
//!
//! The release carries the NSIS installer, its `.sig` and a Tauri `latest.json`
//! whose download URL is the installer's GitHub *API* asset URL. Both are fetched
//! through the API: anonymously, which is all a public repo needs, else with a
//! read-only token (env var, token file or `gh` CLI). Installing only happens when
//! the user clicks "Restart to update".

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Url};
use tauri_plugin_updater::{Update, UpdaterExt};
use tauri_plugin_window_state::AppHandleExt;

use crate::state::AppState;

pub const REPO: &str = "Alchimistje/SmartLoL";
pub const TOKEN_FILE: &str = "github_token.txt";
const EVENT: &str = "update";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// After a failed check, or while playing.
const RETRY: Duration = Duration::from_secs(600);
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// The installer is a few MB; a stalled download must not leave "Installing…" up forever.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current: String,
    /// Newer version ready to install.
    pub available: Option<String>,
    pub notes: Option<String>,
    /// Unix seconds of the last finished check.
    pub checked_at: Option<i64>,
    pub error: Option<String>,
    pub has_token: bool,
    pub token_file: String,
    pub busy: bool,
}

pub struct Updates {
    config_dir: PathBuf,
    status: Mutex<UpdateStatus>,
    pending: Mutex<Option<Update>>,
}

impl Updates {
    pub fn new(config_dir: PathBuf, current: String) -> Self {
        let status = UpdateStatus {
            current,
            token_file: config_dir.join(TOKEN_FILE).display().to_string(),
            ..Default::default()
        };
        Self { config_dir, status: Mutex::new(status), pending: Mutex::new(None) }
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }

    fn set(&self, app: &AppHandle, f: impl FnOnce(&mut UpdateStatus)) {
        let s = {
            let mut g = self.status.lock().unwrap();
            f(&mut g);
            g.clone()
        };
        let _ = app.emit(EVENT, s);
    }

    pub async fn check(&self, app: &AppHandle) -> UpdateStatus {
        self.set(app, |s| {
            s.busy = true;
            s.error = None;
        });
        let (result, has_token) = find(app, &self.config_dir).await;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or_default();
        match result {
            Ok(found) => {
                let (v, n) = found.as_ref().map(|u| (Some(u.version.clone()), u.body.clone())).unwrap_or_default();
                *self.pending.lock().unwrap() = found;
                self.set(app, |s| {
                    s.available = v;
                    s.notes = n;
                    s.checked_at = Some(now);
                    s.has_token = has_token;
                    s.busy = false;
                });
            }
            Err(e) => {
                log::warn!("update check: {e}");
                self.set(app, |s| {
                    s.error = Some(e);
                    s.checked_at = Some(now);
                    s.has_token = has_token;
                    s.busy = false;
                });
            }
        }
        self.status()
    }

    /// Download and run the installer (passive NSIS), then restart.
    pub async fn install(&self, app: &AppHandle) -> Result<(), String> {
        // A copy: after a failed download the same update can be tried again.
        let mut update = self.pending.lock().unwrap().clone().ok_or("no update found yet; check first")?;
        update.timeout = Some(DOWNLOAD_TIMEOUT);
        self.set(app, |s| {
            s.busy = true;
            s.error = None;
        });
        // The installer ends this process without the usual exit, which is where the window's
        // place and size are saved.
        let _ = app.save_window_state(crate::window_flags());
        let r = update.download_and_install(|_, _| {}, || {}).await;
        if let Err(e) = r {
            let msg = format!("install failed: {e}");
            self.set(app, |s| {
                s.busy = false;
                s.error = Some(msg.clone());
            });
            return Err(msg);
        }
        app.restart();
    }
}

/// Background loop: shortly after start, then every 6 h; never during champ select or a game.
pub async fn run(app: AppHandle) {
    tokio::time::sleep(FIRST_CHECK).await;
    loop {
        let busy = {
            let st = app.state::<AppState>();
            let s = st.snapshot();
            s.live.is_some() || s.champ_select.is_some()
        };
        let mut wait = RETRY;
        if !busy {
            let u = app.state::<std::sync::Arc<Updates>>().inner().clone();
            if u.check(&app).await.error.is_none() {
                wait = EVERY;
            }
        }
        tokio::time::sleep(wait).await;
    }
}

/// GitHub token: env var, then the token file, then the GitHub CLI.
pub fn token(config_dir: &Path) -> Option<String> {
    std::env::var("SMARTLOL_GITHUB_TOKEN")
        .ok()
        .or_else(|| std::fs::read_to_string(config_dir.join(TOKEN_FILE)).ok())
        .map(|k| k.lines().next().unwrap_or_default().trim().to_string())
        .filter(|k| !k.is_empty())
        .or_else(gh_token)
}

fn gh_token() -> Option<String> {
    let mut cmd = std::process::Command::new("gh");
    cmd.args(["auth", "token"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    let t = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!t.is_empty()).then_some(t)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    /// API URL (works for private repos with `Accept: application/octet-stream`).
    url: String,
}

/// API URL of the `latest.json` asset on the latest release.
pub fn manifest_url(release_json: &str) -> Result<(String, String), String> {
    let r: Release = serde_json::from_str(release_json).map_err(|e| format!("unexpected GitHub reply: {e}"))?;
    let a = r
        .assets
        .into_iter()
        .find(|a| a.name == "latest.json")
        .ok_or_else(|| format!("release {} has no latest.json", r.tag_name))?;
    Ok((r.tag_name, a.url))
}

/// The newer release, if any, and whether a token was there to look with.
async fn find(app: &AppHandle, config_dir: &Path) -> (Result<Option<Update>, String>, bool) {
    // Without a token first: enough for a public repo, and a stale token can't get in the way.
    let first = match find_with(app, None).await {
        Ok(u) => return (Ok(u), false),
        Err(Other(e)) => return (Err(e), false),
        Err(e) => e,
    };
    // `gh` is a separate program: not on the async threads.
    let dir = config_dir.to_path_buf();
    let token = tokio::task::spawn_blocking(move || token(&dir)).await.ok().flatten();
    let Some(t) = token else {
        let why = match first {
            NotFound => "no release found",
            _ => "GitHub refused the request (too many checks from this network, or no access)",
        };
        let file = config_dir.join(TOKEN_FILE);
        return (Err(format!("{why}; if the repo is private, put a read-only token in {}", file.display())), false);
    };
    let r = match find_with(app, Some(&t)).await {
        Ok(u) => Ok(u),
        Err(Rejected) => Err("GitHub rejected the token (expired, or no read access to the repo)".into()),
        Err(NotFound) => Err("no release found (or the token can't see the repo)".into()),
        Err(Other(e)) => Err(e),
    };
    (r, true)
}

enum FindError {
    Rejected,
    NotFound,
    Other(String),
}
use FindError::{NotFound, Other, Rejected};

async fn find_with(app: &AppHandle, token: Option<&str>) -> Result<Option<Update>, FindError> {
    let client = reqwest::Client::builder()
        .user_agent("SmartLoL-updater")
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| Other(e.to_string()))?;
    let mut req = client
        .get(format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json");
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let resp = req.send().await.map_err(|e| Other(format!("can't reach GitHub: {e}")))?;
    match resp.status().as_u16() {
        200 => {}
        401 | 403 => return Err(Rejected),
        404 => return Err(NotFound),
        s => return Err(Other(format!("GitHub replied {s}"))),
    }
    let body = resp.text().await.map_err(|e| Other(e.to_string()))?;
    let (_tag, url) = manifest_url(&body).map_err(Other)?;
    let url = Url::parse(&url).map_err(|e| Other(e.to_string()))?;
    let err = |e: tauri_plugin_updater::Error| Other(e.to_string());
    let mut b = app.updater_builder().timeout(CHECK_TIMEOUT).endpoints(vec![url]).map_err(err)?;
    if let Some(t) = token {
        b = b.header("Authorization", format!("Bearer {t}")).map_err(err)?;
    }
    let updater = b
        .header("Accept", "application/octet-stream")
        .map_err(err)?
        .header("User-Agent", "SmartLoL-updater")
        .map_err(err)?
        .build()
        .map_err(err)?;
    updater.check().await.map_err(|e| Other(format!("update check failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_manifest_asset() {
        let j = r#"{"tag_name":"v0.3.0","assets":[
            {"name":"SmartLoL_0.3.0_x64-setup.exe","url":"https://api.github.com/repos/a/b/releases/assets/1"},
            {"name":"latest.json","url":"https://api.github.com/repos/a/b/releases/assets/2"}]}"#;
        let (tag, url) = manifest_url(j).unwrap();
        assert_eq!(tag, "v0.3.0");
        assert!(url.ends_with("/assets/2"));
        let none = r#"{"tag_name":"v0.2.1","assets":[]}"#;
        assert!(manifest_url(none).unwrap_err().contains("no latest.json"));
    }
}
