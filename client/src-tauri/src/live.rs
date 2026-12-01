//! Live Client Data API poller (`https://127.0.0.1:2999`), official and
//! read-only. Started only while the gameflow phase is `InProgress` and aborted
//! when it leaves that phase.

use std::time::Duration;

use tauri::AppHandle;

use crate::lcu::client::loopback_http;
use crate::lcu::model::{AllGameData, LiveGameView};
use crate::state::AppState;

pub const ALL_GAME_DATA: &str = "https://127.0.0.1:2999/liveclientdata/allgamedata";
const INTERVAL: Duration = Duration::from_secs(2);

pub async fn poll(app: AppHandle, state: AppState) {
    let Ok(http) = loopback_http(None) else { return };
    let mut tick = tokio::time::interval(INTERVAL);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        // While the game is loading the API refuses connections or returns 404.
        let Ok(resp) = http.get(ALL_GAME_DATA).send().await else { continue };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(data) = resp.json::<AllGameData>().await else { continue };
        state.update(&app, |g| {
            let view = LiveGameView::from_data(&data, &g.snapshot.party);
            state.set_live(g, Some(view));
        });
    }
}
