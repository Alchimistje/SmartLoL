//! Background task: sync the stats bundle + profile from the share on startup,
//! every 30 minutes and when settings change; (re)build the stats provider
//! when either changed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

use crate::bundle::{Bundle, Profile};
use crate::review::{Review, ReviewStore};
use crate::settings::Accounts;
use crate::state::AppState;
use crate::stats::BundleStats;
use crate::sync;

pub const CHECK_EVERY: Duration = Duration::from_secs(30 * 60);

pub struct LoaderPaths {
    pub data_dir: PathBuf,
}

/// Open bundle + optional profile + Data Dragon names into a provider. `accounts` (from Settings)
/// decide whose point of view the profile is read from.
pub async fn build_provider(
    bundle_path: &Path,
    profile_path: Option<&Path>,
    ddragon_cache: &Path,
    accounts: &Accounts,
) -> Result<BundleStats, String> {
    let bp = bundle_path.to_path_buf();
    let bundle = tokio::task::spawn_blocking(move || Bundle::open(&bp))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("bundle {}: {e}", bundle_path.display()))?;
    let profile = match profile_path {
        Some(p) => {
            let p = p.to_path_buf();
            let accounts = accounts.clone();
            match tokio::task::spawn_blocking(move || {
                let mut prof = Profile::open(&p)?;
                if crate::owners::crossed(&accounts, &crate::owners::plant_accounts(&p)) {
                    log::info!("profile: reading it from the duo's side (Settings accounts)");
                    prof.swap_owners();
                }
                Ok::<_, rusqlite::Error>(prof)
            })
            .await
            {
                Ok(Ok(p)) => Some(p),
                Ok(Err(e)) => {
                    log::warn!("profile not usable: {e}");
                    None
                }
                Err(_) => None,
            }
        }
        None => None,
    };
    let names = crate::ddragon::load(ddragon_cache, &bundle.ddragon_version).await;
    Ok(BundleStats { bundle, profile, names })
}

pub async fn run(
    app: AppHandle,
    state: AppState,
    paths: LoaderPaths,
    settings: impl Fn() -> (String, String, Accounts) + Send + 'static,
    wake: Arc<Notify>,
    reviews: Arc<ReviewStore>,
) {
    let mut loaded = false;
    let mut review_loaded = false;
    loop {
        let (_, profile_share, accounts) = settings();
        let local = paths.data_dir.join("profiles");
        let res = tokio::task::spawn_blocking(move || {
            let synced = sync::sync_review(Path::new(&profile_share), &local);
            // Same point of view as the profile: its meta holds the plant's accounts.
            let shared = Path::new(&profile_share).join("profile.sqlite");
            let mut plant = crate::owners::plant_accounts(&shared);
            if plant.is_empty() {
                plant = crate::owners::plant_accounts(&local.join("profile.sqlite"));
            }
            let swap = crate::owners::crossed(&accounts, &plant);
            synced.map(|s| {
                s.map(|s| {
                    let opened = Review::open(&s.path).map(|mut r| {
                        if swap {
                            r.swap_owners();
                        }
                        r
                    });
                    (s.changed, opened)
                })
            })
        })
        .await;
        match res {
            Ok(Ok(Some((changed, opened)))) if changed || !review_loaded => {
                match opened {
                    Ok(r) => {
                        log::info!("review data loaded: {} games", r.info().games);
                        reviews.set(r);
                        review_loaded = true;
                    }
                    Err(e) => reviews.set_error(format!("review.sqlite: {e}")),
                }
                let _ = app.emit("review", reviews.info());
            }
            Ok(Err(e)) => log::warn!("review sync: {e}"),
            _ => {}
        }

        let (bundle_share, profile_share, accounts) = settings();
        let probe = bundle_share.clone();
        if let Ok(problem) = tokio::task::spawn_blocking(move || sync::share_problem(Path::new(&probe))).await {
            if let Some(p) = &problem {
                log::warn!("data share: {p}");
            }
            if state.snapshot().share_error != problem {
                state.update(&app, |g| g.snapshot.share_error = problem);
            }
        }
        let local_bundles = paths.data_dir.join("bundles");
        let local_profiles = paths.data_dir.join("profiles");
        let res = tokio::task::spawn_blocking(move || {
            (
                sync::sync_bundle(Path::new(&bundle_share), &local_bundles),
                sync::sync_profile(Path::new(&profile_share), &local_profiles),
            )
        })
        .await;
        if let Ok((b, p)) = res {
            let b = b.unwrap_or_else(|e| {
                log::warn!("bundle sync: {e}");
                None
            });
            let p = p.unwrap_or_else(|e| {
                log::warn!("profile sync: {e}");
                None
            });
            let changed = b.as_ref().is_some_and(|s| s.changed) || p.as_ref().is_some_and(|s| s.changed);
            if let Some(b) = b {
                if changed || !loaded {
                    let cache = paths.data_dir.join("ddragon");
                    match build_provider(&b.path, p.as_ref().map(|s| s.path.as_path()), &cache, &accounts).await {
                        Ok(provider) => {
                            {
                                use crate::stats::StatsProvider;
                                let i = provider.info();
                                log::info!("stats bundle loaded: patch {} ({} games, built {}) from {}", i.patch, i.games, i.built_ts, b.path.display());
                            }
                            state.set_stats(&app, Arc::new(provider));
                            loaded = true;
                        }
                        Err(e) => {
                            log::warn!("{e}");
                            state.set_bundle_error(&app, &e);
                        }
                    }
                }
            }
        }
        tokio::select! {
            _ = tokio::time::sleep(CHECK_EVERY) => {}
            _ = wake.notified() => { loaded = false; review_loaded = false; }
        }
    }
}
