//! SmartLoL desktop client (M2 skeleton).
//!
//! Policy guardrails (docs/GOALS.md): official local APIs only (LCU + Live
//! Client Data), read-only, no automation, no hidden info or timers, nothing
//! drawn over the game, no data about players other than me and my party.

pub mod buildpath;
pub mod owners;
pub mod rank;
pub mod bundle;
pub mod chat;
pub mod comp;
pub mod ddragon;
pub mod draft;
pub mod lanes;
pub mod duo;
pub mod evolve;
pub mod exclusive;
pub mod form;
pub mod matchup;
pub mod together;
pub mod act;
pub mod import;
pub mod instant;
pub mod ingame;
pub mod lcu;
pub mod live;
pub mod loader;
pub mod m5;
pub mod plan;
pub mod plant;
pub mod review;
pub mod settings;
pub mod state;
pub mod stats;
pub mod summary;
pub mod sync;
pub mod teamcomp;
pub mod tips;
pub mod update;
pub mod vs;
pub mod window;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_window_state::{AppHandleExt, StateFlags, WindowExt};

use settings::Settings;
use state::{AppState, Snapshot};

const MAIN: &str = "main";
/// Passed by the Windows startup entry.
const AUTOSTART_ARG: &str = "--autostart";

/// Keep the Windows startup entry in line with the setting (it also points at the
/// current exe after an update).
fn set_autostart(app: &AppHandle, on: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let r = if on { app.autolaunch().enable() } else { app.autolaunch().disable() };
    if let Err(e) = r {
        log::warn!("start with Windows ({on}): {e}");
    }
}

pub(crate) fn window_flags() -> StateFlags {
    // Not VISIBLE: the window always starts shown-without-focus by us.
    StateFlags::POSITION | StateFlags::SIZE
}

struct SettingsState {
    dir: PathBuf,
    current: Arc<Mutex<Settings>>,
    /// Wakes the bundle loader (paths changed).
    loader_wake: Arc<tokio::sync::Notify>,
}

#[tauri::command]
fn get_snapshot(state: State<'_, AppState>) -> Snapshot {
    state.snapshot()
}

#[tauri::command]
fn dismiss_last_game(app: AppHandle, state: State<'_, AppState>) {
    state.update(&app, |g| g.snapshot.last_game = None);
}

#[tauri::command]
fn get_champions(state: State<'_, AppState>) -> HashMap<i32, String> {
    state.inner.lock().unwrap().champions.clone()
}

#[tauri::command]
fn get_icons(state: State<'_, AppState>) -> stats::IconMap {
    state.stats().icons()
}

/// User-clicked import of the current loadout (runes / spells / items) into the League client.
#[tauri::command]
async fn import_loadout(state: State<'_, AppState>, parts: Vec<String>) -> Result<Vec<import::ImportLine>, String> {
    let (lcu, loadout, branch, summoner_id, spells) = {
        let g = state.inner.lock().unwrap();
        let lcu = g.lcu.clone().ok_or("League client not connected")?;
        let l = g.snapshot.draft.as_ref().and_then(|d| d.loadout.clone()).ok_or("no loadout to import")?;
        let l = g.chosen(l);
        let spells = g
            .snapshot
            .champ_select
            .as_ref()
            .and_then(|cs| cs.my_team.iter().find(|p| p.is_me).map(|p| (p.spell1_id, p.spell2_id)));
        let branch = g.chosen_branch(l.champion_id);
        (lcu, l, branch, g.summoner.summoner_id, spells)
    };
    Ok(import::run(&lcu, &loadout, branch.as_ref(), &parts, summoner_id, spells).await)
}

/// The rune page, spell pair or 1st item picked for my champion, used by both imports.
#[tauri::command]
fn choose_loadout(state: State<'_, AppState>, champion_id: i32, runes: Option<String>, spells: Option<String>, first_item: Option<i32>) {
    let mut g = state.inner.lock().unwrap();
    let old = g.loadout_choice.take().filter(|c| c.champion_id == champion_id).unwrap_or_default();
    g.loadout_choice = Some(state::LoadoutChoice {
        champion_id,
        runes: runes.or(old.runes),
        spells: spells.or(old.spells),
        first_item: first_item.or(old.first_item),
    });
}

/// User-clicked champ select action: hover a pick or ban, or lock a ban the user confirmed.
#[tauri::command]
async fn champ_select_act(state: State<'_, AppState>, champion_id: i32, kind: String, lock: bool) -> Result<String, String> {
    let kind = act::Kind::parse(&kind).ok_or("unknown action")?;
    let lcu = state.inner.lock().unwrap().lcu.clone().ok_or("League client not connected")?;
    let r = act::run(&lcu, champion_id, kind, lock).await;
    match &r {
        Err(e) => log::warn!("champ select {kind:?} (lock {lock}) failed: {e}"),
        Ok(_) if lock => log::info!("champ select: ban locked"),
        Ok(_) => {}
    }
    r
}

#[tauri::command]
fn get_settings(s: State<'_, SettingsState>) -> Settings {
    s.current.lock().unwrap().clone()
}

#[tauri::command]
async fn save_settings(
    app: AppHandle,
    s: State<'_, SettingsState>,
    st: State<'_, AppState>,
    new: Settings,
) -> Result<Settings, String> {
    let old = s.current.lock().unwrap().clone();
    if new.hotkey != old.hotkey {
        let gs = app.global_shortcut();
        let _ = gs.unregister(old.hotkey.as_str());
        if let Err(e) = gs.register(new.hotkey.as_str()) {
            // Restore the old binding so the user is never left without a toggle.
            let _ = gs.register(old.hotkey.as_str());
            return Err(format!("Could not bind {}: {e}", new.hotkey));
        }
    }
    settings::save(&s.dir, &new).map_err(|e| e.to_string())?;
    *s.current.lock().unwrap() = new.clone();
    if new.always_on_top != old.always_on_top {
        if let Some(w) = app.get_webview_window(MAIN) {
            window::set_on_top(&w, new.always_on_top);
        }
    }
    if new.start_with_windows != old.start_with_windows {
        set_autostart(&app, new.start_with_windows);
    }
    {
        let mut g = st.inner.lock().unwrap();
        g.import_on_lock = new.import_on_lock;
        g.duo_accounts = new.accounts.cleaned().duo;
    }
    if new.pool != old.pool {
        draft::set_pool(new.pool.clone());
        st.update(&app, |g| st.recompute_champ_select(g));
    }
    if new.accounts != old.accounts {
        // Whose view the data is read from changes with these: reload it (and who my duo is).
        st.update(&app, |g| st.recompute_champ_select(g));
    }
    if new.accounts != old.accounts || new.bundle_path != old.bundle_path || new.profile_path != old.profile_path {
        s.loader_wake.notify_one();
    }
    if new.draft_weights != old.draft_weights {
        draft::set_weights(new.draft_weights);
        st.update(&app, |g| st.recompute_champ_select(g));
    }
    if new.accounts != old.accounts {
        // Last, and off the main thread: the NAS can take a while to answer, or not answer at all.
        let (share, was, accounts) = (new.profile_path.clone(), old.accounts.cleaned(), new.accounts.cleaned());
        let local = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("profiles").join("profile.sqlite");
        tauri::async_runtime::spawn_blocking(move || send_accounts(&share, &local, &was, &accounts))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("Saved here, but {e}"))?;
    }
    Ok(new)
}

/// Pass an edit of my and my duo's accounts on to the plant, the way round it has them.
fn send_accounts(
    share: &str,
    local_copy: &std::path::Path,
    was: &settings::Accounts,
    accounts: &settings::Accounts,
) -> Result<(), String> {
    let plant = owners::share_accounts(std::path::Path::new(share.trim()), local_copy).ok_or(
        "the data plant can't be reached, so it doesn't have these accounts yet. Once the NAS is reachable, remove one and add it again to send them.",
    )?;
    let failed = |e: std::io::Error| format!("couldn't write the accounts to the profile folder: {e}");
    let theirs = owners::apply_edit(was, accounts, &plant, settings::read_accounts(share).map_err(failed)?)?;
    settings::write_accounts(share, &theirs).map_err(failed)
}

/// Accounts the data plant knows (platform-less, lowercase `name#tag`), from the profile on
/// the share; `None` when the profile can't be read. Shown next to each account in Settings.
#[tauri::command]
async fn plant_account_keys(s: State<'_, SettingsState>) -> Result<Option<Vec<String>>, String> {
    let path = std::path::Path::new(&s.current.lock().unwrap().profile_path).join("profile.sqlite");
    tauri::async_runtime::spawn_blocking(move || {
        owners::plant_accounts(&path).map(|l| l.into_iter().map(|(_, k)| k).collect())
    })
    .await
    .map_err(|e| e.to_string())
}

/// My champions' comfort under a (not yet saved) curve, for the settings preview.
#[tauri::command(async)]
fn comfort_preview(state: State<'_, AppState>, curve: bundle::ComfortCurve, role: String) -> Vec<stats::ComfortRow> {
    let role = bundle::Role::parse(&role).unwrap_or(bundle::Role::Middle);
    state.stats().comfort_preview(&curve, role)
}

#[tauri::command]
fn list_monitors(app: AppHandle) -> Vec<window::MonitorInfo> {
    app.get_webview_window(MAIN).map(|w| window::monitors(&w)).unwrap_or_default()
}

#[tauri::command]
fn move_to_monitor(app: AppHandle, s: State<'_, SettingsState>, name: String) -> Result<(), String> {
    let w = app.get_webview_window(MAIN).ok_or("no window")?;
    window::move_to_monitor(&w, &name)?;
    let _ = app.save_window_state(window_flags());
    let mut cur = s.current.lock().unwrap();
    cur.monitor = Some(name);
    settings::save(&s.dir, &cur).map_err(|e| e.to_string())
}

/// The UI reports its own errors here, so they end up in SmartLoL.log.
#[tauri::command]
fn log_ui_error(message: String) {
    let m: String = message.chars().take(2000).collect();
    log::error!("ui: {m}");
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        window::hide(&w);
    }
}

/// Debug builds only: push a synthetic fixture through the real sanitizing
/// path, to check the UI without a running League client.
#[tauri::command]
fn debug_fixture(app: AppHandle, state: State<'_, AppState>, kind: String) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("debug only".into());
    }
    use lcu::model::*;
    let st = state.inner().clone();
    match kind.as_str() {
        "champselect" => {
            let s: ChampSelectSession =
                serde_json::from_str(include_str!("../tests/fixtures/champ_select_session.json"))
                    .map_err(|e| e.to_string())?;
            let lobby: Lobby = serde_json::from_str(include_str!("../tests/fixtures/lobby.json"))
                .map_err(|e| e.to_string())?;
            let me: CurrentSummoner =
                serde_json::from_str(include_str!("../tests/fixtures/current_summoner.json"))
                    .map_err(|e| e.to_string())?;
            st.update(&app, |g| {
                g.snapshot.lcu_connected = true;
                g.snapshot.phase = "ChampSelect".into();
                g.snapshot.party = Party::from_lobby(&lobby, &me.puuid);
                st.set_summoner(g, me);
                g.session = Some(s);
                st.recompute_champ_select(g);
            });
        }
        "ingame" => {
            let d: AllGameData = serde_json::from_str(include_str!("../tests/fixtures/allgamedata.json"))
                .map_err(|e| e.to_string())?;
            st.update(&app, |g| {
                g.snapshot.phase = "InProgress".into();
                g.session = None;
                st.recompute_champ_select(g);
                st.set_live(g, Some(d));
            });
        }
        "postgame" => {
            let mut d: AllGameData = serde_json::from_str(include_str!("../tests/fixtures/allgamedata.json"))
                .map_err(|e| e.to_string())?;
            d.events.events.push(LiveEvent { event_name: "GameEnd".into(), result: "Win".into(), ..Default::default() });
            st.update(&app, |g| {
                g.session = None;
                st.recompute_champ_select(g);
                st.set_live(g, Some(d));
                g.snapshot.phase = "EndOfGame".into();
                st.set_live(g, None);
            });
        }
        _ => st.update(&app, |g| st.reset_lcu(g)),
    }
    Ok(())
}

/// Champion / item name lookups for the review (LCU names first, then the bundle).
fn review_names(state: &AppState) -> (impl Fn(i32) -> String, impl Fn(i32) -> String) {
    let stats = state.stats();
    let mut champs = stats.champion_names();
    champs.extend(state.inner.lock().unwrap().champions.clone());
    let champ = move |id: i32| champs.get(&id).cloned().unwrap_or_else(|| format!("Champion {id}"));
    let item = move |id: i32| stats.item_name(id);
    (champ, item)
}

#[tauri::command]
fn update_status(u: State<'_, Arc<update::Updates>>) -> update::UpdateStatus {
    u.status()
}

#[tauri::command]
async fn update_check(app: AppHandle, u: State<'_, Arc<update::Updates>>) -> Result<update::UpdateStatus, String> {
    let u = u.inner().clone();
    Ok(u.check(&app).await)
}

/// User-clicked: download, install and restart.
#[tauri::command]
async fn update_install(app: AppHandle, u: State<'_, Arc<update::Updates>>) -> Result<(), String> {
    let u = u.inner().clone();
    u.install(&app).await
}

#[tauri::command]
fn review_info(reviews: State<'_, Arc<review::ReviewStore>>) -> review::ReviewInfo {
    reviews.info()
}

#[tauri::command(async)]
fn review_list(
    reviews: State<'_, Arc<review::ReviewStore>>,
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Vec<review::ReviewListItem> {
    let (champ, _) = review_names(&state);
    reviews.list(limit.unwrap_or(30), &champ)
}

/// Account analysis: my (or my duo's) last games vs the benchmark for the same champion-role.
#[tauri::command(async)]
fn form_report(
    reviews: State<'_, Arc<review::ReviewStore>>,
    state: State<'_, AppState>,
    owner: Option<String>,
    limit: Option<usize>,
) -> form::FormReport {
    let (champ, _) = review_names(&state);
    let stats = state.stats();
    let bench = move |c: i32, r: &str, m: &str| stats.bench(c, r, m);
    let owner = owner.unwrap_or_else(|| "me".into());
    match reviews.get() {
        Some(r) => form::report(&r, &owner, limit.unwrap_or(20).clamp(5, 1000), &bench, &champ),
        None => form::FormReport { owner, note: Some("No review data loaded yet.".into()), ..Default::default() },
    }
}

/// My and my duo's Solo/Duo rank from the League client; empty when it isn't running.
/// The duo is the configured duo account, else the one other member of a two-person party.
#[tauri::command]
async fn ranks(state: State<'_, AppState>, s: State<'_, SettingsState>) -> Result<Vec<rank::OwnerRank>, String> {
    let (lcu, me, party) = {
        let g = state.inner.lock().unwrap();
        (g.lcu.clone(), g.snapshot.me.clone().unwrap_or_default(), g.snapshot.party.clone())
    };
    let Some(lcu) = lcu else { return Ok(Vec::new()) };
    let solo = |v: serde_json::Value| rank::parse(v).into_iter().find(|q| q.queue == "solo");
    let mut out = vec![rank::OwnerRank {
        owner: "me".into(),
        riot_id: me,
        solo: lcu.get::<serde_json::Value>(rank::PATH).await.ok().and_then(solo),
    }];

    let configured = s.current.lock().unwrap().accounts.cleaned().duo.into_iter().next();
    let mut duo: Option<(String, String)> = None; // (riot id, puuid)
    if let Some(spec) = configured {
        let riot_id = spec.split('@').next().unwrap_or_default().to_string();
        if let Some(m) = party.duo_by_riot_id(&riot_id) {
            duo = Some((m.riot_id.clone(), m.puuid.clone()));
        } else if let Some((name, tag)) = riot_id.split_once('#') {
            #[derive(serde::Deserialize)]
            struct Alias {
                puuid: String,
            }
            let q = format!(
                "/lol-summoner/v1/alias/lookup?gameName={}&tagLine={}",
                urlencode(name.trim()),
                urlencode(tag.trim())
            );
            if let Ok(a) = lcu.get::<Alias>(&q).await {
                duo = Some((riot_id.clone(), a.puuid));
            }
        }
    } else {
        let others: Vec<_> = party.members.iter().filter(|m| !m.is_me && !m.puuid.is_empty()).collect();
        if others.len() == 1 {
            duo = Some((others[0].riot_id.clone(), others[0].puuid.clone()));
        }
    }
    if let Some((riot_id, puuid)) = duo.filter(|(_, p)| !p.is_empty()) {
        let solo = lcu.get::<serde_json::Value>(&rank::path_for(&puuid)).await.ok().and_then(solo);
        out.push(rank::OwnerRank { owner: "duo".into(), riot_id, solo });
    }
    Ok(out)
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[tauri::command(async)]
fn duo_report(state: State<'_, AppState>, days: Option<u32>) -> together::DuoReport {
    let mut r = state.stats().duo_report(days.filter(|d| *d > 0));
    // prefer LCU names (newest champions) where the bundle has none
    let names = state.inner.lock().unwrap().champions.clone();
    for p in &mut r.pairs {
        if let Some(n) = names.get(&p.me_champion_id) {
            p.me_champion_name = n.clone();
        }
        if let Some(n) = names.get(&p.duo_champion_id) {
            p.duo_champion_name = n.clone();
        }
    }
    r
}

#[tauri::command(async)]
fn matchup_report(
    state: State<'_, AppState>,
    owner: Option<String>,
    role: Option<String>,
    me: Option<i32>,
    enemy: Option<i32>,
) -> matchup::MatchupReport {
    let owner = owner.filter(|o| o == "duo").unwrap_or_else(|| "me".into());
    let role = role.as_deref().and_then(bundle::Role::parse);
    let mut r = state.stats().matchup_report(&owner, role, me.unwrap_or(0), enemy.unwrap_or(0));
    // prefer LCU names (newest champions) where the bundle has none
    let names = state.inner.lock().unwrap().champions.clone();
    let fix = |id: i32, n: &mut String| {
        if let Some(x) = names.get(&id) {
            *n = x.clone();
        }
    };
    fix(r.me, &mut r.me_name);
    fix(r.enemy, &mut r.enemy_name);
    for g in &mut r.recent {
        fix(g.champion_id, &mut g.champion_name);
    }
    for f in &mut r.faced {
        fix(f.enemy_id, &mut f.enemy_name);
    }
    for c in r.my_champions.iter_mut().chain(r.enemy_champions.iter_mut()) {
        fix(c.id, &mut c.name);
    }
    r
}

#[tauri::command(async)]
fn review_game(
    reviews: State<'_, Arc<review::ReviewStore>>,
    state: State<'_, AppState>,
    match_id: String,
) -> Option<review::ReviewGame> {
    let (champ, item) = review_names(&state);
    reviews.game(&match_id, &champ, &item)
}

/// Haiku focus points for one game (cached per match). Err = show numbers only.
#[tauri::command]
async fn review_summary(
    reviews: State<'_, Arc<review::ReviewStore>>,
    state: State<'_, AppState>,
    match_id: String,
) -> Result<Vec<String>, String> {
    let game = {
        let (champ, item) = review_names(&state);
        reviews.game(&match_id, &champ, &item).ok_or("game not found")?
    };
    // The plant's review adds items: don't let an instant review's points stand in for it.
    let key_id = if game.game.instant { format!("{match_id}~instant") } else { match_id.clone() };
    let cache = summary::SummaryCache::new(&reviews.data_dir);
    if let Some(hit) = cache.get(&key_id) {
        return Ok(hit);
    }
    let key = summary::api_key(&reviews.config_dir).ok_or_else(|| {
        format!(
            "no API key (set ANTHROPIC_API_KEY or put one in {})",
            reviews.config_dir.join(summary::KEY_FILE).display()
        )
    })?;
    let lines = summary::summarize(&key, &game).await?;
    cache.put(&key_id, &lines);
    Ok(lines)
}

fn anthropic_key(reviews: &review::ReviewStore) -> Result<String, String> {
    summary::api_key(&reviews.config_dir)
        .ok_or_else(|| format!("no API key (put one in {})", reviews.config_dir.join(summary::KEY_FILE).display()))
}

/// Haiku gameplay tips for champ select (my hovered/locked champion) or the queue
/// (my most-played champion in my main role). Cached per context.
#[tauri::command]
async fn game_tips(
    state: State<'_, AppState>,
    reviews: State<'_, Arc<review::ReviewStore>>,
    cache: State<'_, tips::TipsCache>,
) -> Result<tips::TipsResult, String> {
    let snap = state.snapshot();
    let stats = state.stats();
    let ctx: serde_json::Value = if let Some(cs) = &snap.champ_select {
        stats.tips_context(Some(cs), None).ok_or("hover or lock a champion first")?
    } else {
        let role = snap
            .party
            .members
            .iter()
            .find(|m| m.is_me)
            .map(|m| m.first_position.clone())
            .filter(|r| bundle::Role::parse(r).is_some())
            .ok_or("pick a main role in the lobby for queue tips")?;
        let want = bundle::Role::parse(&role).map(|r| r.as_str());
        let champ = snap
            .pool
            .iter()
            .filter(|o| o.owner == "me")
            .flat_map(|o| o.roles.iter())
            .find(|r| bundle::Role::parse(&r.role).map(|x| x.as_str()) == want)
            .and_then(|r| r.picks.first().or(r.learn.first()))
            .map(|p| p.champion_id)
            .ok_or("no champion pool for that role yet")?;
        stats.tips_context(None, Some((champ, &role))).ok_or("tips need a real stats bundle")?
    };
    write_tips(ctx, &reviews, &cache).await
}

async fn write_tips(ctx: serde_json::Value, reviews: &review::ReviewStore, cache: &tips::TipsCache) -> Result<tips::TipsResult, String> {
    let key = tips::context_key(&ctx);
    let mut out = tips::TipsResult {
        key: key.clone(),
        champion: ctx["me"]["champion"].as_str().unwrap_or_default().to_string(),
        role: ctx["me"]["role"].as_str().unwrap_or_default().to_string(),
        mode: ctx["mode"].as_str().unwrap_or_default().to_string(),
        ..Default::default()
    };
    let api_key = anthropic_key(reviews)?;
    let ddragon = reviews.data_dir.join("ddragon");
    let ask = || async move {
        let mut ctx = ctx;
        tips::attach_kits(&mut ctx, &ddragon).await;
        tips::generate(&api_key, &ctx).await
    };
    match cache.0.get(&key, ask).await {
        Ok(t) => out.tips = t,
        Err(e) => out.error = Some(e),
    }
    Ok(out)
}

/// The phase plan of the running game (its champions and lanes only, so it never changes).
#[tauri::command(async)]
fn game_plan(state: State<'_, AppState>) -> Option<plan::GamePlan> {
    let raw = state.inner.lock().unwrap().live_raw.clone()?;
    state.stats().live_plan(&raw)
}

/// Tips for the running game's draft, now that every lane is certain. Asked once, while it loads.
#[tauri::command]
async fn live_tips(
    state: State<'_, AppState>,
    reviews: State<'_, Arc<review::ReviewStore>>,
    cache: State<'_, tips::TipsCache>,
) -> Result<tips::TipsResult, String> {
    let raw = state.inner.lock().unwrap().live_raw.clone().ok_or("no game running")?;
    let ctx = state.stats().live_tips_context(&raw).ok_or("tips need a real stats bundle")?;
    write_tips(ctx, &reviews, &cache).await
}

/// Draft chat: an empty question asks why the top 3 picks rank as they do.
#[tauri::command]
async fn draft_chat(
    state: State<'_, AppState>,
    reviews: State<'_, Arc<review::ReviewStore>>,
    question: String,
    history: Vec<chat::ChatTurn>,
) -> Result<chat::ChatReply, String> {
    let snap = state.snapshot();
    let cs = snap.champ_select.as_ref().ok_or("only during champ select")?;
    let advice = snap.draft.as_ref().ok_or("no draft advice yet")?;
    let mut ctx = state.stats().chat_context(cs, advice).ok_or("the chat needs a real stats bundle")?;
    let api_key = anthropic_key(&reviews)?;
    tips::attach_kits(&mut ctx, &reviews.data_dir.join("ddragon")).await;
    Ok(match chat::ask(&api_key, &ctx, &history, &question).await {
        Ok(answer) => chat::ChatReply { answer, error: None },
        Err(e) => chat::ChatReply { answer: String::new(), error: Some(e) },
    })
}

/// Haiku read of both team comps (win conditions, gaps to cover and exploit), cached per draft state.
#[tauri::command]
async fn comp_read(
    state: State<'_, AppState>,
    reviews: State<'_, Arc<review::ReviewStore>>,
    cache: State<'_, chat::CompCache>,
) -> Result<chat::CompReadReply, String> {
    let snap = state.snapshot();
    let cs = snap.champ_select.as_ref().ok_or("only during champ select")?;
    let advice = snap.draft.as_ref().ok_or("no draft advice yet")?;
    let mut ctx = state.stats().chat_context(cs, advice).ok_or("needs a real stats bundle")?;
    // Key on the champions only (suggestion numbers shift with every hover).
    let key = format!("{}|{}|{}", ctx["my_champion"], ctx["allies"], ctx["enemies"]);
    let mut out = chat::CompReadReply { key: key.clone(), ..Default::default() };
    let api_key = anthropic_key(&reviews)?;
    let ddragon = reviews.data_dir.join("ddragon");
    let ask = || async move {
        tips::attach_kits(&mut ctx, &ddragon).await;
        Ok(chat::parse_comp(&chat::ask(&api_key, &ctx, &[], chat::COMP_QUESTION).await?))
    };
    match cache.0.get(&key, ask).await {
        Ok(lines) => out.lines = lines,
        Err(e) => out.error = Some(e),
    }
    Ok(out)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // First: a second launch (Start menu, autostart while running) just shows this one.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            log::info!("second launch: showing the running copy");
            if let Some(w) = app.get_webview_window(MAIN) {
                window::show_no_activate(&w);
            }
        }))
        // %LOCALAPPDATA%\nl.smartlol.client\logs\SmartLoL.log: a few MB at most. Logs
        // contain no data about other players (only connection and load events).
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .level_for("hyper", log::LevelFilter::Warn)
                .level_for("hyper_util", log::LevelFilter::Warn)
                .level_for("reqwest", log::LevelFilter::Warn)
                .level_for("tungstenite", log::LevelFilter::Warn)
                .level_for("tokio_tungstenite", log::LevelFilter::Warn)
                .max_file_size(1_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(3))
                .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                .build(),
        )
        .plugin(tauri_plugin_autostart::Builder::new().args([AUTOSTART_ARG]).build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        if let Some(w) = app.get_webview_window(MAIN) {
                            window::toggle(&w);
                        }
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(window_flags())
                .skip_initial_state(MAIN)
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            log_ui_error,
            choose_loadout,
            dismiss_last_game,
            draft_chat,
            comp_read,
            get_champions,
            get_icons,
            get_settings,
            save_settings,
            comfort_preview,
            plant_account_keys,
            list_monitors,
            move_to_monitor,
            hide_window,
            debug_fixture,
            review_info,
            review_list,
            review_game,
            form_report,
            ranks,
            duo_report,
            matchup_report,
            review_summary,
            import_loadout,
            champ_select_act,
            game_tips,
            game_plan,
            live_tips,
            update_status,
            update_check,
            update_install
        ])
        .setup(|app| {
            // Panics in background tasks otherwise vanish (stderr is not logged).
            let default_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log::error!("panic: {info}");
                default_hook(info);
            }));
            let dir = app.path().app_config_dir()?;
            let (cfg, loaded) = settings::load(&dir);
            let existed = loaded != settings::Loaded::Missing;
            log::info!(
                "SmartLoL {} started{}; accounts: {} you, {} duo",
                app.package_info().version,
                if std::env::args().any(|a| a == AUTOSTART_ARG) { " with Windows" } else { "" },
                cfg.accounts.me.len(),
                cfg.accounts.duo.len()
            );
            draft::set_weights(cfg.draft_weights);
            draft::set_pool(cfg.pool.clone());

            if let Err(e) = app.global_shortcut().register(cfg.hotkey.as_str()) {
                log::warn!("hotkey {} not registered: {e}", cfg.hotkey);
            }

            if let Some(w) = app.get_webview_window(MAIN) {
                // Restore position/size ourselves (before first show) so the
                // window reappears on the monitor it was left on.
                let _ = w.restore_state(window_flags());
                // The wide layout replaced the narrow 420 px panel: widen a saved
                // narrow window once, then respect whatever size the user picks.
                let wide_marker = dir.join("layout-wide");
                if !wide_marker.exists() {
                    let _ = w.set_size(tauri::LogicalSize::new(1280.0, 760.0));
                    let _ = std::fs::write(&wide_marker, b"1");
                }
                if !existed {
                    // First run: put it on the second monitor if there is one.
                    if let Some(m) = window::secondary_monitor(&w) {
                        let _ = window::move_to_monitor(&w, &m);
                    }
                }
                window::set_on_top(&w, cfg.always_on_top);
                // Started with Windows: stay hidden until League starts (see `lcu::run`).
                if !std::env::args().any(|a| a == AUTOSTART_ARG) {
                    window::show_no_activate(&w);
                }
            }
            // Unreadable settings mean defaults, not the user's choice: leave the startup entry alone.
            if loaded != settings::Loaded::Unreadable {
                set_autostart(app.handle(), cfg.start_with_windows);
            }

            let stats: Arc<dyn stats::StatsProvider> = Arc::new(stats::MockStats {
                bundle_dir: cfg.bundle_path.clone(),
            });
            if !existed {
                let _ = settings::save(&dir, &cfg);
            }
            let current = Arc::new(Mutex::new(cfg));
            let loader_wake = Arc::new(tokio::sync::Notify::new());
            app.manage(SettingsState { dir: dir.clone(), current: current.clone(), loader_wake: loader_wake.clone() });

            let updates = Arc::new(update::Updates::new(dir.clone(), app.package_info().version.to_string()));
            app.manage(updates);
            tauri::async_runtime::spawn(update::run(app.handle().clone()));
            app.manage(tips::TipsCache::default());
            app.manage(chat::CompCache::default());
            let app_state = AppState::new(stats);
            {
                let (cur, mut g) = (current.lock().unwrap(), app_state.inner.lock().unwrap());
                g.import_on_lock = cur.import_on_lock;
                g.duo_accounts = cur.accounts.cleaned().duo;
            }
            app.manage(app_state.clone());
            tauri::async_runtime::spawn(lcu::run(app.handle().clone(), app_state.clone()));
            tauri::async_runtime::spawn(live::run(app.handle().clone(), app_state.clone()));

            let plant_share = current.clone();
            tauri::async_runtime::spawn(plant::run(app.handle().clone(), app_state.clone(), move || {
                plant_share.lock().unwrap().profile_path.clone()
            }));

            let data_dir = app.path().app_local_data_dir()?;
            let reviews = Arc::new(review::ReviewStore::new(app.path().app_config_dir()?, data_dir.clone()));
            app.manage(reviews.clone());
            tauri::async_runtime::spawn(loader::run(
                app.handle().clone(),
                app_state,
                loader::LoaderPaths { data_dir },
                move || {
                    let s = current.lock().unwrap();
                    (s.bundle_path.clone(), s.profile_path.clone(), s.accounts.cleaned())
                },
                loader_wake,
                reviews,
            ));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running SmartLoL");
}
