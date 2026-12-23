//! M4 post-game review: reads the plant's `review.sqlite` (local copy) and
//! turns it into UI views. Contains only my and my duo's games ("me"/"duo"
//! owners), per-minute win probability, team-aggregate swings and item
//! choices. Nothing about other players.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone)]
pub(crate) struct GameRow {
    pub(crate) match_id: String,
    pub(crate) owner: String,
    pub(crate) start_ts: i64,
    pub(crate) queue: i32,
    duration_s: i64,
    pub(crate) champion_id: i32,
    pub(crate) role: String,
    team: i32,
    pub(crate) win: bool,
    kills: u32,
    deaths: u32,
    assists: u32,
    cs: u32,
    p_pre: Option<f64>,
}

#[derive(Debug, Clone)]
struct SwingRow {
    minute: u32,
    delta_blue: f64,
    kills_blue: u32,
    kills_red: u32,
    objectives: String,
}

#[derive(Debug, Clone)]
struct ItemRow {
    owner: String,
    slot: u32,
    item_id: i32,
    minute: f64,
    wpa: Option<f64>,
    games: u32,
    best_item_id: Option<i32>,
    best_wpa: Option<f64>,
    best_games: u32,
}

#[derive(Debug, Default)]
pub struct Review {
    pub schema_version: u32,
    pub built_ts: i64,
    pub bundle: String,
    pub review_days: u32,
    /// match_id -> rows (me first, then duo), ordered newest game first in `order`.
    pub(crate) games: HashMap<String, Vec<GameRow>>,
    pub(crate) order: Vec<String>,
    /// match_id -> (owner, metric, value) (schema v2).
    pub(crate) form: HashMap<String, Vec<(String, String, f64)>>,
    wp: HashMap<String, Vec<(u32, f64)>>,
    swings: HashMap<String, Vec<SwingRow>>,
    items: HashMap<String, Vec<ItemRow>>,
}

// ---------------------------------------------------------------------------
// UI types
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewInfo {
    pub available: bool,
    pub built_ts: i64,
    pub bundle: String,
    pub review_days: u32,
    pub games: usize,
    /// Why the review data isn't loaded (shown in the UI), if so.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPlayer {
    /// "me" or "duo".
    pub owner: String,
    pub champion_id: i32,
    pub champion_name: String,
    pub role: String,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub cs: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewListItem {
    pub match_id: String,
    /// Epoch milliseconds.
    pub start_ts: i64,
    pub queue: i32,
    pub duration_s: i64,
    /// My team's result.
    pub win: bool,
    /// Draft model's win probability for my team (0–1).
    pub p_pre: Option<f64>,
    pub players: Vec<ReviewPlayer>,
    /// From the League client's own match history (no item WPA yet).
    pub instant: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Objective {
    /// dragons, towers, inhibs, barons, heralds, grubs, elder…
    pub kind: String,
    /// Gained by my team.
    pub ours: bool,
    pub count: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Swing {
    pub minute: u32,
    /// Change in my team's win probability, percentage points.
    pub delta: f64,
    pub kills_us: u32,
    pub kills_them: u32,
    pub objectives: Vec<Objective>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewItem {
    pub owner: String,
    /// 0 = boots, 1..6 = nth legendary.
    pub slot: u32,
    pub item_id: i32,
    pub item_name: String,
    pub minute: f64,
    /// WPA in percentage points; None when the bundle has too few games.
    pub wpa: Option<f64>,
    pub games: u32,
    pub best_item_id: Option<i32>,
    pub best_item_name: Option<String>,
    pub best_wpa: Option<f64>,
    pub best_games: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ReviewGame {
    #[serde(flatten)]
    pub game: ReviewListItem,
    /// True when my team was blue (team 100).
    pub blue: bool,
    /// (minute, my team's win probability).
    pub wp: Vec<[f64; 2]>,
    /// Win probability at the last minute.
    pub p_end: Option<f64>,
    pub swings: Vec<Swing>,
    /// Minute of the first clear drop: where a review should start.
    pub turn: Option<u32>,
    pub items: Vec<ReviewItem>,
}

/// One-minute drop (points) that counts as the game turning against us (plant: TURN_DROP).
pub const TURN_DROP_PP: f64 = 6.0;

/// First swing (by minute) that clearly went against us.
pub fn turning_point(swings: &[Swing]) -> Option<u32> {
    swings.iter().filter(|s| s.delta <= -TURN_DROP_PP).map(|s| s.minute).min()
}

// ---------------------------------------------------------------------------

fn owner_rank(o: &str) -> u8 {
    if o == "me" { 0 } else { 1 }
}

impl Review {
    /// See me as duo and the other way round (the plant's point of view is my duo's).
    pub fn swap_owners(&mut self) {
        use crate::owners::flip;
        for rows in self.games.values_mut() {
            for g in rows.iter_mut() {
                g.owner = flip(&g.owner);
            }
            rows.sort_by_key(|g| owner_rank(&g.owner));
        }
        for rows in self.form.values_mut() {
            for r in rows.iter_mut() {
                r.0 = flip(&r.0);
            }
        }
        for rows in self.items.values_mut() {
            for i in rows.iter_mut() {
                i.owner = flip(&i.owner);
            }
            rows.sort_by(|a, b| owner_rank(&a.owner).cmp(&owner_rank(&b.owner)).then(a.slot.cmp(&b.slot)));
        }
    }

    pub fn open(path: &Path) -> Result<Review, String> {
        let db = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let meta: HashMap<String, String> = db
            .prepare("SELECT key, value FROM meta")
            .and_then(|mut st| {
                st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect()
            })
            .map_err(|e| format!("meta: {e}"))?;
        let schema_version: u32 = meta.get("schema_version").and_then(|v| v.parse().ok()).unwrap_or(0);
        if schema_version < 1 {
            return Err(format!("unsupported review schema_version {schema_version}"));
        }
        let mut r = Review {
            schema_version,
            built_ts: meta.get("built_ts").and_then(|v| v.parse().ok()).unwrap_or(0),
            bundle: meta.get("bundle").cloned().unwrap_or_default(),
            review_days: meta.get("review_days").and_then(|v| v.parse().ok()).unwrap_or(0),
            ..Default::default()
        };

        let mut st = db
            .prepare(
                "SELECT match_id, owner, start_ts, queue, duration_s, champion_id, role, team, win, kills, deaths,
                        assists, cs, p_pre FROM games",
            )
            .map_err(|e| format!("games: {e}"))?;
        let rows = st
            .query_map([], |x| {
                Ok(GameRow {
                    match_id: x.get(0)?,
                    owner: x.get(1)?,
                    start_ts: x.get::<_, Option<i64>>(2)?.unwrap_or(0),
                    queue: x.get::<_, Option<i32>>(3)?.unwrap_or(0),
                    duration_s: x.get::<_, Option<i64>>(4)?.unwrap_or(0),
                    champion_id: x.get::<_, Option<i32>>(5)?.unwrap_or(0),
                    role: x.get::<_, Option<String>>(6)?.unwrap_or_default(),
                    team: x.get::<_, Option<i32>>(7)?.unwrap_or(0),
                    win: x.get::<_, Option<i64>>(8)?.unwrap_or(0) != 0,
                    kills: x.get::<_, Option<u32>>(9)?.unwrap_or(0),
                    deaths: x.get::<_, Option<u32>>(10)?.unwrap_or(0),
                    assists: x.get::<_, Option<u32>>(11)?.unwrap_or(0),
                    cs: x.get::<_, Option<u32>>(12)?.unwrap_or(0),
                    p_pre: x.get(13)?,
                })
            })
            .map_err(|e| format!("games: {e}"))?;
        for g in rows.flatten() {
            // Only own/duo rows are expected; anything else is dropped.
            if g.owner == "me" || g.owner == "duo" {
                r.games.entry(g.match_id.clone()).or_default().push(g);
            }
        }
        for rows in r.games.values_mut() {
            rows.sort_by_key(|g| owner_rank(&g.owner));
        }
        let mut order: Vec<(i64, String)> = r.games.iter().map(|(k, v)| (v[0].start_ts, k.clone())).collect();
        order.sort_by(|a, b| b.cmp(a));
        r.order = order.into_iter().map(|(_, k)| k).collect();

        if let Ok(mut st) = db.prepare("SELECT match_id, minute, p_blue FROM wp ORDER BY match_id, minute") {
            if let Ok(rows) = st.query_map([], |x| Ok((x.get::<_, String>(0)?, x.get::<_, u32>(1)?, x.get::<_, f64>(2)?))) {
                for (m, minute, p) in rows.flatten() {
                    r.wp.entry(m).or_default().push((minute, p));
                }
            }
        }
        if let Ok(mut st) =
            db.prepare("SELECT match_id, minute, delta_blue, kills_blue, kills_red, objectives FROM swings ORDER BY match_id, minute")
        {
            if let Ok(rows) = st.query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    SwingRow {
                        minute: x.get(1)?,
                        delta_blue: x.get::<_, Option<f64>>(2)?.unwrap_or(0.0),
                        kills_blue: x.get::<_, Option<u32>>(3)?.unwrap_or(0),
                        kills_red: x.get::<_, Option<u32>>(4)?.unwrap_or(0),
                        objectives: x.get::<_, Option<String>>(5)?.unwrap_or_default(),
                    },
                ))
            }) {
                for (m, s) in rows.flatten() {
                    r.swings.entry(m).or_default().push(s);
                }
            }
        }
        if let Ok(mut st) = db.prepare(
            "SELECT match_id, owner, slot, item_id, minute, wpa, games, best_item_id, best_wpa, best_games FROM items",
        ) {
            if let Ok(rows) = st.query_map([], |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    ItemRow {
                        owner: x.get(1)?,
                        slot: x.get::<_, Option<u32>>(2)?.unwrap_or(0),
                        item_id: x.get::<_, Option<i32>>(3)?.unwrap_or(0),
                        minute: x.get::<_, Option<f64>>(4)?.unwrap_or(0.0),
                        wpa: x.get(5)?,
                        games: x.get::<_, Option<u32>>(6)?.unwrap_or(0),
                        best_item_id: x.get(7)?,
                        best_wpa: x.get(8)?,
                        best_games: x.get::<_, Option<u32>>(9)?.unwrap_or(0),
                    },
                ))
            }) {
                for (m, it) in rows.flatten() {
                    if it.owner == "me" || it.owner == "duo" {
                        r.items.entry(m).or_default().push(it);
                    }
                }
            }
        }
        if let Ok(mut st) = db.prepare("SELECT match_id, owner, metric, value FROM form") {
            if let Ok(rows) = st.query_map([], |x| {
                Ok((x.get::<_, String>(0)?, x.get::<_, String>(1)?, x.get::<_, String>(2)?, x.get::<_, f64>(3)?))
            }) {
                for (m, owner, metric, v) in rows.flatten() {
                    if owner == "me" || owner == "duo" {
                        r.form.entry(m).or_default().push((owner, metric, v));
                    }
                }
            }
        }
        for v in r.items.values_mut() {
            v.sort_by(|a, b| owner_rank(&a.owner).cmp(&owner_rank(&b.owner)).then(a.slot.cmp(&b.slot)));
        }
        Ok(r)
    }

    pub fn info(&self) -> ReviewInfo {
        ReviewInfo {
            available: true,
            built_ts: self.built_ts,
            bundle: self.bundle.clone(),
            review_days: self.review_days,
            games: self.order.len(),
            error: None,
        }
    }

    fn list_item(&self, rows: &[GameRow], champ: &dyn Fn(i32) -> String) -> ReviewListItem {
        let lead = &rows[0];
        ReviewListItem {
            match_id: lead.match_id.clone(),
            start_ts: lead.start_ts,
            queue: lead.queue,
            duration_s: lead.duration_s,
            win: lead.win,
            p_pre: lead.p_pre,
            players: rows
                .iter()
                .map(|g| ReviewPlayer {
                    owner: g.owner.clone(),
                    champion_id: g.champion_id,
                    champion_name: champ(g.champion_id),
                    role: g.role.clone(),
                    kills: g.kills,
                    deaths: g.deaths,
                    assists: g.assists,
                    cs: g.cs,
                })
                .collect(),
            instant: false,
        }
    }

    /// Recent games, newest first.
    pub fn list(&self, limit: usize, champ: &dyn Fn(i32) -> String) -> Vec<ReviewListItem> {
        self.order.iter().take(limit).map(|m| self.list_item(&self.games[m], champ)).collect()
    }

    /// One game, oriented to my team ("me" row, or the duo's when I wasn't in it).
    pub fn game(&self, match_id: &str, champ: &dyn Fn(i32) -> String, item: &dyn Fn(i32) -> String) -> Option<ReviewGame> {
        let rows = self.games.get(match_id)?;
        let blue = rows[0].team != 200;
        let mine = |p_blue: f64| if blue { p_blue } else { 1.0 - p_blue };
        let wp: Vec<[f64; 2]> = self
            .wp
            .get(match_id)
            .map(|v| v.iter().map(|&(m, p)| [m as f64, mine(p)]).collect())
            .unwrap_or_default();
        let swings: Vec<Swing> = self
            .swings
            .get(match_id)
            .map(|v| {
                v.iter()
                    .map(|s| Swing {
                        minute: s.minute,
                        delta: 100.0 * if blue { s.delta_blue } else { -s.delta_blue },
                        kills_us: if blue { s.kills_blue } else { s.kills_red },
                        kills_them: if blue { s.kills_red } else { s.kills_blue },
                        objectives: parse_objectives(&s.objectives, blue),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let items = self
            .items
            .get(match_id)
            .map(|v| {
                v.iter()
                    .map(|i| ReviewItem {
                        owner: i.owner.clone(),
                        slot: i.slot,
                        item_id: i.item_id,
                        item_name: item(i.item_id),
                        minute: i.minute,
                        wpa: i.wpa.map(|w| w * 100.0),
                        games: i.games,
                        best_item_id: i.best_item_id,
                        best_item_name: i.best_item_id.map(item),
                        best_wpa: i.best_wpa.map(|w| w * 100.0),
                        best_games: i.best_games,
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(ReviewGame {
            game: self.list_item(rows, champ),
            blue,
            p_end: wp.last().map(|p| p[1]),
            wp,
            turn: turning_point(&swings),
            swings,
            items,
        })
    }
}

/// `dragons:blue,towers:red,towers:red` -> grouped, from my team's side.
fn parse_objectives(s: &str, blue: bool) -> Vec<Objective> {
    let mut out: Vec<Objective> = Vec::new();
    for tok in s.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        let (kind, side) = tok.split_once(':').unwrap_or((tok, ""));
        let ours = (side == "blue") == blue && (side == "blue" || side == "red");
        if let Some(o) = out.iter_mut().find(|o| o.kind == kind && o.ours == ours) {
            o.count += 1;
        } else {
            out.push(Objective { kind: kind.to_string(), ours, count: 1 });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_starts_at_the_first_clear_drop() {
        let s = |minute, delta| Swing { minute, delta, kills_us: 0, kills_them: 0, objectives: vec![] };
        assert_eq!(turning_point(&[s(24, -15.0), s(5, -3.0), s(8, 9.0), s(12, -6.5)]), Some(12));
        assert_eq!(turning_point(&[s(8, 9.0), s(9, -5.9)]), None);
    }

    #[test]
    fn objectives_from_my_side() {
        let o = parse_objectives("grubs:blue,grubs:blue,towers:red,", false);
        assert_eq!(
            o,
            vec![
                Objective { kind: "grubs".into(), ours: false, count: 2 },
                Objective { kind: "towers".into(), ours: true, count: 1 },
            ]
        );
        assert!(parse_objectives("", true).is_empty());
    }
}

// ---------------------------------------------------------------------------
// Shared store (Tauri managed state)
// ---------------------------------------------------------------------------

pub struct ReviewStore {
    current: std::sync::RwLock<(Option<std::sync::Arc<Review>>, Option<String>)>,
    /// Instant reviews from the client's match history, newest first (in memory only).
    instant: std::sync::RwLock<Vec<ReviewGame>>,
    /// App config dir (API key file) and local data dir (summary cache).
    pub config_dir: std::path::PathBuf,
    pub data_dir: std::path::PathBuf,
}

impl ReviewStore {
    pub fn new(config_dir: std::path::PathBuf, data_dir: std::path::PathBuf) -> Self {
        Self { current: Default::default(), instant: Default::default(), config_dir, data_dir }
    }

    /// The plant's review when it has the match, else the instant one.
    pub fn game(&self, match_id: &str, champ: &dyn Fn(i32) -> String, item: &dyn Fn(i32) -> String) -> Option<ReviewGame> {
        self.get()
            .and_then(|r| r.game(match_id, champ, item))
            .or_else(|| self.instant.read().unwrap().iter().find(|g| g.game.match_id == match_id).cloned())
    }

    /// Plant list plus the instant reviews it doesn't have yet, newest first.
    pub fn list(&self, limit: usize, champ: &dyn Fn(i32) -> String) -> Vec<ReviewListItem> {
        let mut out = self.get().map(|r| r.list(limit, champ)).unwrap_or_default();
        for g in self.instant.read().unwrap().iter() {
            if !self.in_plant(&g.game.match_id) && !out.iter().any(|l| l.match_id == g.game.match_id) {
                out.push(g.game.clone());
            }
        }
        out.sort_by_key(|l| std::cmp::Reverse(l.start_ts));
        out.truncate(limit);
        out
    }

    pub fn in_plant(&self, match_id: &str) -> bool {
        self.get().is_some_and(|r| r.games.contains_key(match_id))
    }

    pub fn has(&self, match_id: &str) -> bool {
        self.in_plant(match_id) || self.instant.read().unwrap().iter().any(|g| g.game.match_id == match_id)
    }

    pub fn add_instant(&self, g: ReviewGame) {
        let mut v = self.instant.write().unwrap();
        v.retain(|x| x.game.match_id != g.game.match_id);
        v.insert(0, g);
        v.truncate(10);
    }

    pub fn get(&self) -> Option<std::sync::Arc<Review>> {
        self.current.read().unwrap().0.clone()
    }

    pub fn set(&self, r: Review) {
        *self.current.write().unwrap() = (Some(std::sync::Arc::new(r)), None);
    }

    /// Keep the last good copy but remember why the newer one failed.
    pub fn set_error(&self, e: String) {
        self.current.write().unwrap().1 = Some(e);
    }

    pub fn info(&self) -> ReviewInfo {
        let g = self.current.read().unwrap();
        let mut info = g.0.as_ref().map(|r| r.info()).unwrap_or_default();
        info.error = g.1.clone().or_else(|| g.0.is_none().then(|| "no review data synced yet".to_string()));
        info
    }
}
