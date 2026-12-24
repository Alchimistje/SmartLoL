//! Instant review of my last game from the League client's own match history
//! (`/lol-match-history/v1/games/{id}` and `/game-timelines/{id}`, official and
//! read-only). The client has the game seconds after it ends, so the win-chance
//! curve and its swings show right away; the plant's review (with item WPA) replaces
//! it once the plant has fetched the match.
//!
//! Same features as the plant's in-game model (`plant/.../stats/ingame.py`), built
//! from the client's timeline instead of Riot's. Privacy: only my own and my duo's
//! rows are read by identity; everyone else is a champion on a team.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::bundle::{Bundle, Role};
use crate::draft::{assign_roles, team_logit, Slot};
use crate::review::{Objective, ReviewGame, ReviewListItem, ReviewPlayer, Swing};

/// As the plant: frames from minute 1 to 45, the 4 biggest minute-to-minute swings.
const MAX_MINUTE: i64 = 45;
const SWINGS_PER_GAME: usize = 4;
const BARON_BUFF_MS: i64 = 180_000;
const ELDER_BUFF_MS: i64 = 150_000;
const INHIB_RESPAWN_MS: i64 = 300_000;
/// Shorter games are remakes.
const MIN_GAME_S: i64 = 300;

/// Who I am and who my duo is, to find our rows in the game.
#[derive(Debug, Clone, Default)]
pub struct Who {
    /// Platform of the logged-in account (`EUW1`), for the match id.
    pub platform: String,
    pub me_puuid: String,
    /// Duo PUUIDs known from the lobby.
    pub duo_puuids: Vec<String>,
    /// Duo Riot IDs from Settings (`Name#TAG`).
    pub duo_riot_ids: Vec<String>,
}

struct Part {
    id: i64,
    blue: bool,
    champ: i32,
    role: Option<Role>,
    stats: Value,
}

/// Client `timeline.lane` / `timeline.role` → role (None when the client could not tell).
fn lane_role(lane: &str, role: &str) -> Option<Role> {
    match lane.to_ascii_uppercase().as_str() {
        "TOP" => Some(Role::Top),
        "JUNGLE" => Some(Role::Jungle),
        "MIDDLE" | "MID" => Some(Role::Middle),
        "BOTTOM" | "BOT" => Some(if role.to_ascii_uppercase().contains("SUPPORT") { Role::Utility } else { Role::Bottom }),
        _ => None,
    }
}

fn i(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + (-z).exp())
}

/// Draft log-odds for blue from the champions in the game; unknown roles are assigned
/// the way champ select does.
fn draft_z(b: &Bundle, parts: &[Part]) -> f64 {
    let team = |blue: bool| -> Vec<Slot> {
        let mut taken = HashSet::new();
        let mut slots = Vec::new();
        let mut unknown = Vec::new();
        for p in parts.iter().filter(|p| p.blue == blue) {
            match p.role {
                Some(r) if !taken.contains(&r) => {
                    taken.insert(r);
                    slots.push(Slot { champ: p.champ, role: r });
                }
                _ => unknown.push(p.champ),
            }
        }
        slots.extend(assign_roles(b, &unknown, &mut taken));
        slots
    };
    team_logit(b, true, &team(true), &team(false))
}

/// One objective or kill: kind and +1 when blue gained it, −1 when red did (plant rules).
struct Obj {
    ts: i64,
    kind: &'static str,
    s: f64,
}

fn objectives(timeline: &Value) -> Vec<Obj> {
    let mut out = Vec::new();
    let frames = timeline.get("frames").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    for e in frames.iter().filter_map(|f| f.get("events").and_then(Value::as_array)).flatten() {
        let ts = i(e, "timestamp");
        let side_of = |pid: i64| match pid {
            1..=5 => 1.0,
            6..=10 => -1.0,
            _ => 0.0,
        };
        let (kind, s) = match e.get("type").and_then(Value::as_str).unwrap_or("") {
            "CHAMPION_KILL" => ("kills", -side_of(i(e, "victimId"))),
            "BUILDING_KILL" => {
                // buildings carry the team that LOST them
                let s = match i(e, "teamId") {
                    200 => 1.0,
                    100 => -1.0,
                    _ => 0.0,
                };
                match e.get("buildingType").and_then(Value::as_str).unwrap_or("") {
                    "TOWER_BUILDING" => ("towers", s),
                    "INHIBITOR_BUILDING" => ("inhibs", s),
                    _ => continue,
                }
            }
            "ELITE_MONSTER_KILL" => {
                let sub = e.get("monsterSubType").and_then(Value::as_str).unwrap_or("");
                let kind = match e.get("monsterType").and_then(Value::as_str).unwrap_or("") {
                    _ if sub == "ELDER_DRAGON" => "elder",
                    "DRAGON" => "dragons",
                    "BARON_NASHOR" => "barons",
                    "RIFTHERALD" => "heralds",
                    "HORDE" => "grubs",
                    _ => continue,
                };
                // The client leaves teamId at 0 for monsters: take the killer's team.
                let s = match i(e, "teamId") {
                    100 => 1.0,
                    200 => -1.0,
                    _ => side_of(i(e, "killerId")),
                };
                (kind, s)
            }
            _ => continue,
        };
        if s != 0.0 {
            out.push(Obj { ts, kind, s });
        }
    }
    out
}

/// (minute, frame timestamp, features) for every full frame from minute 1 to 45.
fn frame_features(timeline: &Value, objs: &[Obj], z: f64) -> Vec<(i64, HashMap<&'static str, f64>)> {
    let frames = timeline.get("frames").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
    let mut out = Vec::new();
    for f in frames {
        let ts = i(f, "timestamp");
        let minute = (ts as f64 / 60_000.0).round() as i64;
        if !(1..=MAX_MINUTE).contains(&minute) {
            continue;
        }
        let Some(pf) = f.get("participantFrames").and_then(Value::as_object) else { continue };
        if pf.len() != 10 {
            continue;
        }
        let (mut spent, mut levels, mut cs) = (0.0, 0.0, 0.0);
        for p in pf.values() {
            let s = if (1..=5).contains(&i(p, "participantId")) { 1.0 } else { -1.0 };
            spent += s * (i(p, "totalGold") - i(p, "currentGold")) as f64;
            levels += s * i(p, "level") as f64;
            cs += s * (i(p, "minionsKilled") + i(p, "jungleMinionsKilled")) as f64;
        }
        let mut x: HashMap<&'static str, f64> = HashMap::new();
        for k in ["kills", "towers", "inhibs", "dragons", "elder", "barons", "heralds", "grubs"] {
            x.insert(k, 0.0);
        }
        let (mut inhibs_down, mut baron_active, mut elder_active, mut blue_dragons, mut red_dragons) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for o in objs.iter().filter(|o| o.ts <= ts) {
            *x.get_mut(o.kind).unwrap() += o.s;
            let age = ts - o.ts;
            match o.kind {
                "inhibs" if age < INHIB_RESPAWN_MS => inhibs_down += o.s,
                "barons" if age < BARON_BUFF_MS => baron_active += o.s,
                "elder" if age < ELDER_BUFF_MS => elder_active += o.s,
                "dragons" if o.s > 0.0 => blue_dragons += 1.0,
                "dragons" => red_dragons += 1.0,
                _ => {}
            }
        }
        x.insert("minute", minute as f64);
        x.insert("draft_z", z);
        x.insert("spent_gold", spent);
        x.insert("levels", levels);
        x.insert("cs", cs);
        x.insert("inhibs_down", inhibs_down);
        x.insert("baron_active", baron_active);
        x.insert("elder_active", elder_active);
        x.insert("blue_dragons", blue_dragons);
        x.insert("red_dragons", red_dragons);
        out.push((minute, x));
    }
    out
}

/// What happened in (minute − 1, minute]: team kills and objectives, from my side.
fn swing_at(minute: i64, delta: f64, objs: &[Obj], blue: bool) -> Swing {
    let mine = |s: f64| (s > 0.0) == blue;
    let (lo, hi) = ((minute - 1) * 60_000, minute * 60_000);
    let in_min: Vec<&Obj> = objs.iter().filter(|o| o.ts > lo && o.ts <= hi).collect();
    let mut objectives: Vec<Objective> = Vec::new();
    for o in in_min.iter().filter(|o| o.kind != "kills") {
        let ours = mine(o.s);
        match objectives.iter_mut().find(|x| x.kind == o.kind && x.ours == ours) {
            Some(x) => x.count += 1,
            None => objectives.push(Objective { kind: o.kind.to_string(), ours, count: 1 }),
        }
    }
    Swing {
        minute: minute as u32,
        delta,
        kills_us: in_min.iter().filter(|o| o.kind == "kills" && mine(o.s)).count() as u32,
        kills_them: in_min.iter().filter(|o| o.kind == "kills" && !mine(o.s)).count() as u32,
        objectives,
    }
}

/// Ended by the early surrender vote, or too short to say anything about.
fn is_remake(game: &Value) -> bool {
    let early = game.get("participants").and_then(Value::as_array).into_iter().flatten().any(|p| {
        p.pointer("/stats/gameEndedInEarlySurrender").and_then(Value::as_bool).unwrap_or(false)
    });
    early || game.get("gameDuration").and_then(Value::as_i64).is_some_and(|s| s > 0 && s < MIN_GAME_S)
}

/// The review for my game, or None when I'm not in it (spectated, another account) or
/// the data is incomplete.
pub fn build(b: &Bundle, game: &Value, timeline: &Value, who: &Who, champ_name: &dyn Fn(i32) -> String) -> Option<ReviewGame> {
    if is_remake(game) {
        return None;
    }
    let ids = game.get("participantIdentities")?.as_array()?;
    let pid_of = |pred: &dyn Fn(&Value) -> bool| -> Option<i64> {
        ids.iter().find(|x| x.get("player").is_some_and(pred)).map(|x| i(x, "participantId"))
    };
    let me_id = pid_of(&|p| !who.me_puuid.is_empty() && p.get("puuid").and_then(Value::as_str) == Some(who.me_puuid.as_str()))?;
    let parts: Vec<Part> = game
        .get("participants")?
        .as_array()?
        .iter()
        .map(|p| {
            let tl = p.get("timeline").cloned().unwrap_or(Value::Null);
            Part {
                id: i(p, "participantId"),
                blue: i(p, "teamId") == 100,
                champ: i(p, "championId") as i32,
                role: lane_role(tl.get("lane").and_then(Value::as_str).unwrap_or(""), tl.get("role").and_then(Value::as_str).unwrap_or("")),
                stats: p.get("stats").cloned().unwrap_or(Value::Null),
            }
        })
        .collect();
    if parts.len() != 10 {
        return None;
    }
    let me = parts.iter().find(|p| p.id == me_id)?;
    let blue = me.blue;
    // My duo: on my team, by PUUID from the lobby or by Riot ID from Settings.
    let puuid = |p: &Value| p.get("puuid").and_then(Value::as_str).unwrap_or("").to_string();
    let duo_id = pid_of(&|p| {
        let rid = crate::owners::key(&format!(
            "{}#{}",
            p.get("gameName").and_then(Value::as_str).unwrap_or(""),
            p.get("tagLine").and_then(Value::as_str).unwrap_or("")
        ));
        puuid(p) != who.me_puuid && who.duo_riot_ids.iter().any(|d| crate::owners::key(d) == rid)
    })
    // With more friends in the party, which one is my duo is only known from Settings.
    .or_else(|| match who.duo_puuids.as_slice() {
        [one] if *one != who.me_puuid && !one.is_empty() => pid_of(&|p| puuid(p) == *one),
        _ => None,
    })
    .filter(|id| parts.iter().any(|p| p.id == *id && p.blue == blue));

    let z = draft_z(b, &parts);
    let mine_p = |p_blue: f64| if blue { p_blue } else { 1.0 - p_blue };
    let objs = objectives(timeline);
    let wp: Vec<[f64; 2]> = match b.ingame.as_ref() {
        Some(model) => frame_features(timeline, &objs, z)
            .into_iter()
            .map(|(m, x)| [m as f64, mine_p(model.predict(&model.vector(&x)))])
            .collect(),
        None => Vec::new(),
    };
    let mut deltas: Vec<(i64, f64)> = wp
        .windows(2)
        .filter(|w| w[1][0] == w[0][0] + 1.0)
        .map(|w| (w[1][0] as i64, 100.0 * (w[1][1] - w[0][1])))
        .collect();
    // The first clear drop always comes along: that is where the review starts.
    let first_drop = deltas.iter().find(|d| d.1 <= -crate::review::TURN_DROP_PP).copied();
    deltas.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    deltas.truncate(SWINGS_PER_GAME);
    if let Some(d) = first_drop.filter(|d| !deltas.contains(d)) {
        deltas.push(d);
    }
    let mut swings: Vec<Swing> = deltas.into_iter().map(|(m, d)| swing_at(m, d, &objs, blue)).collect();
    swings.sort_by_key(|s| s.minute);

    let player = |owner: &str, p: &Part| ReviewPlayer {
        owner: owner.into(),
        champion_id: p.champ,
        champion_name: champ_name(p.champ),
        role: p.role.map(|r| r.as_str().to_string()).unwrap_or_default(),
        kills: i(&p.stats, "kills") as u32,
        deaths: i(&p.stats, "deaths") as u32,
        assists: i(&p.stats, "assists") as u32,
        cs: (i(&p.stats, "totalMinionsKilled") + i(&p.stats, "neutralMinionsKilled")) as u32,
    };
    let mut players = vec![player("me", me)];
    if let Some(d) = duo_id.and_then(|id| parts.iter().find(|p| p.id == id)) {
        players.push(player("duo", d));
    }
    let platform = match game.get("platformId").and_then(Value::as_str).filter(|p| !p.is_empty()) {
        Some(p) => p,
        None => who.platform.as_str(),
    };
    Some(ReviewGame {
        game: ReviewListItem {
            match_id: format!("{platform}_{}", i(game, "gameId")),
            start_ts: i(game, "gameCreation"),
            queue: i(game, "queueId") as i32,
            duration_s: i(game, "gameDuration"),
            win: me.stats.get("win").and_then(Value::as_bool).unwrap_or(false),
            p_pre: Some(mine_p(sigmoid(z))),
            players,
            instant: true,
        },
        blue,
        p_end: wp.last().map(|p| p[1]),
        wp,
        turn: crate::review::turning_point(&swings),
        swings,
        items: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remakes_get_no_review() {
        assert!(is_remake(&json!({"gameDuration": 190, "participants": []})));
        assert!(is_remake(&json!({"gameDuration": 400, "participants": [{"stats": {"gameEndedInEarlySurrender": true}}]})));
        assert!(!is_remake(&json!({"gameDuration": 1500, "participants": [{"stats": {"gameEndedInEarlySurrender": false}}]})));
    }

    #[test]
    fn lanes_from_the_client() {
        assert_eq!(lane_role("BOTTOM", "CARRY"), Some(Role::Bottom));
        assert_eq!(lane_role("BOTTOM", "SUPPORT"), Some(Role::Utility));
        assert_eq!(lane_role("MIDDLE", "SOLO"), Some(Role::Middle));
        assert_eq!(lane_role("NONE", "NONE"), None);
    }

    #[test]
    fn objectives_follow_the_plant_rules() {
        let tl = json!({"frames": [{"timestamp": 0, "events": [
            {"type": "CHAMPION_KILL", "timestamp": 100, "victimId": 7, "killerId": 2},
            {"type": "BUILDING_KILL", "timestamp": 200, "teamId": 200, "buildingType": "TOWER_BUILDING"},
            {"type": "ELITE_MONSTER_KILL", "timestamp": 300, "teamId": 0, "killerId": 8, "monsterType": "HORDE"},
            {"type": "ELITE_MONSTER_KILL", "timestamp": 400, "teamId": 0, "killerId": 3, "monsterType": "DRAGON", "monsterSubType": "ELDER_DRAGON"},
            {"type": "ELITE_MONSTER_KILL", "timestamp": 500, "teamId": 0, "killerId": 0, "monsterType": "DRAGON"}
        ]}]});
        let o = objectives(&tl);
        let got: Vec<(&str, f64)> = o.iter().map(|o| (o.kind, o.s)).collect();
        // blue killed a red player, red lost a tower, red took grubs, blue took elder; no killer: dropped
        assert_eq!(got, vec![("kills", 1.0), ("towers", 1.0), ("grubs", -1.0), ("elder", 1.0)]);
        let s = swing_at(1, 3.0, &o, false);
        assert_eq!((s.kills_us, s.kills_them), (0, 1));
        assert!(s.objectives.iter().any(|x| x.kind == "grubs" && x.ours));
    }
}
