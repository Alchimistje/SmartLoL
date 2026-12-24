//! Live Client Data API poller (`https://127.0.0.1:2999`), official and
//! read-only. It follows the game process itself, not the League client: the
//! client may be closed during games ("Close client during game"), restarted, or
//! SmartLoL may start mid-game, and the game still has to be read.

use std::time::Duration;

use tauri::AppHandle;

use crate::lcu::client::loopback_http;
use crate::lcu::model::AllGameData;
use crate::state::AppState;

pub const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
pub const GAME_EXE: &str = "League of Legends.exe";
/// Poll rate while a game runs.
const INTERVAL: Duration = Duration::from_secs(2);
/// How often to look for the game process while there is none.
const IDLE_CHECK: Duration = Duration::from_secs(3);

/// Idle checks (3 s each) the game process may be gone before the game counts as
/// over: a crash or reconnect restarts it, and the game should continue, not end.
const GONE_CHECKS: u32 = 8;

/// Runs for the lifetime of the app.
pub async fn run(app: AppHandle, state: AppState) {
    let http = match loopback_http(None) {
        Ok(h) => h,
        Err(e) => {
            log::error!("live game reader unavailable: {e}");
            return;
        }
    };
    let mut gone = 0u32;
    loop {
        if !crate::window::any_running(&[GAME_EXE]) {
            // While the client offers a reconnect the game goes on, however long that takes.
            let reconnecting = state.inner.lock().unwrap().snapshot.phase == "Reconnect";
            gone = if reconnecting { 0 } else { gone.saturating_add(1) };
            end_game(&app, &state, gone >= GONE_CHECKS);
            tokio::time::sleep(IDLE_CHECK).await;
            continue;
        }
        gone = 0;
        if state.inner.lock().unwrap().game_over {
            // Only the victory or defeat screen is left: nothing to read.
            tokio::time::sleep(IDLE_CHECK).await;
            continue;
        }
        // While the game is loading the API refuses connections or returns 404.
        if let Some(data) = fetch(&http).await {
            let ended = data.events.events.iter().any(|e| e.event_name == "GameEnd");
            let (mode, at) = (data.game_data.game_mode.clone(), data.game_data.game_time);
            let mut started = false;
            state.update_if(&app, |g| {
                if g.game_over {
                    return false; // the client said so while we were reading
                }
                if g.snapshot.live.is_none() {
                    started = true;
                }
                state.set_live(g, Some(data));
                if ended {
                    // Close the game into the post-game screen once; the process
                    // lingers on the victory/defeat screen.
                    state.set_live(g, None);
                    g.game_over = true;
                    log::info!("game: ended");
                }
                true
            });
            if started {
                // Every game, also when SmartLoL started with Windows mid-game.
                let was = crate::window::show_for_game(&app);
                log::info!(
                    "game: reading live data ({} at {:.0}s; window {})",
                    mode,
                    at,
                    match was { Some(true) => "was visible", Some(false) => "shown", None => "missing" }
                );
            }
        }
        tokio::time::sleep(INTERVAL).await;
    }
}

async fn fetch(http: &reqwest::Client) -> Option<AllGameData> {
    let resp = http.get(ALL_GAME_DATA).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let data = resp.json::<AllGameData>().await.ok()?;
    // Spectating and replays have no active player: only my own games are read.
    let me = data.active_player.as_ref()?;
    if me.riot_id.is_empty() && me.summoner_name.is_empty() {
        return None;
    }
    Some(data)
}

/// The game process is gone. A game that ended already only needs its flag reset; a
/// still-open game becomes the post-game screen once it has been gone long enough
/// (`for_good`), so a crash or reconnect keeps it, trend included.
fn end_game(app: &AppHandle, state: &AppState, for_good: bool) {
    let (live, over) = {
        let g = state.inner.lock().unwrap();
        (g.snapshot.live.is_some(), g.game_over)
    };
    if over && !live {
        state.inner.lock().unwrap().game_over = false;
    } else if live && for_good {
        log::info!("game: process closed");
        state.update(app, |g| {
            state.set_live(g, None);
            g.game_over = false;
        });
    }
}
