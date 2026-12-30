//! Stats boundary: the UI-facing advice types, the `StatsProvider` trait, the
//! bundle-backed provider (`BundleStats`) and a `MockStats` fallback used
//! until a bundle has been synced. Every number carries its sample size.

use serde::Serialize;

use crate::bundle::{Bundle, Profile, Role};
use crate::ddragon::Names;
use crate::lcu::model::{AllGameData, ChampSelectView, LiveGameView};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleInfo {
    pub source: String,
    pub patch: String,
    pub is_mock: bool,
    pub games: u32,
    pub built_ts: i64,
    pub has_profile: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChampSuggestion {
    pub champion_id: i32,
    pub champion_name: String,
    pub role: String,
    /// Change in win probability, in percentage points.
    pub delta_wp: f64,
    pub sample_size: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LoadoutPick {
    pub kind: String,
    pub label: String,
    pub option: String,
    /// WPA in percentage points.
    pub wpa: f64,
    pub win_rate: f64,
    pub games: u32,
    /// Share of the kind's games (rune options: of the keystone; spells: of the pair). 0 = n/a.
    pub share: f64,
    /// Picked clearly more against my lane opponent.
    pub vs: Option<crate::vs::VsMark>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Loadout {
    pub champion_id: i32,
    pub champion_name: String,
    pub role: String,
    pub sample_size: u32,
    /// Best option per kind (runes, spells, start, skill_max, core, boots…).
    pub picks: Vec<LoadoutPick>,
    /// Best rune page per keystone, most played keystone first.
    pub rune_options: Vec<LoadoutPick>,
    /// Summoner spell pairs, most played first.
    pub spell_options: Vec<LoadoutPick>,
}

impl Loadout {
    /// The offered rune page with the keystone most played in a build branch.
    pub fn runes_for(&self, keystones: &[crate::buildpath::KeystoneShare]) -> Option<String> {
        keystones
            .iter()
            .find_map(|k| self.rune_options.iter().find(|o| crate::draft::keystone(&o.option) == Some(k.keystone)))
            .map(|o| o.option.clone())
    }

    /// Use the rune page / spell pair the user picked, if it is one of the offered options.
    pub fn with_choice(mut self, runes: Option<&str>, spells: Option<&str>) -> Self {
        for (kind, chosen, opts) in [("runes", runes, &self.rune_options), ("spells", spells, &self.spell_options)] {
            let Some(o) = chosen.and_then(|c| opts.iter().find(|o| o.option == c)).cloned() else { continue };
            match self.picks.iter_mut().find(|p| p.kind == kind) {
                Some(p) => *p = o,
                None => self.picks.push(o),
            }
        }
        self
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemSuggestion {
    pub item_id: i32,
    pub item_name: String,
    /// 0 = boots, 1..6 = nth completed legendary.
    pub slot: u32,
    /// WPA in percentage points, with its standard error.
    pub wpa: f64,
    pub wpa_se: f64,
    pub sample_size: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftAdvice {
    pub picks: Vec<ChampSuggestion>,
    /// My hovered/locked champion, scored even when `picks` leaves it out.
    pub my_pick: Option<ChampSuggestion>,
    pub bans: Vec<ChampSuggestion>,
    pub loadout: Option<Loadout>,
    /// Champion-only scout of the revealed enemy picks (M5).
    pub scout: Option<crate::m5::Scout>,
    /// Predicted lane of each revealed enemy champion.
    pub enemy_roles: Vec<RoleGuess>,
    /// Advice for my duo, when one is in my team.
    pub duo: Option<crate::duo::DuoAdvice>,
    /// Team comp read for both sides (schema v5 bundles).
    pub comp: Option<crate::teamcomp::CompRead>,
    /// Lane-by-lane forecast, ours vs theirs (schema v6 bundles; empty otherwise).
    pub lanes: Vec<crate::lanes::LaneRow>,
    /// Our win chance by game length (schema v6 bundles).
    pub curve: Option<crate::lanes::PowerCurve>,
    /// Branching item path for my champion (schema v2+ bundles with item WPA).
    pub build: Option<crate::buildpath::BuildPath>,
    /// How hard my champion's matchups are against the revealed enemies.
    pub difficulty: Option<Difficulty>,
}

/// Matchups only: what this enemy team does to my champion, whatever the rest of the draft is worth.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Difficulty {
    /// "hard", "tough", "even", "good" or "easy".
    pub level: String,
    /// Win-probability points of all my matchups together.
    pub pp: f64,
    /// The matchups that decide it, biggest first.
    pub because: Vec<MatchupPart>,
    /// Enemies still to be revealed.
    pub unknown: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MatchupPart {
    pub champion_id: i32,
    pub champion_name: String,
    /// My lane opponent (predicted).
    pub lane: bool,
    pub pp: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoleGuess {
    pub champion_id: i32,
    pub role: String,
    /// 0–1: share of plausible role assignments that put the champion there.
    pub prob: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveAdvice {
    /// My team's win probability (0–1) from the in-game model.
    pub win_prob: Option<f64>,
    /// (game minute, win probability) history for the trend line; filled by AppState.
    pub trend: Vec<[f64; 2]>,
    pub next_items: Vec<ItemSuggestion>,
    /// Branching item path tracked against my inventory.
    pub build: Option<crate::buildpath::BuildPath>,
    /// Short, neutral focus prompts (never play calls).
    pub focus: Vec<String>,
}

/// What the UI needs to build Data Dragon icon URLs:
/// `https://ddragon.leagueoflegends.com/cdn/{version}/img/champion/{key}.png`.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct IconMap {
    pub version: String,
    /// champion id -> Data Dragon key
    pub by_id: std::collections::HashMap<i32, String>,
    /// lower-cased champion name -> Data Dragon key (the Live Client only gives names)
    pub by_name: std::collections::HashMap<String, String>,
    /// rune / rune style id -> icon path under `cdn/img/`
    pub runes: std::collections::HashMap<i32, String>,
    /// Rune trees with their rows, for drawing a page the way the client shows it.
    pub rune_trees: Vec<crate::ddragon::RuneTree>,
}

/// What the client needs from a stats source. Called on every champ-select
/// event, so it must be cheap (in-memory lookups only).
pub trait StatsProvider: Send + Sync {
    fn info(&self) -> BundleInfo;
    fn draft_advice(&self, cs: &ChampSelectView) -> DraftAdvice;
    /// `raw` is the unsanitized Live Client payload (model input only; names in
    /// it never leave the provider), `game` the sanitized view.
    fn live_advice(&self, raw: &AllGameData, game: &LiveGameView) -> LiveAdvice;
    /// Champion pools for me and my duo (profile v2).
    fn pool(&self) -> Vec<crate::m5::OwnerPool> {
        Vec::new()
    }
    /// Patch alerts for the newest patch in the profile (profile v2).
    fn patch_alerts(&self) -> Option<crate::m5::PatchAlerts> {
        None
    }
    /// My champions' comfort under `curve` in `role`, best first (settings preview).
    fn comfort_preview(&self, _curve: &crate::bundle::ComfortCurve, _role: crate::bundle::Role) -> Vec<ComfortRow> {
        Vec::new()
    }
    /// Numbers for the Haiku tips: champ select (`cs`) or queue (`queue` = champion, role).
    fn tips_context(&self, _cs: Option<&ChampSelectView>, _queue: Option<(i32, &str)>) -> Option<serde_json::Value> {
        None
    }
    /// Phase plan and tips context for the game being played, from its champions and lanes only.
    fn live_plan(&self, _raw: &AllGameData) -> Option<crate::plan::GamePlan> {
        None
    }
    fn live_tips_context(&self, _raw: &AllGameData) -> Option<serde_json::Value> {
        None
    }
    /// Draft state for the draft chat (None without a real bundle).
    fn chat_context(&self, _cs: &ChampSelectView, _advice: &DraftAdvice) -> Option<serde_json::Value> {
        None
    }
    /// Item name from Data Dragon (falls back to the id).
    fn item_name(&self, id: i32) -> String {
        format!("Item {id}")
    }
    /// Instant review from the client's match history game + timeline (None without a bundle).
    fn instant_review(
        &self,
        _game: &serde_json::Value,
        _timeline: &serde_json::Value,
        _who: &crate::instant::Who,
        _champ: &dyn Fn(i32) -> String,
    ) -> Option<crate::review::ReviewGame> {
        None
    }
    /// Champion names from the bundle (fallback when the LCU list is missing).
    fn champion_names(&self) -> std::collections::HashMap<i32, String> {
        Default::default()
    }
    /// Icon lookup for the UI (empty without a bundle).
    fn icons(&self) -> IconMap {
        IconMap::default()
    }
    /// Form benchmark for a champion-role (falls back to the role), schema v7.
    fn bench(&self, _champion_id: i32, _role: &str, _metric: &str) -> Option<crate::form::Bench> {
        None
    }
    /// How me and my duo do together (profile v3), over the last `days` days (None = all).
    fn duo_report(&self, days: Option<u32>) -> crate::together::DuoReport {
        crate::together::DuoReport { days, note: Some("No profile loaded yet.".into()), ..Default::default() }
    }
    /// One champion against one lane opponent (bundle v8, profile v4); 0 / None = defaults.
    fn matchup_report(&self, _owner: &str, _role: Option<Role>, _me: i32, _enemy: i32) -> crate::matchup::MatchupReport {
        crate::matchup::MatchupReport { note: Some("No stats bundle loaded yet.".into()), ..Default::default() }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComfortRow {
    pub champion_id: i32,
    pub champion_name: String,
    pub role_games: u32,
    pub all_games: u32,
    pub mastery: u64,
    pub recent_games: u32,
    pub experience: f64,
    /// Comfort and results in win-probability points (near 50%).
    pub comfort_pp: f64,
    pub results_pp: f64,
}

pub struct BundleStats {
    /// Shared: a new profile doesn't mean reading the whole bundle again.
    pub bundle: std::sync::Arc<Bundle>,
    pub profile: Option<Profile>,
    pub names: std::sync::Arc<Names>,
}

impl StatsProvider for BundleStats {
    fn info(&self) -> BundleInfo {
        BundleInfo {
            source: format!("patch {} bundle", self.bundle.patch),
            patch: self.bundle.patch.clone(),
            is_mock: false,
            games: self.bundle.games,
            built_ts: self.bundle.built_ts,
            has_profile: self.profile.is_some(),
        }
    }

    fn draft_advice(&self, cs: &ChampSelectView) -> DraftAdvice {
        crate::draft::draft(&self.bundle, self.profile.as_ref(), &self.names, cs)
    }

    fn chat_context(&self, cs: &ChampSelectView, advice: &DraftAdvice) -> Option<serde_json::Value> {
        Some(crate::chat::context(&self.bundle, cs, advice))
    }

    fn tips_context(&self, cs: Option<&ChampSelectView>, queue: Option<(i32, &str)>) -> Option<serde_json::Value> {
        let (b, p) = (&self.bundle, self.profile.as_ref());
        match (cs, queue) {
            (Some(cs), _) => crate::tips::champ_select_context(b, &self.names, p, cs),
            (None, Some((champ, role))) => {
                Some(crate::tips::queue_context(b, &self.names, p, champ, crate::bundle::Role::parse(role)?))
            }
            _ => None,
        }
    }

    fn live_plan(&self, raw: &AllGameData) -> Option<crate::plan::GamePlan> {
        if !raw.game_data.on_rift() {
            return None;
        }
        let ctx = crate::draft::DraftContext::from_live(&self.bundle, raw)?;
        crate::plan::game_plan(&self.bundle, &self.names, &ctx, raw.game_data.game_mode.eq_ignore_ascii_case("CLASSIC"))
    }

    fn live_tips_context(&self, raw: &AllGameData) -> Option<serde_json::Value> {
        if !raw.game_data.on_rift() {
            return None;
        }
        let ctx = crate::draft::DraftContext::from_live(&self.bundle, raw)?;
        crate::tips::draft_context(&self.bundle, &self.names, self.profile.as_ref(), &ctx)
    }

    fn instant_review(
        &self,
        game: &serde_json::Value,
        timeline: &serde_json::Value,
        who: &crate::instant::Who,
        champ: &dyn Fn(i32) -> String,
    ) -> Option<crate::review::ReviewGame> {
        crate::instant::build(&self.bundle, game, timeline, who, champ)
    }

    fn live_advice(&self, raw: &AllGameData, _game: &LiveGameView) -> LiveAdvice {
        // Model, builds and CS numbers all come from Summoner's Rift.
        if !raw.game_data.on_rift() {
            return LiveAdvice::default();
        }
        LiveAdvice {
            win_prob: crate::ingame::my_win_prob(&self.bundle, &self.names, raw),
            trend: Vec::new(),
            next_items: crate::draft::next_items(&self.bundle, &self.names, raw),
            build: crate::draft::live_build(&self.bundle, &self.names, raw),
            focus: {
                let mut f = crate::ingame::focus_prompts(raw);
                if let Some(cs) = crate::ingame::cs_prompt(&self.bundle, raw) {
                    // Before the "Dead:" line, after tilt prompts.
                    let at = f.iter().position(|l| l.starts_with("Dead:")).unwrap_or(f.len());
                    f.insert(at, cs);
                }
                f
            },
        }
    }

    fn champion_names(&self) -> std::collections::HashMap<i32, String> {
        self.bundle.champions.clone()
    }
    fn bench(&self, champion_id: i32, role: &str, metric: &str) -> Option<crate::form::Bench> {
        let role = crate::bundle::Role::parse(role)?;
        let m = metric.to_string();
        self.bundle.bench.get(&(champion_id, role, m.clone())).or_else(|| self.bundle.bench_role.get(&(role, m))).cloned()
    }

    fn icons(&self) -> IconMap {
        let b = &self.bundle;
        let by_name = b
            .champ_keys
            .iter()
            .filter_map(|(id, key)| b.champions.get(id).map(|n| (n.to_lowercase(), key.clone())))
            .collect();
        IconMap {
            version: b.ddragon_version.clone(),
            by_id: b.champ_keys.clone(),
            by_name,
            runes: self.names.rune_icons.clone(),
            rune_trees: self.names.rune_trees.clone(),
        }
    }

    fn item_name(&self, id: i32) -> String {
        self.names.item(id)
    }

    fn duo_report(&self, days: Option<u32>) -> crate::together::DuoReport {
        let Some(p) = self.profile.as_ref() else {
            return crate::together::DuoReport { days, note: Some("No profile loaded yet.".into()), ..Default::default() };
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        crate::together::report(Some(&self.bundle), p, &|c| self.bundle.name(c), now, days)
    }

    fn matchup_report(&self, owner: &str, role: Option<Role>, me: i32, enemy: i32) -> crate::matchup::MatchupReport {
        crate::matchup::report(&self.bundle, self.profile.as_ref(), owner, role, me, enemy, &|c| self.bundle.name(c))
    }

    fn pool(&self) -> Vec<crate::m5::OwnerPool> {
        self.profile.as_ref().map(|p| crate::m5::pool_view(&self.bundle, p)).unwrap_or_default()
    }

    fn patch_alerts(&self) -> Option<crate::m5::PatchAlerts> {
        crate::m5::patch_alerts(&self.bundle, &self.names, self.profile.as_ref()?)
    }

    fn comfort_preview(&self, curve: &crate::bundle::ComfortCurve, role: crate::bundle::Role) -> Vec<ComfortRow> {
        let Some(p) = self.profile.as_ref() else { return Vec::new() };
        let pp = |l: f64| (l * 25.0 * 10.0).round() / 10.0;
        let mut rows: Vec<ComfortRow> = p
            .champions("me")
            .into_iter()
            .filter(|&c| crate::draft::playable(&self.bundle, Some(p), "me", c, role))
            .filter_map(|c| {
                let any = p.exp.get(&("me".to_string(), c, "ANY".to_string())).copied().unwrap_or_default();
                let inr = p.exp.get(&("me".to_string(), c, role.as_str().to_string())).copied().unwrap_or_default();
                Some(ComfortRow {
                    champion_id: c,
                    champion_name: self.bundle.name(c),
                    role_games: inr.games,
                    all_games: any.games.max(inr.games),
                    mastery: any.mastery.max(inr.mastery),
                    recent_games: any.recent,
                    experience: (p.experience_with(curve, "me", c, role)? * 10.0).round() / 10.0,
                    comfort_pp: pp(p.comfort_with(curve, "me", c, role)?),
                    results_pp: pp(p.results_with(curve, "me", c, role).unwrap_or(0.0)),
                })
            })
            .collect();
        rows.sort_by(|a, b| (b.comfort_pp + b.results_pp).total_cmp(&(a.comfort_pp + a.results_pp)));
        rows
    }
}

pub struct MockStats {
    pub bundle_dir: String,
}

const MOCK_POOL: &[(i32, &str)] = &[
    (86, "Garen"),
    (99, "Lux"),
    (222, "Jinx"),
    (64, "Lee Sin"),
    (412, "Thresh"),
    (157, "Yasuo"),
    (238, "Zed"),
    (51, "Caitlyn"),
    (25, "Morgana"),
    (122, "Darius"),
];

impl StatsProvider for MockStats {
    fn info(&self) -> BundleInfo {
        BundleInfo {
            source: format!("mock (no bundle synced yet from {})", self.bundle_dir),
            patch: "-".into(),
            is_mock: true,
            games: 0,
            built_ts: 0,
            has_profile: false,
        }
    }

    fn draft_advice(&self, cs: &ChampSelectView) -> DraftAdvice {
        let taken: Vec<i32> = cs
            .my_team
            .iter()
            .chain(cs.their_team.iter())
            .map(|s| s.champion_id)
            .chain(cs.my_bans.iter().copied())
            .chain(cs.their_bans.iter().copied())
            .collect();
        let free = MOCK_POOL.iter().filter(|(id, _)| !taken.contains(id));
        let mk = |i: usize, (id, name): &(i32, &str), base: f64, n: u32| ChampSuggestion {
            champion_id: *id,
            champion_name: name.to_string(),
            role: String::new(),
            delta_wp: base - i as f64 * 0.5,
            sample_size: n - i as u32 * 500,
            reason: "placeholder (mock data)".into(),
        };
        let picks = free.clone().take(3).enumerate().map(|(i, c)| mk(i, c, 2.4, 4200)).collect();
        let bans = free.skip(3).take(3).enumerate().map(|(i, c)| mk(i, c, 1.8, 9000)).collect();
        let me = cs.my_team.iter().find(|s| s.is_me);
        let loadout = me.and_then(|s| {
            let champ = if s.champion_id > 0 { s.champion_id } else { s.hover_champion_id };
            (champ > 0).then(|| Loadout {
                champion_id: champ,
                champion_name: String::new(),
                role: cs.my_role.to_uppercase(),
                sample_size: 1830,
                picks: [("runes", "Conqueror + Resolve"), ("spells", "Flash + Teleport"), ("core_path", "Item A → Item B → Item C")]
                    .into_iter()
                    .map(|(k, l)| LoadoutPick { kind: k.into(), label: l.into(), option: String::new(), wpa: 1.2, win_rate: 0.52, games: 900, share: 0.0, vs: None })
                    .collect(),
                rune_options: vec![],
                spell_options: vec![],
            })
        });
        DraftAdvice { picks, my_pick: None, bans, loadout, scout: None, enemy_roles: vec![], duo: None, comp: None, lanes: vec![], curve: None, build: None, difficulty: None }
    }

    fn live_advice(&self, raw: &AllGameData, _game: &LiveGameView) -> LiveAdvice {
        LiveAdvice {
            win_prob: None,
            trend: Vec::new(),
            next_items: vec![ItemSuggestion {
                item_id: 0,
                item_name: "Next item (mock)".into(),
                slot: 1,
                wpa: 0.9,
                wpa_se: 0.5,
                sample_size: 2400,
                reason: "placeholder (mock data)".into(),
            }],
            build: None,
            focus: crate::ingame::focus_prompts(raw),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::model::SlotView;

    #[test]
    fn mock_excludes_taken_champions() {
        let cs = ChampSelectView {
            my_team: vec![SlotView { cell_id: 0, champion_id: 86, is_me: true, ..Default::default() }],
            their_bans: vec![99],
            ..Default::default()
        };
        let a = MockStats { bundle_dir: String::new() }.draft_advice(&cs);
        assert_eq!(a.picks.len(), 3);
        assert!(a.picks.iter().chain(a.bans.iter()).all(|s| s.champion_id != 86 && s.champion_id != 99));
        assert_eq!(a.loadout.unwrap().champion_id, 86);
    }
}
