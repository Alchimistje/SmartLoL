//! Shared app state and the single `state` event the UI listens to.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::lcu::model::{
    ChampSelectSession, ChampSelectView, CurrentSummoner, LiveGameView, Party,
};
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
}

#[derive(Default)]
pub struct Inner {
    pub snapshot: Snapshot,
    pub summoner: CurrentSummoner,
    pub session: Option<ChampSelectSession>,
    pub champions: HashMap<i32, String>,
}

#[derive(Clone)]
pub struct AppState {
    pub inner: Arc<Mutex<Inner>>,
    pub stats: Arc<dyn StatsProvider>,
}

impl AppState {
    pub fn new(stats: Arc<dyn StatsProvider>) -> Self {
        let s = Self { inner: Default::default(), stats };
        s.inner.lock().unwrap().snapshot.bundle = Some(s.stats.info());
        s
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().unwrap().snapshot.clone()
    }

    /// Apply a change and push the new snapshot to the UI.
    pub fn update(&self, app: &AppHandle, f: impl FnOnce(&mut Inner)) {
        let snap = {
            let mut g = self.inner.lock().unwrap();
            f(&mut g);
            g.snapshot.clone()
        };
        let _ = app.emit("state", snap);
    }

    /// Recompute the champ-select view (after a session, party or summoner change).
    pub fn recompute_champ_select(&self, g: &mut Inner) {
        match &g.session {
            Some(s) => {
                let view = ChampSelectView::from_session(s, &g.summoner, &g.snapshot.party);
                g.snapshot.draft = Some(self.stats.draft_advice(&view));
                g.snapshot.champ_select = Some(view);
            }
            None => {
                g.snapshot.champ_select = None;
                g.snapshot.draft = None;
            }
        }
    }

    pub fn set_live(&self, g: &mut Inner, live: Option<LiveGameView>) {
        g.snapshot.live_advice = live.as_ref().map(|l| self.stats.live_advice(l));
        g.snapshot.live = live;
    }

    pub fn set_summoner(&self, g: &mut Inner, s: CurrentSummoner) {
        g.snapshot.me = (!s.game_name.is_empty()).then(|| s.riot_id());
        g.snapshot.me_level = s.summoner_level;
        // Re-flag `is_me` in the party now that we know our PUUID.
        for m in &mut g.snapshot.party.members {
            m.is_me = !s.puuid.is_empty() && m.puuid == s.puuid;
        }
        g.summoner = s;
        self.recompute_champ_select(g);
    }

    pub fn reset_lcu(&self, g: &mut Inner) {
        let bundle = g.snapshot.bundle.take();
        let champions = std::mem::take(&mut g.champions);
        *g = Inner::default();
        g.snapshot.bundle = bundle;
        g.champions = champions;
    }
}
