//! Reader for the M1 per-patch stats bundle (`<patch>.sqlite`, schema_version 1)
//! and the owner/duo profile (`profile.sqlite`).
//!
//! Everything is loaded into HashMaps on open, so a draft update is a handful
//! of map lookups (well under 10 ms). Always open a *local copy*: SQLite cannot
//! open files over SMB reliably (see `sync.rs`).

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Top,
    Jungle,
    Middle,
    Bottom,
    Utility,
}

impl Role {
    pub const ALL: [Role; 5] = [Role::Top, Role::Jungle, Role::Middle, Role::Bottom, Role::Utility];

    /// Accepts bundle (`TOP`) and LCU (`top`, `middle`, `utility`) spellings.
    pub fn parse(s: &str) -> Option<Role> {
        match s.to_ascii_uppercase().as_str() {
            "TOP" => Some(Role::Top),
            "JUNGLE" => Some(Role::Jungle),
            "MIDDLE" | "MID" => Some(Role::Middle),
            "BOTTOM" | "BOT" | "ADC" => Some(Role::Bottom),
            "UTILITY" | "SUPPORT" => Some(Role::Utility),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Role::Top => "TOP",
            Role::Jungle => "JUNGLE",
            Role::Middle => "MIDDLE",
            Role::Bottom => "BOTTOM",
            Role::Utility => "UTILITY",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChampRole {
    pub games: u32,
    pub wins: u32,
    pub pick_rate: f64,
    pub ban_rate: f64,
    pub win_rate: f64,
    pub strength: f64,
    pub blind_risk: f64,
    /// CS per minute over games of 20+ min (schema v3; None in older bundles).
    pub cs_min_p50: Option<f64>,
    pub cs_min_p75: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadoutRow {
    pub kind: String,
    pub option: String,
    pub games: u32,
    pub pick_rate: f64,
    pub win_rate: f64,
    pub wpa: f64,
    pub wpa_se: f64,
}

type PairKey = (i32, Role, i32, Role);

/// One `item_wpa` row (M3): WPA of buying `item_id` as the `slot`-th
/// completed item (0 = boots, 1..6 = nth legendary), measured against the
/// in-game model at the minute of purchase.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemWpa {
    pub item_id: i32,
    pub slot: u32,
    pub games: u32,
    pub wins: u32,
    pub wpa: f64,
    pub wpa_se: f64,
    pub avg_minute: f64,
    /// Win probability just before buying (schema v9; None in older bundles).
    pub avg_p: Option<f64>,
}

/// Item WPA by how the game stood at the purchase (schema v9): behind, even, ahead.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StateWpa {
    /// (wpa, games) per state; None = too few games.
    pub behind: Option<(f64, u32)>,
    pub even: Option<(f64, u32)>,
    pub ahead: Option<(f64, u32)>,
}

#[derive(Debug, Default)]
pub struct Bundle {
    pub schema_version: i64,
    pub patch: String,
    pub ddragon_version: String,
    pub games: u32,
    pub built_ts: i64,
    pub side: f64,
    pub pair_scale: f64,
    pub champions: HashMap<i32, String>,
    /// Data Dragon champion keys (`MonkeyKing` for Wukong), for icon URLs.
    pub champ_keys: HashMap<i32, String>,
    /// Data Dragon class tags per champion (Mage, Marksman, Tank…).
    pub tags: HashMap<i32, Vec<String>>,
    pub champ_role: HashMap<(i32, Role), ChampRole>,
    /// Mean strength of a pick per role, already taken off `ChampRole::strength`.
    pub role_strength: HashMap<Role, f64>,
    /// Roles per champion, most-played first.
    pub roles_of: HashMap<i32, Vec<Role>>,
    pub synergy: HashMap<PairKey, f64>,
    pub counter: HashMap<PairKey, f64>,
    pub loadout: HashMap<(i32, Role), Vec<LoadoutRow>>,
    /// Options picked clearly more against one lane opponent, by (champion, role, opponent) (schema v10).
    pub loadout_vs: HashMap<(i32, Role, i32), Vec<crate::vs::VsRow>>,
    /// What follows a first item, by (champion, role, first item; 0 = any) (schema v11).
    pub build_path: HashMap<(i32, Role, i32), Vec<crate::buildpath::PathRow>>,
    /// In-game win model (schema v2+). `None` for v1 bundles.
    pub ingame: Option<crate::ingame::TreeModel>,
    /// Item WPA by (champion, role) (schema v2+).
    pub item_wpa: HashMap<(i32, Role), Vec<ItemWpa>>,
    /// (champion, role) -> (item, slot) -> WPA when behind / even / ahead (schema v9).
    pub item_wpa_state: HashMap<(i32, Role), HashMap<(i32, u32), StateWpa>>,
    /// Item ids seen as boots (slot 0) / completed legendaries (slot ≥ 1).
    pub boot_ids: std::collections::HashSet<i32>,
    pub legendary_ids: std::collections::HashSet<i32>,
    /// Items of which only one per group can be owned (see `exclusive`).
    pub item_groups: Vec<std::collections::HashSet<i32>>,
    /// Item WPA per enemy-comp flag (schema v4).
    pub item_wpa_ctx: HashMap<(i32, Role), Vec<crate::comp::ItemWpaCtx>>,
    /// Enemy-comp flag rules from meta `enemy_ctx` (schema v4).
    pub ctx_rules: crate::comp::CtxRules,
    /// Champion comp profiles by (champion, role) (schema v5).
    pub profiles: HashMap<(i32, Role), crate::teamcomp::ChampProfile>,
    /// Comp win model: feature -> (log-odds coefficient, standard error) (schema v5).
    pub comp_coefs: HashMap<String, (f64, f64)>,
    /// Chance a typical pick per role is AP / AD / frontline / ranged (derived on load).
    pub role_priors: HashMap<Role, [f64; 4]>,
    /// Econ / snowball per (champion, role) (schema v6).
    pub econ: HashMap<(i32, Role), crate::lanes::Econ>,
    /// Lane differences vs anyone, and per opponent (schema v6).
    pub lane_champ: HashMap<(i32, Role), crate::lanes::LaneStat>,
    pub lane_matchup: HashMap<(i32, Role, i32), crate::lanes::LaneStat>,
    /// Gold difference to the lane opponent by minute, per (champion, role, enemy; 0 = anyone):
    /// (minute, games, gd), minute ascending (schema v8).
    pub lane_curve: HashMap<(i32, Role, i32), Vec<(i32, u32, f64)>>,
    /// Lane-phase kills between the laners, per (champion, role, enemy; 0 = anyone) (schema v8).
    pub lane_fight: HashMap<(i32, Role, i32), crate::matchup::Fight>,
    /// The same kills split over the three lane phases (`plan.rs`); empty in older bundles.
    pub lane_phase: HashMap<(i32, Role, i32), [crate::plan::PhaseKills; 3]>,
    /// Shrunk win-rate deviation (log-odds) per game-length bucket (schema v6).
    pub curve: crate::lanes::CurveMap,
    pub curve_labels: Vec<String>,
    /// Form benchmarks per (champion, role, metric) (schema v7), plus a per-role fallback.
    pub bench: HashMap<(i32, Role, String), crate::form::Bench>,
    pub bench_role: HashMap<(Role, String), crate::form::Bench>,
}

pub const MIN_SCHEMA: i64 = 1;
/// Newest schema this client was written against.
pub const KNOWN_SCHEMA: i64 = 11;

impl Bundle {
    pub fn open(path: &Path) -> rusqlite::Result<Bundle> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let mut b = Bundle { pair_scale: 1.0, ..Default::default() };

        let mut meta: HashMap<String, String> = HashMap::new();
        {
            let mut st = db.prepare("SELECT key, value FROM meta")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (k, v) = row?;
                meta.insert(k, v);
            }
        }
        // Schema changes are additive so far (v2 added ingame_model + item_wpa),
        // so any version >= 1 is read; the queries below fail if a required
        // table or column ever disappears.
        let schema: i64 = meta.get("schema_version").and_then(|v| v.parse().ok()).unwrap_or(0);
        if schema < MIN_SCHEMA {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "unsupported bundle schema_version {schema} (client needs >= {MIN_SCHEMA})"
            )));
        }
        if schema > KNOWN_SCHEMA {
            log::warn!("bundle schema_version {schema} is newer than {KNOWN_SCHEMA}; reading the known tables");
        }
        b.schema_version = schema;
        b.patch = meta.get("patch").cloned().unwrap_or_default();
        b.ddragon_version = meta.get("ddragon_version").cloned().unwrap_or_default();
        b.games = meta.get("games").and_then(|v| v.parse().ok()).unwrap_or(0);
        b.built_ts = meta.get("built_ts").and_then(|v| v.parse().ok()).unwrap_or(0);
        if let Some(rules) = meta.get("enemy_ctx").and_then(|v| serde_json::from_str(v).ok()) {
            b.ctx_rules = rules;
        }
        b.item_groups = crate::exclusive::groups(meta.get("item_groups").map(String::as_str));
        let lanes_meta: Option<serde_json::Value> = meta.get("lanes").and_then(|v| serde_json::from_str(v).ok());
        b.curve_labels = crate::lanes::bucket_labels(lanes_meta.as_ref());

        {
            let mut st = db.prepare("SELECT key, value FROM model")?;
            let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
            for row in rows {
                match row? {
                    (k, v) if k == "side" => b.side = v,
                    (k, v) if k == "pair_scale" => b.pair_scale = v,
                    _ => {}
                }
            }
        }
        {
            let mut st = db.prepare("SELECT champion_id, name, tags, key FROM champions")?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                    r.get::<_, Option<String>>(3)?,
                ))
            })?;
            for row in rows {
                let (id, name, tags, key) = row?;
                b.champions.insert(id, name.unwrap_or_default());
                if let Some(key) = key.filter(|k| !k.is_empty()) {
                    b.champ_keys.insert(id, key);
                }
                let tags: Vec<String> =
                    tags.unwrap_or_default().split(',').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
                if !tags.is_empty() {
                    b.tags.insert(id, tags);
                }
            }
        }
        {
            let mut st = db.prepare(
                "SELECT champion_id, role, games, wins, pick_rate, ban_rate, win_rate, strength, blind_risk FROM champ_role",
            )?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, String>(1)?,
                    ChampRole {
                        games: r.get::<_, Option<u32>>(2)?.unwrap_or(0),
                        wins: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                        pick_rate: r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                        ban_rate: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                        win_rate: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                        strength: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                        blind_risk: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                        cs_min_p50: None,
                        cs_min_p75: None,
                    },
                ))
            })?;
            for row in rows {
                let (id, role, cr) = row?;
                if let Some(role) = Role::parse(&role) {
                    b.champ_role.insert((id, role), cr);
                }
            }
        }
        // v3: optional CS benchmark columns.
        if let Ok(mut st) = db.prepare("SELECT champion_id, role, cs_min_p50, cs_min_p75 FROM champ_role") {
            let rows = st.query_map([], |r| {
                Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<f64>>(2)?, r.get::<_, Option<f64>>(3)?))
            });
            if let Ok(rows) = rows {
                for (id, role, p50, p75) in rows.flatten() {
                    if let Some(cr) = Role::parse(&role).and_then(|role| b.champ_role.get_mut(&(id, role))) {
                        cr.cs_min_p50 = p50;
                        cr.cs_min_p75 = p75;
                    }
                }
            }
        }
        b.centre_strengths();
        let mut roles: HashMap<i32, Vec<(u32, Role)>> = HashMap::new();
        for ((id, role), cr) in &b.champ_role {
            roles.entry(*id).or_default().push((cr.games, *role));
        }
        for (id, mut v) in roles {
            v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            b.roles_of.insert(id, v.into_iter().map(|(_, r)| r).collect());
        }

        b.synergy = load_pairs(&db, "SELECT champion_id, role, ally_id, ally_role, delta FROM synergy")?;
        b.counter = load_pairs(&db, "SELECT champion_id, role, enemy_id, enemy_role, delta FROM counter")?;

        {
            let mut st = db.prepare(
                "SELECT champion_id, role, kind, option, games, pick_rate, win_rate, wpa, wpa_se FROM loadout",
            )?;
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, String>(1)?,
                    LoadoutRow {
                        kind: r.get(2)?,
                        option: r.get(3)?,
                        games: r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                        pick_rate: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                        win_rate: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                        wpa: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                        wpa_se: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                    },
                ))
            })?;
            for row in rows {
                let (id, role, lr) = row?;
                if let Some(role) = Role::parse(&role) {
                    b.loadout.entry((id, role)).or_default().push(lr);
                }
            }
        }
        b.load_v2(&db);
        b.load_v6(&db);
        b.load_v7(&db);
        b.role_priors = crate::teamcomp::role_priors(&b);
        Ok(b)
    }

    /// Optional schema-v6 lane tables; missing tables leave the lane features off.
    /// Optional schema-v7 form benchmarks; missing table leaves the account analysis without them.
    fn load_v7(&mut self, db: &Connection) {
        let Ok(mut st) = db.prepare("SELECT champion_id, role, metric, games, avg, sd FROM champ_bench") else {
            return;
        };
        let Ok(it) = st.query_map([], |r| {
            Ok((
                r.get::<_, i32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                crate::form::Bench {
                    games: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                    avg: r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                    sd: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                },
            ))
        }) else {
            return;
        };
        for (c, role, metric, bench) in it.flatten() {
            if let Some(role) = Role::parse(&role) {
                self.bench.insert((c, role, metric), bench);
            }
        }
        self.bench_role = crate::form::role_fallback(&self.bench);
    }

    fn load_v6(&mut self, db: &Connection) {
        if let Ok(mut st) =
            db.prepare("SELECT champion_id, role, games, behind, ahead, econ_pp, snowball_pp FROM champ_econ")
        {
            if let Ok(it) = st.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, String>(1)?,
                    crate::lanes::Econ {
                        games: r.get::<_, Option<u32>>(2)?.unwrap_or(0),
                        behind: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                        ahead: r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                        econ_pp: r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                        snowball_pp: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                    },
                ))
            }) {
                for (c, role, e) in it.flatten() {
                    if let Some(role) = Role::parse(&role) {
                        self.econ.insert((c, role), e);
                    }
                }
            }
        }
        let lane = |r: &rusqlite::Row, at: usize, gd10: bool| -> rusqlite::Result<crate::lanes::LaneStat> {
            let f = |i: usize| -> rusqlite::Result<f64> { Ok(r.get::<_, Option<f64>>(i)?.unwrap_or(0.0)) };
            let o = if gd10 { 1 } else { 0 };
            Ok(crate::lanes::LaneStat {
                games: r.get::<_, Option<u32>>(at)?.unwrap_or(0),
                gd10: if gd10 { f(at + 1)? } else { 0.0 },
                gd15: f(at + 1 + o)?,
                xpd15: f(at + 2 + o)?,
                csd15: f(at + 3 + o)?,
                ahead15: f(at + 4 + o)?,
            })
        };
        if let Ok(mut st) =
            db.prepare("SELECT champion_id, role, games, gd10, gd15, xpd15, csd15, ahead15 FROM lane_champ")
        {
            if let Ok(it) = st.query_map([], |r| Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?, lane(r, 2, true)?))) {
                for (c, role, l) in it.flatten() {
                    if let Some(role) = Role::parse(&role) {
                        self.lane_champ.insert((c, role), l);
                    }
                }
            }
        }
        if let Ok(mut st) = db
            .prepare("SELECT champion_id, role, enemy_id, games, gd15, xpd15, csd15, ahead15 FROM lane_matchup")
        {
            if let Ok(it) = st.query_map([], |r| {
                Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, i32>(2)?, lane(r, 3, false)?))
            }) {
                for (c, role, e, l) in it.flatten() {
                    if let Some(role) = Role::parse(&role) {
                        self.lane_matchup.insert((c, role, e), l);
                    }
                }
            }
        }
        if let Ok(mut st) =
            db.prepare("SELECT champion_id, role, enemy_id, minute, games, gd FROM lane_curve ORDER BY minute")
        {
            if let Ok(it) = st.query_map([], |r| {
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i32>(2)?,
                    r.get::<_, i32>(3)?,
                    r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                    r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                ))
            }) {
                for (c, role, e, m, n, gd) in it.flatten() {
                    if let Some(role) = Role::parse(&role) {
                        self.lane_curve.entry((c, role, e)).or_default().push((m, n, gd));
                    }
                }
            }
        }
        if let Ok(mut st) = db.prepare(
            "SELECT champion_id, role, enemy_id, games, kill_first, death_first, solo_kills, solo_deaths, first_blood, first_blood_died FROM lane_fight",
        ) {
            if let Ok(it) = st.query_map([], |r| {
                let f = |i: usize| -> rusqlite::Result<f64> { Ok(r.get::<_, Option<f64>>(i)?.unwrap_or(0.0)) };
                Ok((
                    r.get::<_, i32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i32>(2)?,
                    crate::matchup::Fight {
                        games: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                        kill_first: f(4)?,
                        death_first: f(5)?,
                        solo_kills: f(6)?,
                        solo_deaths: f(7)?,
                        first_blood: f(8)?,
                        first_blood_died: f(9)?,
                    },
                ))
            }) {
                for (c, role, e, fight) in it.flatten() {
                    if let Some(role) = Role::parse(&role) {
                        self.lane_fight.insert((c, role, e), fight);
                    }
                }
            }
        }
        if let Ok(mut st) = db.prepare("SELECT champion_id, role, enemy_id, phase, games, kills, deaths FROM lane_phase") {
            if let Ok(it) = st.query_map([], |r| {
                let kills = crate::plan::PhaseKills { games: r.get(4)?, kills: r.get(5)?, deaths: r.get(6)? };
                Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, i32>(2)?, r.get::<_, u32>(3)? as usize, kills))
            }) {
                for (c, role, e, i, kills) in it.flatten() {
                    if let (Some(role), true) = (Role::parse(&role), i < 3) {
                        self.lane_phase.entry((c, role, e)).or_default()[i] = kills;
                    }
                }
            }
        }
        if let Ok(mut st) = db.prepare("SELECT champion_id, role, bucket, dev FROM champ_curve") {
            if let Ok(it) = st.query_map([], |r| {
                Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<f64>>(3)?))
            }) {
                let n = self.curve_labels.len();
                for (c, role, bucket, dev) in it.flatten() {
                    let (Some(role), Ok(i)) = (Role::parse(&role), usize::try_from(bucket)) else { continue };
                    if i < n {
                        self.curve.entry((c, role)).or_insert_with(|| vec![0.0; n])[i] = dev.unwrap_or(0.0);
                    }
                }
            }
        }
    }

    /// Optional schema-v2 tables. Missing or broken tables leave the M3
    /// features off instead of failing the whole bundle.
    fn load_v2(&mut self, db: &Connection) {
        let has = |t: &str| {
            db.query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1", [t], |r| r.get::<_, i64>(0))
                .unwrap_or(0)
                > 0
        };
        if has("ingame_model") {
            let model: Option<String> = db
                .query_row("SELECT value FROM ingame_model WHERE key='model'", [], |r| r.get(0))
                .ok();
            match model.map(|m| crate::ingame::TreeModel::from_json(&m)) {
                Some(Ok(m)) => self.ingame = Some(m),
                Some(Err(e)) => log::warn!("ingame_model unusable: {e}"),
                None => {}
            }
        }
        if has("item_wpa") {
            let v9 = db.prepare("SELECT avg_p FROM item_wpa LIMIT 0").is_ok();
            let rows = db.prepare(&format!(
                "SELECT champion_id, role, item_id, slot, games, wins, wpa, wpa_se, avg_minute, {} FROM item_wpa",
                if v9 { "avg_p" } else { "NULL" }
            ));
            if let Ok(mut st) = rows {
                let it = st.query_map([], |r| {
                    Ok((
                        r.get::<_, i32>(0)?,
                        r.get::<_, String>(1)?,
                        ItemWpa {
                            item_id: r.get(2)?,
                            slot: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                            games: r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                            wins: r.get::<_, Option<u32>>(5)?.unwrap_or(0),
                            wpa: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                            wpa_se: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                            avg_minute: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                            avg_p: r.get(9)?,
                        },
                    ))
                });
                if let Ok(it) = it {
                    for (champ, role, w) in it.flatten() {
                        if w.slot == 0 {
                            self.boot_ids.insert(w.item_id);
                        } else {
                            self.legendary_ids.insert(w.item_id);
                        }
                        if let Some(role) = Role::parse(&role) {
                            self.item_wpa.entry((champ, role)).or_default().push(w);
                        }
                    }
                }
            }
        }
        if has("loadout_vs") {
            if let Ok(mut st) = db.prepare("SELECT champion_id, role, enemy_id, kind, option, games, share, usual_share FROM loadout_vs") {
                let it = st.query_map([], |r| {
                    Ok((
                        (r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, i32>(2)?),
                        crate::vs::VsRow {
                            kind: r.get(3)?,
                            option: r.get(4)?,
                            games: r.get(5)?,
                            share: r.get(6)?,
                            usual_share: r.get(7)?,
                        },
                    ))
                });
                if let Ok(it) = it {
                    for ((champ, role, enemy), row) in it.flatten() {
                        if let Some(role) = Role::parse(&role) {
                            self.loadout_vs.entry((champ, role, enemy)).or_default().push(row);
                        }
                    }
                }
            }
        }
        if has("build_path") {
            if let Ok(mut st) = db.prepare("SELECT champion_id, role, first_item, kind, option, games, share, wpa, wpa_se FROM build_path") {
                let it = st.query_map([], |r| {
                    Ok((
                        (r.get::<_, i32>(0)?, r.get::<_, String>(1)?, r.get::<_, i32>(2)?),
                        crate::buildpath::PathRow {
                            kind: r.get(3)?,
                            option: r.get(4)?,
                            games: r.get(5)?,
                            share: r.get(6)?,
                            wpa: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                            wpa_se: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                        },
                    ))
                });
                if let Ok(it) = it {
                    for ((champ, role, first), row) in it.flatten() {
                        if let Some(role) = Role::parse(&role) {
                            self.build_path.entry((champ, role, first)).or_default().push(row);
                        }
                    }
                }
            }
        }
        if has("item_wpa_state") {
            if let Ok(mut st) = db.prepare("SELECT champion_id, role, item_id, slot, state, games, wpa FROM item_wpa_state") {
                let it = st.query_map([], |r| {
                    Ok((
                        r.get::<_, i32>(0)?,
                        r.get::<_, String>(1)?,
                        (r.get::<_, i32>(2)?, r.get::<_, u32>(3)?),
                        r.get::<_, String>(4)?,
                        (r.get::<_, Option<f64>>(6)?.unwrap_or(0.0), r.get::<_, Option<u32>>(5)?.unwrap_or(0)),
                    ))
                });
                if let Ok(it) = it {
                    for (champ, role, item, state, v) in it.flatten() {
                        let Some(role) = Role::parse(&role) else { continue };
                        let e = self.item_wpa_state.entry((champ, role)).or_default().entry(item).or_default();
                        match state.as_str() {
                            "behind" => e.behind = Some(v),
                            "even" => e.even = Some(v),
                            "ahead" => e.ahead = Some(v),
                            _ => {}
                        }
                    }
                }
            }
        }
        if has("champ_profile") {
            if let Ok(mut st) = db.prepare(
                "SELECT champion_id, role, games, dmg_class, frontline, ranged, scaling_pp, cc_per_min, taken_share, dmg_share FROM champ_profile",
            ) {
                let it = st.query_map([], |r| {
                    Ok((
                        r.get::<_, i32>(0)?,
                        r.get::<_, String>(1)?,
                        crate::teamcomp::ChampProfile {
                            games: r.get::<_, Option<u32>>(2)?.unwrap_or(0),
                            dmg_class: r.get::<_, Option<String>>(3)?.unwrap_or_else(|| "AD".into()),
                            frontline: r.get::<_, Option<i64>>(4)?.unwrap_or(0) != 0,
                            ranged: r.get::<_, Option<i64>>(5)?.unwrap_or(0) != 0,
                            scaling_pp: r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                            cc_per_min: r.get::<_, Option<f64>>(7)?,
                            taken_share: r.get::<_, Option<f64>>(8)?,
                            dmg_share: r.get::<_, Option<f64>>(9)?,
                        },
                    ))
                });
                if let Ok(it) = it {
                    for (champ, role, p) in it.flatten() {
                        if let Some(role) = Role::parse(&role) {
                            self.profiles.insert((champ, role), p);
                        }
                    }
                }
            }
        }
        if has("comp_model") {
            if let Ok(mut st) = db.prepare("SELECT feature, coef, se FROM comp_model") {
                if let Ok(it) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))) {
                    for (f, c, s) in it.flatten() {
                        self.comp_coefs.insert(f, (c, s));
                    }
                }
            }
        }
        if has("item_wpa_ctx") {
            if let Ok(mut st) =
                db.prepare("SELECT champion_id, role, item_id, slot, ctx, games, wins, wpa, wpa_se FROM item_wpa_ctx")
            {
                let it = st.query_map([], |r| {
                    Ok((
                        r.get::<_, i32>(0)?,
                        r.get::<_, String>(1)?,
                        crate::comp::ItemWpaCtx {
                            item_id: r.get(2)?,
                            slot: r.get::<_, Option<u32>>(3)?.unwrap_or(0),
                            ctx: r.get(4)?,
                            games: r.get::<_, Option<u32>>(5)?.unwrap_or(0),
                            wins: r.get::<_, Option<u32>>(6)?.unwrap_or(0),
                            wpa: r.get::<_, Option<f64>>(7)?.unwrap_or(0.0),
                            wpa_se: r.get::<_, Option<f64>>(8)?.unwrap_or(0.0),
                        },
                    ))
                });
                if let Ok(it) = it {
                    for (champ, role, w) in it.flatten() {
                        if let Some(role) = Role::parse(&role) {
                            self.item_wpa_ctx.entry((champ, role)).or_default().push(w);
                        }
                    }
                }
            }
        }
    }

    pub fn name(&self, champ: i32) -> String {
        self.champions.get(&champ).cloned().unwrap_or_else(|| format!("Champion {champ}"))
    }

    /// Draft-model strength against the average pick in that role (0 = average).
    pub fn strength(&self, champ: i32, role: Role) -> f64 {
        // No row: the model's own 0, which sits this far from the role's average.
        self.champ_role
            .get(&(champ, role))
            .map(|c| c.strength)
            .unwrap_or_else(|| -self.role_strength.get(&role).copied().unwrap_or(0.0))
    }

    /// The model's zero is not an average pick: a typical support sits well above it. Shift each
    /// role to its pick-rate weighted mean, so scores mean "against an average pick" and roles
    /// can be compared (ban list, picks without a role). Full 5v5 drafts don't change: both teams
    /// lose the same amount.
    fn centre_strengths(&mut self) {
        for role in Role::ALL {
            let (sum, w) = self
                .champ_role
                .iter()
                .filter(|((_, r), _)| *r == role)
                .fold((0.0, 0.0), |(s, w), (_, c)| (s + c.pick_rate * c.strength, w + c.pick_rate));
            if w > 0.0 {
                self.role_strength.insert(role, sum / w);
            }
        }
        for ((_, role), c) in &mut self.champ_role {
            c.strength -= self.role_strength.get(role).copied().unwrap_or(0.0);
        }
    }

    /// Synergy of an unordered ally pair. Stored in both directions; look up one.
    pub fn synergy(&self, a: i32, ar: Role, b: i32, br: Role) -> f64 {
        self.synergy
            .get(&(a, ar, b, br))
            .or_else(|| self.synergy.get(&(b, br, a, ar)))
            .copied()
            .unwrap_or(0.0)
    }

    /// Advantage of `a` (role `ar`) against enemy `e` (role `er`). Antisymmetric.
    pub fn counter(&self, a: i32, ar: Role, e: i32, er: Role) -> f64 {
        if let Some(d) = self.counter.get(&(a, ar, e, er)) {
            return *d;
        }
        self.counter.get(&(e, er, a, ar)).map(|d| -d).unwrap_or(0.0)
    }

    /// Most-played role of a champion in this bundle.
    pub fn main_role(&self, champ: i32) -> Option<Role> {
        self.roles_of.get(&champ).and_then(|v| v.first().copied())
    }
}

fn load_pairs(db: &Connection, sql: &str) -> rusqlite::Result<HashMap<PairKey, f64>> {
    let mut out = HashMap::new();
    let mut st = db.prepare(sql)?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, i32>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i32>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
        ))
    })?;
    for row in rows {
        let (a, ar, b, br, d) = row?;
        if let (Some(ar), Some(br)) = (Role::parse(&ar), Role::parse(&br)) {
            out.insert((a, ar, b, br), d);
        }
    }
    Ok(out)
}

/// Owner/duo profile (`profile.sqlite` from the plant): games, wins and mastery per
/// champion and role, which the client turns into the comfort and results terms.
#[derive(Debug, Default)]
pub struct Profile {
    pub schema_version: i64,
    pub built_ts: i64,
    /// (owner, champion_id, role or "ANY") -> plant comfort (fallback for old files)
    pub comfort: HashMap<(String, i32, String), f64>,
    /// (owner, champion_id, role or "ANY") -> experience
    pub exp: HashMap<(String, i32, String), Exp>,
    /// owner -> win rate over all their stored games (results are judged against it)
    pub avg_wr: HashMap<String, f64>,
    /// M5 champion pools (schema v2+), in (owner, role, rank) order.
    pub pool: Vec<PoolRow>,
    /// M5 patch alerts (schema v2+; empty until two patches exist).
    pub alerts: Vec<AlertRow>,
    /// My and my duo's games, one row per (match, owner), oldest first (schema v3).
    pub games: Vec<OwnGame>,
}

/// One own or duo game (profile `games` table).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnGame {
    pub match_id: String,
    /// "me" or "duo".
    pub owner: String,
    /// Epoch milliseconds.
    pub start_ts: i64,
    pub queue: i32,
    pub champion_id: i32,
    pub role: String,
    pub team: i32,
    pub win: bool,
    /// Lane opponent's champion (0 = unknown) (schema v4).
    pub opponent_id: i32,
    /// Gold difference to the lane opponent at 15 min; kills of / deaths to them before 14 min.
    /// `None` without a timeline (schema v4).
    pub gd15: Option<f64>,
    pub lane_kills: Option<u32>,
    pub lane_deaths: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Exp {
    pub games: u32,
    pub wins: u32,
    pub mastery: u64,
    /// Games in the last 30 days.
    pub recent: u32,
}

/// Comfort curve. Experience x (in games) = games in the role + `off_role` × games in other
/// roles + `mastery_weight` × mastery / `points_per_game`. Then, in win-probability points:
///   comfort = −penalty_pp · e^(−x / learn_games) + main_pp · ln(1 + x/25) / ln(1 + main_games/25)
/// (x capped at `main_games`), plus up to `recent_pp` for champions played in the last 30 days.
/// Defaults follow the usual shape of win rate vs games on a champion: a steep first ~15 games,
/// then a slow log-shaped climb to one-trick level, ~12 pp from first game to main.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ComfortCurve {
    pub penalty_pp: f64,
    pub learn_games: f64,
    pub main_pp: f64,
    pub main_games: f64,
    pub points_per_game: f64,
    pub mastery_weight: f64,
    pub off_role: f64,
    pub recent_pp: f64,
    /// Your results vs your own average: weight on the shrunk log-odds difference.
    pub results_weight: f64,
    /// Pseudo-games that pull your results towards your average.
    pub results_k: f64,
}

impl ComfortCurve {
    pub const DEFAULT: ComfortCurve = ComfortCurve {
        penalty_pp: 7.5,
        learn_games: 12.0,
        main_pp: 5.0,
        main_games: 400.0,
        points_per_game: 1000.0,
        mastery_weight: 0.75,
        off_role: 0.4,
        recent_pp: 1.0,
        results_weight: 0.5,
        results_k: 50.0,
    };

    /// Log-odds per win-probability point near 50%.
    const PP: f64 = 0.04;

    pub fn experience_term(&self, x: f64) -> f64 {
        let learn = self.learn_games.max(1.0);
        let cap = self.main_games.max(1.0);
        let climb = (1.0 + x.clamp(0.0, cap) / 25.0).ln() / (1.0 + cap / 25.0).ln();
        Self::PP * (-self.penalty_pp * (-x / learn).exp() + self.main_pp * climb)
    }

    pub fn recent_term(&self, recent_games: u32) -> f64 {
        Self::PP * self.recent_pp * (1.0 - (-(recent_games as f64) / 5.0).exp())
    }

    pub fn never_played(&self) -> f64 {
        -Self::PP * self.penalty_pp
    }
}

impl Default for ComfortCurve {
    fn default() -> Self {
        Self::DEFAULT
    }
}

fn logit(p: f64) -> f64 {
    let p = p.clamp(0.01, 0.99);
    (p / (1.0 - p)).ln()
}

#[derive(Debug, Clone, PartialEq)]
pub struct PoolRow {
    pub owner: String,
    pub role: Role,
    pub rank: u32,
    pub champion_id: i32,
    /// "played" or "learn".
    pub kind: String,
    pub gain_wp: f64,
    pub blind_wp: f64,
    /// Lane opponents this pick answers best (champion ids).
    pub covers: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AlertRow {
    pub owner: String,
    pub champion_id: i32,
    pub role: Role,
    /// "strength" or "best_<kind>".
    pub kind: String,
    pub old: String,
    pub new: String,
    pub delta_wp: Option<f64>,
    pub games: u32,
    pub old_patch: String,
    pub new_patch: String,
}

impl Profile {
    /// See me as duo and the other way round (the plant's point of view is my duo's).
    pub fn swap_owners(&mut self) {
        use crate::owners::flip;
        self.comfort = self.comfort.drain().map(|((o, c, r), v)| ((flip(&o), c, r), v)).collect();
        self.exp = self.exp.drain().map(|((o, c, r), v)| ((flip(&o), c, r), v)).collect();
        self.avg_wr = self.avg_wr.drain().map(|(o, v)| (flip(&o), v)).collect();
        for r in &mut self.pool {
            r.owner = flip(&r.owner);
        }
        self.pool.sort_by(|a, b| (a.owner.as_str(), a.role.as_str(), a.rank).cmp(&(b.owner.as_str(), b.role.as_str(), b.rank)));
        for r in &mut self.alerts {
            r.owner = flip(&r.owner);
        }
        for g in &mut self.games {
            g.owner = flip(&g.owner);
        }
    }

    pub fn open(path: &Path) -> rusqlite::Result<Profile> {
        let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
        let mut p = Profile::default();
        let mut st =
            db.prepare("SELECT owner, champion_id, role, comfort, games, wins, mastery_points, recent_games FROM champ")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i32>(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "ANY".into()),
                r.get::<_, Option<f64>>(3)?.unwrap_or(0.0),
                Exp {
                    games: r.get::<_, Option<u32>>(4)?.unwrap_or(0),
                    wins: r.get::<_, Option<u32>>(5)?.unwrap_or(0),
                    mastery: r.get::<_, Option<i64>>(6)?.unwrap_or(0).max(0) as u64,
                    recent: r.get::<_, Option<u32>>(7)?.unwrap_or(0),
                },
            ))
        })?;
        let mut totals: HashMap<String, (u32, u32)> = HashMap::new();
        for row in rows {
            let (owner, champ, role, c, e) = row?;
            let (owner, role) = (owner.to_ascii_lowercase(), role.to_ascii_uppercase());
            if role == "ANY" {
                let t = totals.entry(owner.clone()).or_default();
                t.0 += e.games;
                t.1 += e.wins;
            }
            p.comfort.insert((owner.clone(), champ, role.clone()), c);
            p.exp.insert((owner, champ, role), e);
        }
        drop(st);
        for (owner, (g, w)) in totals {
            if g >= 20 {
                p.avg_wr.insert(owner, w as f64 / g as f64);
            }
        }
        let meta = |k: &str| -> Option<i64> {
            db.query_row("SELECT value FROM meta WHERE key=?1", [k], |r| r.get::<_, String>(0)).ok()?.parse().ok()
        };
        p.schema_version = meta("schema_version").unwrap_or(1);
        p.built_ts = meta("built_ts").unwrap_or(0);
        p.load_v2(&db);
        Ok(p)
    }

    /// Optional v2 tables; missing tables or columns leave them empty.
    fn load_v2(&mut self, db: &Connection) {
        if let Ok(mut st) =
            db.prepare("SELECT owner, role, rank, champion_id, kind, gain_wp, blind_wp, covers FROM pool ORDER BY owner, role, rank")
        {
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<u32>>(2)?.unwrap_or(0),
                    r.get::<_, i32>(3)?,
                    r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    r.get::<_, Option<f64>>(5)?.unwrap_or(0.0),
                    r.get::<_, Option<f64>>(6)?.unwrap_or(0.0),
                    r.get::<_, Option<String>>(7)?.unwrap_or_default(),
                ))
            });
            if let Ok(rows) = rows {
                for (owner, role, rank, champion_id, kind, gain_wp, blind_wp, covers) in rows.flatten() {
                    let Some(role) = Role::parse(&role) else { continue };
                    let covers = serde_json::from_str::<Vec<i32>>(&covers).unwrap_or_default();
                    self.pool.push(PoolRow { owner, role, rank, champion_id, kind, gain_wp, blind_wp, covers });
                }
            }
        }
        if let Ok(mut st) = db.prepare(
            "SELECT owner, champion_id, role, kind, old, new, delta_wp, games, old_patch, new_patch FROM alerts",
        ) {
            let rows = st.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i32>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    r.get::<_, Option<f64>>(6)?,
                    r.get::<_, Option<u32>>(7)?.unwrap_or(0),
                    r.get::<_, Option<String>>(8)?.unwrap_or_default(),
                    r.get::<_, Option<String>>(9)?.unwrap_or_default(),
                ))
            });
            if let Ok(rows) = rows {
                for (owner, champion_id, role, kind, old, new, delta_wp, games, old_patch, new_patch) in rows.flatten() {
                    let Some(role) = Role::parse(&role) else { continue };
                    self.alerts.push(AlertRow { owner, champion_id, role, kind, old, new, delta_wp, games, old_patch, new_patch });
                }
            }
        }
        if let Ok(mut st) = db.prepare(
            if self.schema_version >= 4 {
                "SELECT match_id, owner, start_ts, queue, champion_id, role, team, win, opponent_id, gd15, lane_kills, lane_deaths FROM games ORDER BY start_ts, match_id"
            } else {
                "SELECT match_id, owner, start_ts, queue, champion_id, role, team, win, 0, NULL, NULL, NULL FROM games ORDER BY start_ts, match_id"
            },
        ) {
            let rows = st.query_map([], |r| {
                Ok(OwnGame {
                    match_id: r.get(0)?,
                    owner: r.get::<_, String>(1)?.to_ascii_lowercase(),
                    start_ts: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    queue: r.get::<_, Option<i32>>(3)?.unwrap_or(0),
                    champion_id: r.get::<_, Option<i32>>(4)?.unwrap_or(0),
                    role: r.get::<_, Option<String>>(5)?.unwrap_or_else(|| "UNKNOWN".into()).to_ascii_uppercase(),
                    team: r.get::<_, Option<i32>>(6)?.unwrap_or(0),
                    win: r.get::<_, Option<i64>>(7)?.unwrap_or(0) != 0,
                    opponent_id: r.get::<_, Option<i32>>(8)?.unwrap_or(0),
                    gd15: r.get::<_, Option<f64>>(9)?,
                    lane_kills: r.get::<_, Option<u32>>(10)?,
                    lane_deaths: r.get::<_, Option<u32>>(11)?,
                })
            });
            if let Ok(rows) = rows {
                self.games = rows.flatten().filter(|g| g.owner == "me" || g.owner == "duo").collect();
            }
        }
    }

    fn exp_of(&self, owner: &str, champ: i32, role: &str) -> Option<Exp> {
        self.exp.get(&(owner.to_string(), champ, role.to_string())).copied()
    }

    /// Experience on `champ` in `role` in games (see [`ComfortCurve`]). `None` without any row.
    pub fn experience_with(&self, c: &ComfortCurve, owner: &str, champ: i32, role: Role) -> Option<f64> {
        let in_role = self.exp_of(owner, champ, role.as_str());
        let any = self.exp_of(owner, champ, "ANY");
        if in_role.is_none() && any.is_none() {
            return None;
        }
        let rg = in_role.map_or(0, |e| e.games) as f64;
        let all = any.map_or(rg, |e| (e.games as f64).max(rg));
        let mastery = any.or(in_role).map_or(0, |e| e.mastery) as f64;
        Some(rg + c.off_role * (all - rg) + c.mastery_weight * mastery / c.points_per_game.max(1.0))
    }

    pub fn experience(&self, owner: &str, champ: i32, role: Role) -> Option<f64> {
        self.experience_with(&crate::draft::weights().curve, owner, champ, role)
    }

    /// Comfort term (log-odds) with curve `c`: experience plus recent play. Falls back to the
    /// plant's value for profiles without games/mastery columns. `None` without any row.
    pub fn comfort_with(&self, c: &ComfortCurve, owner: &str, champ: i32, role: Role) -> Option<f64> {
        if !self.exp.is_empty() {
            let x = self.experience_with(c, owner, champ, role)?;
            let recent = self.exp_of(owner, champ, "ANY").map_or(0, |e| e.recent);
            return Some(c.experience_term(x) + c.recent_term(recent));
        }
        self.comfort
            .get(&(owner.to_string(), champ, role.as_str().to_string()))
            .or_else(|| self.comfort.get(&(owner.to_string(), champ, "ANY".to_string())))
            .copied()
    }

    pub fn comfort(&self, owner: &str, champ: i32, role: Role) -> Option<f64> {
        self.comfort_with(&crate::draft::weights().curve, owner, champ, role)
    }

    /// How the owner does on this champion compared with their own average (log-odds),
    /// from the role's games if there are some, else all games; shrunk towards 0 for few games.
    pub fn results_with(&self, c: &ComfortCurve, owner: &str, champ: i32, role: Role) -> Option<f64> {
        let avg = *self.avg_wr.get(owner)?;
        let e = self
            .exp_of(owner, champ, role.as_str())
            .filter(|e| e.games >= 5)
            .or_else(|| self.exp_of(owner, champ, "ANY"))?;
        if e.games == 0 {
            return None;
        }
        let k = c.results_k.max(0.0);
        let wr = (e.wins as f64 + k * avg) / (e.games as f64 + k);
        Some(c.results_weight * (logit(wr) - logit(avg)))
    }

    pub fn results(&self, owner: &str, champ: i32, role: Role) -> Option<f64> {
        self.results_with(&crate::draft::weights().curve, owner, champ, role)
    }

    /// Owner's champions with any experience (champion ids), for previews.
    pub fn champions(&self, owner: &str) -> Vec<i32> {
        let mut v: Vec<i32> = self.exp.keys().filter(|k| k.0 == owner).map(|k| k.1).collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// Whether the owner has played `champ` in `role` itself (not only in other roles or modes).
    pub fn played_in(&self, owner: &str, champ: i32, role: Role) -> bool {
        if self.exp.is_empty() {
            return self.comfort.contains_key(&(owner.to_string(), champ, role.as_str().to_string()));
        }
        self.exp_of(owner, champ, role.as_str()).is_some_and(|e| e.games > 0)
    }

    /// Played enough to count as part of the pool: 3+ games in the role or a solid mastery.
    pub fn in_pool(&self, owner: &str, champ: i32, role: Role) -> bool {
        self.exp_of(owner, champ, role.as_str()).is_some_and(|e| e.games >= 3)
            || self.exp_of(owner, champ, "ANY").is_some_and(|e| e.mastery >= 50_000)
            || (self.exp.is_empty() && self.comfort(owner, champ, role).is_some_and(|c| c > -0.05))
    }
}
