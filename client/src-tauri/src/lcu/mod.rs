//! League Client (LCU) connection loop.
//!
//! Idle cost: while League is closed we only check whether the lockfile or the
//! `LeagueClientUx.exe` process exists every few seconds. Once connected, all
//! updates arrive as websocket events; nothing polls except the Live Client
//! poller, which runs only while the gameflow phase is `InProgress`.

pub mod client;
pub mod lockfile;
pub mod model;

use std::path::PathBuf;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tauri::AppHandle;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;

use crate::live;
use crate::state::AppState;
use client::{subscribe_frame, LcuClient, LcuError};
use model::{parse_wamp_event, ChampSelectSession, CurrentSummoner, LcuEvent, Lobby, Party};

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const CHAMP_SELECT: &str = "/lol-champ-select/v1/session";
const LOBBY: &str = "/lol-lobby/v2/lobby";
const SUMMONER: &str = "/lol-summoner/v1/current-summoner";
const CHAMPION_SUMMARY: &str = "/lol-game-data/assets/v1/champion-summary.json";

const IDLE_CHECK: Duration = Duration::from_secs(3);

/// Runs for the lifetime of the app.
pub async fn run(app: AppHandle, state: AppState) {
    let mut known_dir: Option<PathBuf> = None;
    loop {
        // Cheap checks first: only spawn the WMI query when the UX process
        // is actually running but its lockfile isn't where we expect it.
        let present = lockfile::default_lockfile_exists(known_dir.as_deref())
            || crate::window::process_running("LeagueClientUx.exe");
        if !present {
            tokio::time::sleep(IDLE_CHECK).await;
            continue;
        }
        let Some((creds, dir)) = lockfile::discover(known_dir.as_deref()).await else {
            tokio::time::sleep(IDLE_CHECK).await;
            continue;
        };
        if dir.is_some() {
            known_dir = dir;
        }
        log::info!("LCU found on port {}", creds.port);
        match LcuClient::new(creds) {
            Ok(client) => {
                if let Err(e) = session(&app, &state, client).await {
                    log::info!("LCU session ended: {e}");
                }
            }
            Err(e) => log::warn!("LCU client build failed: {e}"),
        }
        state.update(&app, |g| state.reset_lcu(g));
        tokio::time::sleep(IDLE_CHECK).await;
    }
}

/// One connected session; returns when the websocket closes.
async fn session(app: &AppHandle, state: &AppState, lcu: LcuClient) -> Result<(), LcuError> {
    let mut ws = lcu.connect_ws().await?;
    for path in [PHASE, CHAMP_SELECT, LOBBY, SUMMONER] {
        ws.send(Message::text(subscribe_frame(path))).await?;
    }
    state.update(app, |g| {
        g.snapshot.lcu_connected = true;
        g.lcu = Some(lcu.clone());
    });

    let mut poller: Option<JoinHandle<()>> = None;

    // Initial state. The summoner can 404 while the client is still logging in;
    // the websocket event for it will fill it in later.
    if let Ok(s) = lcu.get::<CurrentSummoner>(SUMMONER).await {
        state.update(app, |g| state.set_summoner(g, s));
    }
    if let Ok(lobby) = lcu.get::<Lobby>(LOBBY).await {
        apply_lobby(app, state, Some(lobby));
    }
    if let Ok(s) = lcu.get::<ChampSelectSession>(CHAMP_SELECT).await {
        state.update(app, |g| {
            g.session = Some(s);
            state.recompute_champ_select(g);
        });
    }
    if let Ok(phase) = lcu.get::<String>(PHASE).await {
        apply_phase(app, state, &phase, &mut poller);
    }
    load_champion_names(app, state, &lcu).await;

    let result = loop {
        let Some(msg) = ws.next().await else { break Ok(()) };
        let text = match msg {
            Ok(Message::Text(t)) => t,
            Ok(Message::Close(_)) => break Ok(()),
            Ok(_) => continue,
            Err(e) => break Err(e.into()),
        };
        if text.is_empty() {
            continue;
        }
        if let Some(ev) = parse_wamp_event(&text) {
            handle_event(app, state, &lcu, ev, &mut poller).await;
        }
    };
    if let Some(p) = poller.take() {
        p.abort();
    }
    result
}

async fn handle_event(
    app: &AppHandle,
    state: &AppState,
    lcu: &LcuClient,
    ev: LcuEvent,
    poller: &mut Option<JoinHandle<()>>,
) {
    let deleted = ev.event_type == "Delete";
    match ev.uri.as_str() {
        PHASE => {
            if let Some(p) = ev.data.as_str() {
                apply_phase(app, state, p, poller);
            }
        }
        CHAMP_SELECT => {
            let session = if deleted {
                None
            } else {
                serde_json::from_value::<ChampSelectSession>(ev.data).ok()
            };
            state.update(app, |g| {
                g.session = session;
                state.recompute_champ_select(g);
            });
        }
        LOBBY => {
            // Keep the last known party on Delete: the lobby goes away when the
            // game starts, but we still want to highlight the duo in-game.
            if !deleted {
                apply_lobby(app, state, serde_json::from_value::<Lobby>(ev.data).ok());
            }
        }
        SUMMONER => {
            if let Ok(s) = serde_json::from_value::<CurrentSummoner>(ev.data) {
                let need_names = state.inner.lock().unwrap().champions.is_empty();
                state.update(app, |g| state.set_summoner(g, s));
                if need_names {
                    load_champion_names(app, state, lcu).await;
                }
            }
        }
        _ => {}
    }
}

fn apply_lobby(app: &AppHandle, state: &AppState, lobby: Option<Lobby>) {
    let Some(lobby) = lobby else { return };
    state.update(app, |g| {
        g.snapshot.party = Party::from_lobby(&lobby, &g.summoner.puuid);
        state.recompute_champ_select(g);
    });
}

fn apply_phase(app: &AppHandle, state: &AppState, phase: &str, poller: &mut Option<JoinHandle<()>>) {
    let in_game = phase == "InProgress";
    match (in_game, poller.is_some()) {
        (true, false) => *poller = Some(tokio::spawn(live::poll(app.clone(), state.clone()))),
        (false, true) => {
            if let Some(p) = poller.take() {
                p.abort();
            }
        }
        _ => {}
    }
    state.update(app, |g| {
        g.snapshot.phase = phase.to_string();
        if phase != "ChampSelect" {
            g.session = None;
            state.recompute_champ_select(g);
        }
        if !in_game {
            state.set_live(g, None);
        }
        if phase == "ChampSelect" {
            g.snapshot.last_game = None;
        }
    });
    if matches!(phase, "PreEndOfGame" | "EndOfGame") {
        let lcu = state.inner.lock().unwrap().lcu.clone();
        if let Some(lcu) = lcu {
            tokio::spawn(end_of_game(app.clone(), state.clone(), lcu));
        }
    }
}

/// Fill in the result and match id of the post-game screen from the LCU
/// end-of-game stats (official client API; only my own game).
async fn end_of_game(app: AppHandle, state: AppState, lcu: LcuClient) {
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Team {
        is_player_team: bool,
        is_winning_team: bool,
    }
    #[derive(serde::Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Eog {
        game_id: i64,
        teams: Vec<Team>,
    }
    // The stats block can lag the phase change by a few seconds.
    for _ in 0..10 {
        if let Ok(eog) = lcu.get::<Eog>("/lol-end-of-game/v1/eog-stats-block").await {
            if eog.game_id > 0 {
                let platform = lcu
                    .get::<serde_json::Value>("/lol-platform-config/v1/namespaces/LoginDataPacket/platformId")
                    .await
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned));
                let win = eog.teams.iter().find(|t| t.is_player_team).map(|t| t.is_winning_team);
                state.update(&app, |g| {
                    if let Some(pg) = g.snapshot.last_game.as_mut() {
                        pg.win = pg.win.or(win);
                        pg.match_id = platform.map(|p| format!("{p}_{}", eog.game_id));
                    }
                });
                return;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

async fn load_champion_names(app: &AppHandle, state: &AppState, lcu: &LcuClient) {
    #[derive(serde::Deserialize)]
    struct Champ {
        id: i32,
        name: String,
    }
    if !state.inner.lock().unwrap().champions.is_empty() {
        return;
    }
    if let Ok(list) = lcu.get::<Vec<Champ>>(CHAMPION_SUMMARY).await {
        let map: std::collections::HashMap<i32, String> =
            list.into_iter().filter(|c| c.id > 0).map(|c| (c.id, c.name)).collect();
        {
            state.inner.lock().unwrap().champions = map.clone();
        }
        use tauri::Emitter;
        let _ = app.emit("champions", map);
    }
}
