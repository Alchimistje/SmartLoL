//! Shared app state and the single `state` event the UI listens to.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, RwLock};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::lcu::model::{
    AllGameData, ChampSelectSession, ChampSelectView, CurrentSummoner, LiveGameView, Party,
};

/// Minimum game time between trend points (minutes): one point per ~6 s.
const TREND_STEP_MIN: f64 = 0.1;
use crate::stats::{BundleInfo, DraftAdvice, LiveAdvice, StatsProvider};

/// What the UI sees. Contains no data about players outside me + party.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub lcu_connected: bool,
    /// `GameName#TAG` of the logged-in account.
    pub me: Option<String>,
    pub me_level: u32,
    pub phase: String,
    pub party: Party,
    pub champ_select: Option<ChampSelectView>,
    pub draft: Option<DraftAdvice>,
    pub live: Option<LiveGameView>,
    pub live_advice: Option<LiveAdvice>,
    pub bundle: Option<BundleInfo>,
    /// Champion pools for me and my duo (M5).
    pub pool: Vec<crate::m5::OwnerPool>,
    /// Patch alerts; the UI hides them once dismissed for this patch.
    pub patch_alerts: Option<crate::m5::PatchAlerts>,
    /// Wall time of the last draft computation, for the < 300 ms budget.
    pub draft_ms: f64,
    /// NAS data plant health (expired Riot key, plant down).
    pub plant: Option<crate::plant::PlantHealth>,
    /// The game that just ended, kept for the post-game screen until the next
    /// champ select (or the user closes it).
    pub last_game: Option<PostGame>,
    /// Why the data share can't be read (shown with a pointer to Settings); `None` when fine.
    pub share_error: Option<String>,
    /// Patch of the installed game ("17.1"), from the League client.
    pub game_patch: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PostGame {
    /// Final Live Client scoreboard.
    pub view: LiveGameView,
    /// Last advice, with the full win-probability trend.
    pub advice: LiveAdvice,
    /// From the Live Client `GameEnd` event, else the LCU end-of-game stats.
    pub win: Option<bool>,
    /// `PLATFORM_gameId` (e.g. `EUW1_123`) once the LCU end-of-game stats are in.
    pub match_id: Option<String>,
    /// Epoch ms when the game ended.
    pub ended_at: i64,
}

#[derive(Default)]
pub struct Inner {
    pub snapshot: Snapshot,
    pub summoner: CurrentSummoner,
    pub session: Option<ChampSelectSession>,
    pub champions: HashMap<i32, String>,
    /// `champions` came from the League client (newest names), not just from the bundle.
    pub champions_from_lcu: bool,
    /// Last raw Live Client payload (in memory only, never sent to the UI).
    pub live_raw: Option<AllGameData>,
    /// (minute, my win probability) for the trend line.
    pub trend: Vec<[f64; 2]>,
    /// Connected League client, for user-clicked imports.
    pub lcu: Option<crate::lcu::client::LcuClient>,
    /// The running game has ended (client end-of-game phase or the `GameEnd` event):
    /// the live poller stops updating until the game process exits.
    pub game_over: bool,
    /// Game id of the last end-of-game stats block used for a post-game screen.
    pub last_eog_id: i64,
    /// The end-of-game stats are being fetched: the client goes through two end phases.
    pub eog_busy: bool,
    /// Setting: import runes + item set when I lock a champion.
    pub import_on_lock: bool,
    /// Duo Riot IDs from Settings, to find my duo in a finished game.
    pub duo_accounts: Vec<String>,
    /// Champion already imported on lock-in in this champ select (0 = none).
    pub lock_imported: i32,
    /// What the user picked in the loadout and build panels in this champ select.
    pub loadout_choice: Option<LoadoutChoice>,
}

/// Rune page, spell pair and 1st item picked for one champion; None = the default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoadoutChoice {
    pub champion_id: i32,
    pub runes: Option<String>,
    pub spells: Option<String>,
    pub first_item: Option<i32>,
}

impl Inner {
    /// The build branch for the chosen 1st item (the default one without a choice).
    pub fn chosen_branch(&self, champion_id: i32) -> Option<crate::buildpath::Branch> {
        let p = self.snapshot.draft.as_ref()?.build.as_ref().filter(|p| p.champion_id == champion_id)?;
        let first = self.loadout_choice.as_ref().filter(|c| c.champion_id == champion_id).and_then(|c| c.first_item);
        p.branches.iter().find(|x| Some(x.item_id) == first).or(p.branches.first()).cloned()
    }

    /// The loadout with the user's choices applied (same champion only). Without a rune page of
    /// their own, a chosen 1st item brings the keystone most played with it.
    pub fn chosen(&self, l: crate::stats::Loadout) -> crate::stats::Loadout {
        match &self.loadout_choice {
            Some(c) if c.champion_id == l.champion_id => {
                let follow = c.first_item.and(self.chosen_branch(l.champion_id)).and_then(|b| l.runes_for(&b.keystones));
                l.with_choice(c.runes.as_deref().or(follow.as_deref()), c.spells.as_deref())
            }
            _ => l,
        }
    }
}

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<Mutex<Inner>>,
    stats: Arc<RwLock<Arc<dyn StatsProvider>>>,
}

impl AppState {
    pub fn new(stats: Arc<dyn StatsProvider>) -> Self {
        let s = Self { inner: Default::default(), stats: Arc::new(RwLock::new(stats)) };
        s.inner.lock().unwrap().snapshot.bundle = Some(s.stats().info());
        s
    }

    pub fn stats(&self) -> Arc<dyn StatsProvider> {
        self.stats.read().unwrap().clone()
    }

    /// Swap in a new stats provider (bundle synced) and recompute advice.
    pub fn set_stats(&self, app: &AppHandle, stats: Arc<dyn StatsProvider>) {
        *self.stats.write().unwrap() = stats.clone();
        let names = stats.champion_names();
        let mut emit_names = None;
        self.update(app, |g| {
            g.snapshot.bundle = Some(stats.info());
            g.snapshot.pool = stats.pool();
            g.snapshot.patch_alerts = stats.patch_alerts();
            // LCU names take precedence; the bundle fills in when they're missing.
            if !g.champions_from_lcu && !names.is_empty() && g.champions != names {
                g.champions = names.clone();
                emit_names = Some(names);
            }
            self.recompute_champ_select(g);
            // Mid-game: new advice, and the win chance so far stays on the graph.
            if let Some(raw) = g.live_raw.take() {
                self.set_live(g, Some(raw));
            }
        });
        if let Some(n) = emit_names {
            let _ = app.emit("champions", n);
        }
        let _ = app.emit("icons", stats.icons());
    }

    /// Keep the current provider but tell the UI why the bundle didn't load.
    pub fn set_bundle_error(&self, app: &AppHandle, err: &str) {
        let mut info = self.stats().info();
        info.source = format!("{} — bundle not loaded: {err}", info.source);
        self.update(app, |g| g.snapshot.bundle = Some(info));
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().unwrap().snapshot.clone()
    }

    /// Apply a change and push the new snapshot to the UI.
    pub fn update(&self, app: &AppHandle, f: impl FnOnce(&mut Inner)) {
        self.update_if(app, |g| {
            f(g);
            true
        });
    }

    /// Same, but only push when `f` says something the UI shows has changed.
    pub fn update_if(&self, app: &AppHandle, f: impl FnOnce(&mut Inner) -> bool) {
        let snap = {
            let mut g = self.inner.lock().unwrap();
            f(&mut g).then(|| g.snapshot.clone())
        };
        if let Some(snap) = snap {
            let _ = app.emit("state", snap);
        }
    }

    fn view(g: &Inner) -> Option<ChampSelectView> {
        let mut v = ChampSelectView::from_session(g.session.as_ref()?, &g.summoner, &g.snapshot.party);
        v.seat_duo(&g.duo_accounts);
        Some(v)
    }

    /// After a session, party or summoner change: recompute the champ-select view and its advice
    /// if anything in the view changed (the client also sends an event for every timer tick).
    /// Returns whether it did.
    pub fn refresh_champ_select(&self, g: &mut Inner) -> bool {
        let view = Self::view(g);
        if view.is_none() {
            // Also when the client went away during champ select and came back after it.
            g.lock_imported = 0;
            g.loadout_choice = None;
        }
        if view == g.snapshot.champ_select {
            return false;
        }
        self.apply_view(g, view);
        true
    }

    /// Recompute the advice even for the same draft (new data, weights or pool).
    pub fn recompute_champ_select(&self, g: &mut Inner) {
        let view = Self::view(g);
        self.apply_view(g, view);
    }

    fn apply_view(&self, g: &mut Inner, view: Option<ChampSelectView>) {
        match &view {
            Some(v) => {
                let t = std::time::Instant::now();
                g.snapshot.draft = v.on_rift.then(|| self.stats().draft_advice(v));
                g.snapshot.draft_ms = t.elapsed().as_secs_f64() * 1000.0;
            }
            None => {
                g.snapshot.draft = None;
                g.lock_imported = 0;
                g.loadout_choice = None;
            }
        }
        g.snapshot.champ_select = view;
    }

    /// New Live Client payload (or None when the game ends): sanitize it for
    /// the UI, run the in-game model and extend the trend line.
    pub fn set_live(&self, g: &mut Inner, raw: Option<AllGameData>) {
        let Some(raw) = raw else {
            if let (Some(view), Some(advice)) = (g.snapshot.live.take(), g.snapshot.live_advice.take()) {
                let win = g.live_raw.as_ref().and_then(|r| {
                    r.events.events.iter().rev().find(|e| e.event_name == "GameEnd").and_then(|e| match e.result.as_str() {
                        "Win" => Some(true),
                        "Lose" => Some(false),
                        _ => None,
                    })
                });
                let ended_at = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as i64)
                    .unwrap_or(0);
                g.snapshot.last_game = Some(PostGame { view, advice, win, match_id: None, ended_at });
            }
            g.snapshot.live = None;
            g.snapshot.live_advice = None;
            g.live_raw = None;
            g.trend.clear();
            return;
        };
        let view = LiveGameView::from_data(&raw, &g.snapshot.party);
        let mut advice = self.stats().live_advice(&raw, &view);
        let minute = raw.game_data.game_time / 60.0;
        if g.trend.last().is_some_and(|p| minute < p[0]) {
            g.trend.clear(); // new game or replayed data
        }
        if let Some(p) = advice.win_prob {
            if g.trend.last().is_none_or(|last| minute - last[0] >= TREND_STEP_MIN) {
                g.trend.push([minute, p]);
            }
        }
        advice.trend = g.trend.clone();
        g.snapshot.live = Some(view);
        g.snapshot.live_advice = Some(advice);
        g.live_raw = Some(raw);
    }

    pub fn set_summoner(&self, g: &mut Inner, s: CurrentSummoner) {
        // Another account logged in: the party kept from the last session isn't theirs.
        if !s.puuid.is_empty() && !g.summoner.puuid.is_empty() && s.puuid != g.summoner.puuid {
            g.snapshot.party = Party::default();
        }
        g.snapshot.me = (!s.game_name.is_empty()).then(|| s.riot_id());
        g.snapshot.me_level = s.summoner_level;
        // Re-flag `is_me` in the party now that we know our PUUID.
        for m in &mut g.snapshot.party.members {
            m.is_me = !s.puuid.is_empty() && m.puuid == s.puuid;
        }
        g.summoner = s;
        self.refresh_champ_select(g);
    }

    /// The League client went away: forget what came from it (connection, phase, champ
    /// select) and keep the rest. The game itself can still be running (the client closes
    /// during games when "Close client during game" is on), so the live view, its trend and
    /// the party stay, as do the bundle, plant and share state.
    pub fn reset_lcu(&self, g: &mut Inner) {
        g.snapshot.lcu_connected = false;
        g.snapshot.me = None;
        g.snapshot.me_level = 0;
        g.snapshot.phase = String::new();
        g.snapshot.game_patch = None;
        g.snapshot.champ_select = None;
        g.snapshot.draft = None;
        // The summoner's puuid stays, so a different account logging in can be told apart.
        g.summoner = CurrentSummoner { puuid: std::mem::take(&mut g.summoner.puuid), ..Default::default() };
        g.session = None;
        // The UI starts its draft choices over when champ select comes back.
        g.loadout_choice = None;
        g.lcu = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn losing_the_client_keeps_the_running_game() {
        let st = AppState::new(Arc::new(crate::stats::MockStats { bundle_dir: String::new() }));
        let mut g = Inner::default();
        g.snapshot.lcu_connected = true;
        g.snapshot.phase = "InProgress".into();
        g.snapshot.me = Some("Me#EUW".into());
        g.snapshot.live = Some(LiveGameView::default());
        g.trend = vec![[1.0, 0.5]];
        g.snapshot.share_error = Some("x".into());
        st.reset_lcu(&mut g);
        assert!(!g.snapshot.lcu_connected);
        assert!(g.snapshot.phase.is_empty() && g.snapshot.me.is_none());
        assert!(g.snapshot.live.is_some(), "the game view survives the client closing");
        assert_eq!(g.trend.len(), 1);
        assert!(g.snapshot.share_error.is_some());
    }

    #[test]
    fn a_timer_tick_is_not_a_new_draft() {
        let st = AppState::new(Arc::new(crate::stats::MockStats { bundle_dir: String::new() }));
        let session: ChampSelectSession =
            serde_json::from_str(include_str!("../tests/fixtures/champ_select_session.json")).unwrap();
        let mut g = Inner { session: Some(session.clone()), ..Default::default() };
        assert!(st.refresh_champ_select(&mut g));
        assert!(g.snapshot.draft.is_some());
        g.session = Some(session.clone());
        assert!(!st.refresh_champ_select(&mut g), "same draft: nothing to push");
        let mut hovered = session.clone();
        hovered.my_team[0].champion_pick_intent = 1;
        hovered.my_team[0].champion_id = 0;
        g.session = Some(hovered);
        assert!(st.refresh_champ_select(&mut g));
        // ARAM: the view shows, without Summoner's Rift advice.
        g.session = Some(ChampSelectSession { bench_enabled: true, ..session });
        assert!(st.refresh_champ_select(&mut g));
        assert!(g.snapshot.champ_select.is_some() && g.snapshot.draft.is_none());
        g.session = None;
        assert!(st.refresh_champ_select(&mut g));
        // The client restarted after I locked: the next draft imports again.
        g.lock_imported = 238;
        st.reset_lcu(&mut g);
        assert!(!st.refresh_champ_select(&mut g));
        assert_eq!(g.lock_imported, 0);
    }

    #[test]
    fn another_account_drops_the_old_party() {
        use crate::lcu::model::PartyMember;
        let st = AppState::new(Arc::new(crate::stats::MockStats { bundle_dir: String::new() }));
        let me = |p: &str| CurrentSummoner { puuid: p.into(), game_name: "x".into(), ..Default::default() };
        let mut g = Inner::default();
        st.set_summoner(&mut g, me("a"));
        g.snapshot.party.members.push(PartyMember::default());
        st.reset_lcu(&mut g);
        st.set_summoner(&mut g, me("a"));
        assert_eq!(g.snapshot.party.members.len(), 1, "same account: party kept");
        st.reset_lcu(&mut g);
        st.set_summoner(&mut g, me("b"));
        assert!(g.snapshot.party.members.is_empty(), "other account: party dropped");
    }
}
