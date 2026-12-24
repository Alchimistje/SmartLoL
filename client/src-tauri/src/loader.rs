//! Background task: open the last local copies of the stats bundle, profile and
//! review data at startup, then sync them from the share: right away, every 30
//! minutes and when settings change. Only what changed is read again.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::bundle::{Bundle, Profile};
use crate::ddragon::Names;
use crate::review::{Review, ReviewStore};
use crate::settings::Accounts;
use crate::state::AppState;
use crate::stats::{BundleStats, StatsProvider};
use crate::sync::{self, Synced};

pub const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);
/// First retry while something is missing (share not reachable yet, no names); doubles up to `RETRY_MAX`.
const RETRY: Duration = Duration::from_secs(60);
const RETRY_MAX: Duration = Duration::from_secs(5 * 60);
/// A copy that keeps failing to open is not fetched more often than the normal round.
const MAX_BAD_COPIES: u32 = 2;

pub struct LoaderPaths {
    pub data_dir: PathBuf,
}

/// Which copy of each file to use this round.
#[derive(Default)]
struct Files {
    bundle: Option<Synced>,
    profile: Option<Synced>,
    review: Option<Synced>,
    share_problem: Option<String>,
}

struct Loader {
    app: AppHandle,
    state: AppState,
    reviews: Arc<ReviewStore>,
    bundles: PathBuf,
    profiles: PathBuf,
    ddragon: PathBuf,
    accounts: Accounts,
    bundle: Option<Arc<Bundle>>,
    names: Arc<Names>,
    names_complete: bool,
    /// Set again when the accounts in Settings change: they decide whose view the data has.
    profile_loaded: bool,
    review_loaded: bool,
    bad_copies: u32,
}

/// Open the profile from my point of view: `accounts` (from Settings) decide which side is "me".
fn open_profile(path: &Path, accounts: &Accounts) -> Result<Profile, String> {
    let mut p = Profile::open(path).map_err(|e| e.to_string())?;
    if crossed(path, accounts) {
        log::info!("profile: reading it from the duo's side (Settings accounts)");
        p.swap_owners();
    }
    Ok(p)
}

/// Whether the plant's "me" is my duo; its accounts are recorded in the profile.
fn crossed(profile: &Path, accounts: &Accounts) -> bool {
    crate::owners::crossed(accounts, &crate::owners::plant_accounts(profile).unwrap_or_default())
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| log::error!("loader: {e}")).ok()
}

impl Loader {
    /// The copies already on this PC: no network, so there is advice seconds after the start.
    fn local(&self) -> Files {
        Files {
            bundle: sync::local_bundle(&self.bundles),
            profile: sync::local_file(&self.profiles, "profile.sqlite"),
            review: sync::local_file(&self.profiles, "review.sqlite"),
            share_problem: None,
        }
    }

    /// Bring the local copies up to date. The two shares at the same time: an unreachable one takes
    /// Windows up to a minute to give up on, so it is asked once and not for every file.
    async fn sync(&self, bundle_share: String, profile_share: String) -> Files {
        let (bundles, profiles) = (self.bundles.clone(), self.profiles.clone());
        let warn = |what: &'static str| move |e: std::io::Error| log::warn!("{what} sync: {e}");
        let stats = blocking(move || {
            let share = Path::new(bundle_share.trim());
            let problem = sync::share_problem(share);
            let bundle = match &problem {
                Some(_) => sync::local_bundle(&bundles),
                None => sync::sync_bundle(share, &bundles).map_err(warn("bundle")).ok().flatten(),
            };
            (problem, bundle)
        });
        let own = blocking(move || {
            let share = Path::new(profile_share.trim());
            if std::fs::read_dir(share).is_err() {
                return (sync::local_file(&profiles, "profile.sqlite"), sync::local_file(&profiles, "review.sqlite"));
            }
            (
                sync::sync_profile(share, &profiles).map_err(warn("profile")).ok().flatten(),
                sync::sync_review(share, &profiles).map_err(warn("review")).ok().flatten(),
            )
        });
        let (stats, own) = tokio::join!(stats, own);
        let (share_problem, bundle) = stats.unwrap_or_default();
        let (profile, review) = own.unwrap_or_default();
        Files { bundle, profile, review, share_problem }
    }

    /// Read what is new in `f` and hand it to the app.
    async fn load(&mut self, f: Files) {
        self.load_review(&f).await;
        let mut changed = self.load_bundle(&f).await;
        let Some(bundle) = self.bundle.clone() else { return };
        if !self.names_complete {
            let before = self.names.items.len() + self.names.runes.len() + self.names.spells.len();
            let (names, complete) = crate::ddragon::load(&self.ddragon, &bundle.ddragon_version).await;
            changed |= names.items.len() + names.runes.len() + names.spells.len() != before;
            self.names = Arc::new(names);
            self.names_complete = complete;
        }
        let new_profile = f.profile.as_ref().is_some_and(|s| s.changed || !self.profile_loaded);
        if !changed && !new_profile {
            return;
        }
        let mut profile = None;
        if let Some(s) = f.profile {
            let (path, accounts) = (s.path.clone(), self.accounts.clone());
            match blocking(move || open_profile(&path, &accounts)).await {
                Some(Ok(p)) => {
                    profile = Some(p);
                    self.profile_loaded = true;
                }
                Some(Err(e)) => {
                    log::warn!("profile not usable: {e}");
                    sync::forget_file(&s.path);
                }
                None => {}
            }
        }
        let provider = BundleStats { bundle, profile, names: self.names.clone() };
        let i = provider.info();
        log::info!(
            "stats loaded: patch {} ({} games, built {}), profile {}",
            i.patch,
            i.games,
            i.built_ts,
            if i.has_profile { "yes" } else { "no" }
        );
        self.state.set_stats(&self.app, Arc::new(provider));
    }

    /// Returns whether there is a new bundle.
    async fn load_bundle(&mut self, f: &Files) -> bool {
        let Some(s) = f.bundle.as_ref().filter(|s| s.changed || self.bundle.is_none()) else { return false };
        let path = s.path.clone();
        match blocking(move || Bundle::open(&path)).await {
            Some(Ok(b)) => {
                sync::remove_old_bundles(&self.bundles, &s.path);
                self.names_complete &= self.bundle.as_ref().is_some_and(|old| old.ddragon_version == b.ddragon_version);
                self.bundle = Some(Arc::new(b));
                self.bad_copies = 0;
                true
            }
            Some(Err(e)) => {
                log::warn!("bundle {}: {e}", s.path.display());
                sync::forget_bundle(&self.bundles, &s.path);
                self.bad_copies += 1;
                if self.bundle.is_none() {
                    self.state.set_bundle_error(&self.app, &format!("bundle {}: {e}", s.path.display()));
                }
                false
            }
            None => false,
        }
    }

    async fn load_review(&mut self, f: &Files) {
        let Some(s) = f.review.as_ref().filter(|s| s.changed || !self.review_loaded) else { return };
        let (path, accounts) = (s.path.clone(), self.accounts.clone());
        // Same point of view as the profile: its meta holds the plant's accounts.
        let profile = self.profiles.join("profile.sqlite");
        let opened = blocking(move || {
            Review::open(&path).map(|mut r| {
                if crossed(&profile, &accounts) {
                    r.swap_owners();
                }
                r
            })
        })
        .await;
        match opened {
            Some(Ok(r)) => {
                log::info!("review data loaded: {} games", r.info().games);
                self.reviews.set(r);
                self.review_loaded = true;
            }
            Some(Err(e)) => {
                sync::forget_file(&s.path);
                self.reviews.set_error(format!("review.sqlite: {e}"));
            }
            None => return,
        }
        let _ = self.app.emit("review", self.reviews.info());
    }

    /// In champ select or a game: no copying over the network, no numbers changing under my eyes.
    fn playing(&self) -> bool {
        let g = self.state.inner.lock().unwrap();
        g.snapshot.champ_select.is_some() || g.snapshot.live.is_some()
    }
}

pub async fn run(
    app: AppHandle,
    state: AppState,
    paths: LoaderPaths,
    settings: impl Fn() -> (String, String, Accounts) + Send + 'static,
    wake: Arc<Notify>,
    reviews: Arc<ReviewStore>,
) {
    let mut l = Loader {
        app,
        state,
        reviews,
        bundles: paths.data_dir.join("bundles"),
        profiles: paths.data_dir.join("profiles"),
        ddragon: paths.data_dir.join("ddragon"),
        accounts: settings().2,
        bundle: None,
        names: Default::default(),
        names_complete: false,
        profile_loaded: false,
        review_loaded: false,
        bad_copies: 0,
    };
    l.load(l.local()).await;
    let mut retry = RETRY;
    loop {
        let (bundle_share, profile_share, accounts) = settings();
        l.accounts = accounts;
        let files = l.sync(bundle_share, profile_share).await;
        let problem = files.share_problem.clone();
        l.state.update_if(&l.app, |g| {
            let changed = g.snapshot.share_error != problem;
            if changed {
                log::info!("data share: {}", problem.as_deref().unwrap_or("reachable"));
            }
            g.snapshot.share_error = problem.clone();
            changed
        });
        l.load(files).await;

        let fine = problem.is_none() && l.bundle.is_some() && l.names_complete;
        let wait = if fine || l.bad_copies >= MAX_BAD_COPIES { CHECK_EVERY } else { retry };
        retry = if fine { RETRY } else { (retry * 2).min(RETRY_MAX) };
        let mut until = Instant::now() + wait;
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(until) => {
                    if l.bundle.is_none() || !l.playing() {
                        break;
                    }
                    until = Instant::now() + RETRY; // right after the game instead
                }
                _ = wake.notified() => {
                    // Other accounts or folders: read my data again, also when the files are the same.
                    l.profile_loaded = false;
                    l.review_loaded = false;
                    break;
                }
            }
        }
    }
}
