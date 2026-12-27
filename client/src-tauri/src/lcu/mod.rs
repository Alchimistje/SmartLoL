//! League Client (LCU) connection loop.
//!
//! Idle cost: while League is closed we only check whether a League client
//! process exists every few seconds. Once connected, all
//! updates arrive as websocket events. The Live Client poller (`live`) runs on
//! its own and follows the game process.

pub mod client;
pub mod lockfile;
pub mod model;

use std::path::PathBuf;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tauri::{AppHandle, Emitter};
use tokio_tungstenite::tungstenite::Message;

use crate::state::AppState;
use client::{subscribe_frame, LcuClient, LcuError};
use model::{parse_wamp_event, ChampSelectSession, CurrentSummoner, LcuEvent, Lobby, Party};

const PHASE: &str = "/lol-gameflow/v1/gameflow-phase";
const CHAMP_SELECT: &str = "/lol-champ-select/v1/session";
const LOBBY: &str = "/lol-lobby/v2/lobby";
const SUMMONER: &str = "/lol-summoner/v1/current-summoner";
const CHAMPION_SUMMARY: &str = "/lol-game-data/assets/v1/champion-summary.json";

/// Version of the installed game, and of the client itself (same patch) in case the first is missing.
const GAME_VERSION: &str = "/lol-patch/v1/game-version";
const CLIENT_BUILD: &str = "/system/v1/builds";

const IDLE_CHECK: Duration = Duration::from_secs(3);

/// Runs for the lifetime of the app.
pub async fn run(app: AppHandle, state: AppState) {
    let mut known_dir: Option<PathBuf> = None;
    loop {
        // The process decides, not the lockfile: a client that did not exit cleanly leaves its
        // lockfile behind, which kept us retrying a dead port and hid the next League start.
        if !crate::window::any_running(&["LeagueClient.exe", "LeagueClientUx.exe"]) {
            if !crate::window::any_running(&[crate::live::GAME_EXE]) {
                crate::window::league_gone();
            }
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
        // League started: bring the window up without focus (also when SmartLoL started
        // hidden with Windows), once per run so a deliberate hide sticks.
        crate::window::show_for_league(&app);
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

    // Initial state. The summoner can 404 while the client is still logging in;
    // the websocket event for it will fill it in later.
    if let Ok(s) = lcu.get::<CurrentSummoner>(SUMMONER).await {
        state.update(app, |g| state.set_summoner(g, s));
    }
    if let Ok(lobby) = lcu.get::<Lobby>(LOBBY).await {
        apply_lobby(app, state, Some(lobby));
    }
    if let Ok(s) = lcu.get::<ChampSelectSession>(CHAMP_SELECT).await {
        state.update_if(app, |g| {
            g.session = Some(s);
            state.refresh_champ_select(g)
        });
        import_on_lock(app, state);
    }
    if let Ok(phase) = lcu.get::<String>(PHASE).await {
        apply_phase(app, state, &phase);
    }
    load_champion_names(app, state, &lcu).await;
    tokio::spawn(load_game_patch(app.clone(), state.clone(), lcu.clone()));
    tokio::spawn(instant_review(app.clone(), state.clone(), lcu.clone(), None));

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
            handle_event(app, state, &lcu, ev).await;
        }
    };
    result
}

/// "16.24.736.5500+branch…" → "16.24".
fn patch_of(version: &str) -> Option<String> {
    let mut parts = version.trim().split('.').map(|p| p.parse::<u32>());
    match (parts.next()?, parts.next()?) {
        (Ok(major), Ok(minor)) if major > 0 => Some(format!("{major}.{minor}")),
        _ => None,
    }
}

/// Which patch the game is on, to say so when the statistics are older. A client that is still
/// starting has no answer yet.
async fn load_game_patch(app: AppHandle, state: AppState, lcu: LcuClient) {
    for _ in 0..10 {
        let game = lcu.get::<String>(GAME_VERSION).await.ok().and_then(|v| patch_of(&v));
        let patch = match game {
            Some(p) => Some(p),
            None => lcu
                .get::<serde_json::Value>(CLIENT_BUILD)
                .await
                .ok()
                .and_then(|v| patch_of(v.get("version")?.as_str()?)),
        };
        if let Some(p) = patch {
            log::info!("game patch {p}");
            state.update(&app, |g| {
                if g.snapshot.lcu_connected {
                    g.snapshot.game_patch = Some(p);
                }
            });
            return;
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
    log::info!("game patch unknown: the client did not say");
}

async fn handle_event(
    app: &AppHandle,
    state: &AppState,
    lcu: &LcuClient,
    ev: LcuEvent,
) {
    let deleted = ev.event_type == "Delete";
    match ev.uri.as_str() {
        PHASE => {
            if let Some(p) = ev.data.as_str() {
                apply_phase(app, state, p);
            }
        }
        CHAMP_SELECT => {
            let session = if deleted {
                None
            } else {
                serde_json::from_value::<ChampSelectSession>(ev.data).ok()
            };
            state.update_if(app, |g| {
                g.session = session;
                state.refresh_champ_select(g)
            });
            import_on_lock(app, state);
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
                state.update(app, |g| state.set_summoner(g, s));
                load_champion_names(app, state, lcu).await;
            }
        }
        _ => {}
    }
}

/// "Import on lock-in": once my champion is locked, import its rune page (selected) and
/// item set, once per champion per champ select. Spells stay on the button.
fn import_on_lock(app: &AppHandle, state: &AppState) {
    let (lcu, loadout, branch, summoner_id) = {
        let mut g = state.inner.lock().unwrap();
        let Some(champ) = g.session.as_ref().and_then(crate::act::my_locked_champion) else { return };
        if !g.import_on_lock || g.lock_imported == champ {
            return;
        }
        let Some(l) = g.snapshot.draft.as_ref().and_then(|d| d.loadout.clone()).filter(|l| l.champion_id == champ) else {
            return;
        };
        let l = g.chosen(l);
        let Some(lcu) = g.lcu.clone() else { return };
        g.lock_imported = champ;
        let branch = g.chosen_branch(champ);
        (lcu, l, branch, g.summoner.summoner_id)
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let parts = ["runes".to_string(), "items".to_string()];
        let lines = crate::import::run(&lcu, &loadout, branch.as_ref(), &parts, summoner_id, None).await;
        for l in lines.iter().filter(|l| !l.ok) {
            log::warn!("import on lock-in: {} failed: {}", l.part, l.message);
        }
        log::info!("import on lock-in: {} done", loadout.champion_name);
        let _ = app.emit("lock-import", serde_json::json!({"championId": loadout.champion_id, "lines": lines}));
    });
}

fn apply_lobby(app: &AppHandle, state: &AppState, lobby: Option<Lobby>) {
    let Some(lobby) = lobby else { return };
    state.update_if(app, |g| {
        let party = Party::from_lobby(&lobby, &g.summoner.puuid);
        let changed = party != g.snapshot.party;
        g.snapshot.party = party;
        state.refresh_champ_select(g) || changed
    });
}

fn apply_phase(app: &AppHandle, state: &AppState, phase: &str) {
    // The live view follows the game process (see `live`); the client only tells us
    // early that the game is over.
    let game_over = matches!(phase, "PreEndOfGame" | "WaitingForStats" | "EndOfGame");
    state.update(app, |g| {
        g.snapshot.phase = phase.to_string();
        if phase != "ChampSelect" {
            g.session = None;
            state.refresh_champ_select(g);
        }
        if game_over && g.snapshot.live.is_some() {
            state.set_live(g, None);
            g.game_over = true;
        }
        if phase == "ChampSelect" {
            g.snapshot.last_game = None;
        }
    });
    if matches!(phase, "PreEndOfGame" | "EndOfGame") {
        let lcu = {
            let mut g = state.inner.lock().unwrap();
            // Both phases come by after a game; one lookup at a time is enough.
            let free = !g.eog_busy;
            let lcu = g.lcu.clone().filter(|_| free);
            g.eog_busy |= lcu.is_some();
            lcu
        };
        if let Some(lcu) = lcu {
            let (app, state) = (app.clone(), state.clone());
            tokio::spawn(async move {
                end_of_game(app, state.clone(), lcu).await;
                state.inner.lock().unwrap().eog_busy = false;
            });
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
    // The stats block can lag the phase change by a few seconds, and right after a game
    // the client can still serve the previous one: skip a game id that was used already.
    for _ in 0..10 {
        let (needed, used) = {
            let g = state.inner.lock().unwrap();
            (g.snapshot.last_game.as_ref().is_some_and(|pg| pg.match_id.is_none()), g.last_eog_id)
        };
        if !needed {
            return;
        }
        if let Ok(eog) = lcu.get::<Eog>("/lol-end-of-game/v1/eog-stats-block").await {
            if eog.game_id > 0 && eog.game_id != used {
                let platform = platform_id(&lcu).await;
                let win = eog.teams.iter().find(|t| t.is_player_team).map(|t| t.is_winning_team);
                tokio::spawn(instant_review(app.clone(), state.clone(), lcu.clone(), Some(eog.game_id)));
                state.update(&app, |g| {
                    if let Some(pg) = g.snapshot.last_game.as_mut() {
                        pg.win = pg.win.or(win);
                        if let Some(p) = platform {
                            pg.match_id = Some(format!("{p}_{}", eog.game_id));
                            g.last_eog_id = eog.game_id;
                        }
                    }
                });
                return;
            }
        }
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
}

/// My platform (`EUW1`) for match ids. The login-packet endpoint 404s on current clients,
/// so fall back to my own match history, then to the client's region.
async fn platform_id(lcu: &LcuClient) -> Option<String> {
    use serde_json::Value;
    let s = |v: Option<&Value>| v.and_then(Value::as_str).filter(|p| !p.is_empty()).map(str::to_owned);
    if let Some(p) = s(lcu.get::<Value>("/lol-platform-config/v1/namespaces/LoginDataPacket/platformId").await.ok().as_ref()) {
        return Some(p);
    }
    let list = lcu
        .get::<Value>("/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=0")
        .await
        .ok();
    if let Some(p) = s(list.as_ref().and_then(|l| l.pointer("/games/games/0/platformId"))) {
        return Some(p);
    }
    let region = lcu.get::<Value>("/riotclient/region-locale").await.ok()?;
    platform_of_region(region.get("region")?.as_str()?)
}

/// Client region → platform id.
fn platform_of_region(region: &str) -> Option<String> {
    let p = match region.to_ascii_uppercase().as_str() {
        "EUW" => "EUW1",
        "EUNE" => "EUN1",
        "NA" => "NA1",
        "KR" => "KR",
        "BR" => "BR1",
        "LAN" => "LA1",
        "LAS" => "LA2",
        "OCE" => "OC1",
        "TR" => "TR1",
        "RU" => "RU",
        "JP" => "JP1",
        "ME" => "ME1",
        _ => return None,
    };
    Some(p.to_string())
}

/// Instant review of a finished game (or, with None, my most recent one) from the
/// client's own match history: official, read-only, and only my own games. The client
/// can take a little while to list a game that just ended, so this retries for ~3 min.
async fn instant_review(app: AppHandle, state: AppState, lcu: LcuClient, game_id: Option<i64>) {
    use serde_json::Value;
    use tauri::Manager;
    let Some(reviews) = app.try_state::<std::sync::Arc<crate::review::ReviewStore>>().map(|r| r.inner().clone()) else {
        return;
    };
    let started = std::time::Instant::now();
    for attempt in 0..30 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_secs(6)).await;
        }
        // Empty while the client is still logging in: without it the match id is useless.
        let Some(platform) = platform_id(&lcu).await else { continue };
        let id = match game_id {
            Some(id) => id,
            None => {
                let list = lcu
                    .get::<Value>("/lol-match-history/v1/products/lol/current-summoner/matches?begIndex=0&endIndex=1")
                    .await;
                let newest = list.ok().and_then(|l| l.pointer("/games/games/0").cloned());
                // Summoner's Rift only (the in-game model is trained on it).
                match newest {
                    Some(g) if g.get("mapId").and_then(Value::as_i64) == Some(11) => {
                        g.get("gameId").and_then(Value::as_i64).unwrap_or(0)
                    }
                    Some(_) => return,
                    None => continue,
                }
            }
        };
        let match_id = format!("{platform}_{id}");
        if id <= 0 || reviews.has(&match_id) {
            return;
        }
        let Ok(game) = lcu.get::<Value>(&format!("/lol-match-history/v1/games/{id}")).await else { continue };
        if game.get("mapId").and_then(Value::as_i64) != Some(11) {
            return;
        }
        let Ok(timeline) = lcu.get::<Value>(&format!("/lol-match-history/v1/game-timelines/{id}")).await else { continue };
        if timeline.get("frames").and_then(Value::as_array).is_none_or(|f| f.len() < 2) {
            continue;
        }
        if state.stats().info().is_mock {
            continue; // the bundle is still loading
        }
        let who = {
            let g = state.inner.lock().unwrap();
            crate::instant::Who {
                platform: platform.clone(),
                me_puuid: g.summoner.puuid.clone(),
                duo_puuids: g.snapshot.party.members.iter().filter(|m| !m.is_me).map(|m| m.puuid.clone()).collect(),
                duo_riot_ids: g.duo_accounts.clone(),
            }
        };
        let champs = {
            let mut c = state.stats().champion_names();
            c.extend(state.inner.lock().unwrap().champions.clone());
            c
        };
        let champ = |cid: i32| champs.get(&cid).cloned().unwrap_or_else(|| format!("Champion {cid}"));
        match state.stats().instant_review(&game, &timeline, &who, &champ) {
            // Two lookups can overlap (at connect and after a game): the first one counts.
            Some(_) if reviews.has(&match_id) => {}
            Some(r) => {
                log::info!(
                    "review: instant review of {match_id} ({} min, {} swings) after {:.0}s",
                    r.wp.len(),
                    r.swings.len(),
                    started.elapsed().as_secs_f64()
                );
                reviews.add_instant(r);
                let _ = app.emit("review", reviews.info());
            }
            None => log::info!("review: no instant review of {match_id} (not my game, a remake, or no in-game model)"),
        }
        return;
    }
    log::info!("review: the client had no history for the last game yet");
}

async fn load_champion_names(app: &AppHandle, state: &AppState, lcu: &LcuClient) {
    #[derive(serde::Deserialize)]
    struct Champ {
        id: i32,
        name: String,
    }
    if state.inner.lock().unwrap().champions_from_lcu {
        return;
    }
    if let Ok(mut list) = lcu.get::<Vec<Champ>>(CHAMPION_SUMMARY).await {
        list.retain(|c| c.id > 0);
        if list.is_empty() {
            return; // the client is still starting
        }
        let map = {
            let mut g = state.inner.lock().unwrap();
            g.champions.extend(list.into_iter().map(|c| (c.id, c.name)));
            g.champions_from_lcu = true;
            g.champions.clone()
        };
        let _ = app.emit("champions", map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_version_to_patch() {
        assert_eq!(patch_of("16.24.736.5500+branch.releases-16-24").as_deref(), Some("16.24"));
        assert_eq!(patch_of("17.1").as_deref(), Some("17.1"));
        assert_eq!(patch_of(""), None);
        assert_eq!(patch_of("unknown.1"), None);
    }
}
