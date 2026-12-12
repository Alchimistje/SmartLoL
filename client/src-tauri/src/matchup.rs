//! Lane matchup detail (bundle v8, profile v4): one champion against one lane opponent.
//!
//! * Bundle numbers (everyone's games this patch): the lane forecast at 15, the gold difference
//!   curve by minute, and lane-phase kills between the two laners (first kill, solo kills, first
//!   blood). Matchup rows are shrunk with `LANE_K` pseudo-games towards an additive prior built from
//!   each champion's "vs anyone" row, so rare matchups stay sensible.
//! * My record (profile): my games against that champion in the role, with my gold difference at
//!   15 and my lane kills/deaths against them when the game had a timeline. Only champions of other
//!   players are known (privacy rule).

use std::collections::HashMap;

use serde::Serialize;

use crate::bundle::{Bundle, OwnGame, Profile, Role};
use crate::draft::sigmoid;
use crate::lanes::{forecast, LaneForecast, LANE_K};

/// Lane-phase kill rates between two laners (bundle `lane_fight` row, or a shrunk estimate).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Fight {
    /// Games behind the numbers (0 = prior only).
    pub games: u32,
    /// Share of games the first kill between the two laners is ours / theirs (the rest: none before 14).
    pub kill_first: f64,
    pub death_first: f64,
    /// Solo kills of / solo deaths to the lane opponent per game, before 14 min.
    pub solo_kills: f64,
    pub solo_deaths: f64,
    /// Share of games we get / give the game's first blood.
    pub first_blood: f64,
    pub first_blood_died: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurvePoint {
    pub minute: i32,
    /// Expected gold difference (ours − theirs), shrunk.
    pub gd: f64,
    /// Exact-matchup games at this minute.
    pub games: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MyRecord {
    pub games: u32,
    pub wins: u32,
    /// Average gold difference at 15 over `timeline_games`.
    pub gd15: Option<f64>,
    /// Lane kills / deaths against the opponent per game, over `timeline_games`.
    pub lane_kills: Option<f64>,
    pub lane_deaths: Option<f64>,
    pub timeline_games: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MyGame {
    pub match_id: String,
    pub start_ts: i64,
    pub champion_id: i32,
    pub champion_name: String,
    pub win: bool,
    pub gd15: Option<f64>,
    pub lane_kills: Option<u32>,
    pub lane_deaths: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FacedRow {
    pub enemy_id: i32,
    pub enemy_name: String,
    pub record: MyRecord,
    pub last_ts: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChampOption {
    pub id: i32,
    pub name: String,
    /// My games on it (for my side) or against it (for the enemy side), in this role.
    pub games: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MatchupReport {
    pub role: String,
    pub me: i32,
    pub me_name: String,
    pub enemy: i32,
    pub enemy_name: String,
    /// Lane on its own: win chance from both champions' strength and the counter term (0–1).
    pub win_chance: Option<f64>,
    /// The counter term alone, in win-probability points.
    pub counter_pp: Option<f64>,
    pub forecast: Option<LaneForecast>,
    pub curve: Vec<CurvePoint>,
    /// The same curve for my champion vs anyone (for comparison).
    pub curve_usual: Vec<CurvePoint>,
    pub fight: Option<Fight>,
    /// My champion's fight rates vs anyone.
    pub fight_usual: Option<Fight>,
    pub lane_end_min: i32,
    /// Me vs this enemy in this role, on any champion / on `me`.
    pub record: MyRecord,
    pub record_with: MyRecord,
    /// Last games vs this enemy in the role, newest first.
    pub recent: Vec<MyGame>,
    /// Opponents I've faced most in this role.
    pub faced: Vec<FacedRow>,
    /// Picker options for this role.
    pub my_champions: Vec<ChampOption>,
    pub enemy_champions: Vec<ChampOption>,
    pub note: Option<String>,
}

const RECENT: usize = 10;
const FACED: usize = 15;
pub const LANE_END_MIN: i32 = 14;

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn mix(n: f64, obs: Option<f64>, prior: f64) -> f64 {
    match obs {
        Some(o) => (n * o + LANE_K * prior) / (n + LANE_K),
        None => prior,
    }
}

/// Gold curve for `me` vs `enemy`; `enemy` 0 returns my champion's curve vs anyone.
pub fn curve(b: &Bundle, me: i32, enemy: i32, r: Role) -> Vec<CurvePoint> {
    let Some(a) = b.lane_curve.get(&(me, r, 0)) else { return Vec::new() };
    if enemy == 0 {
        return a.iter().map(|&(minute, games, gd)| CurvePoint { minute, gd: gd.round(), games }).collect();
    }
    let Some(e) = b.lane_curve.get(&(enemy, r, 0)) else { return Vec::new() };
    let exact: HashMap<i32, (u32, f64)> =
        b.lane_curve.get(&(me, r, enemy)).map(|v| v.iter().map(|&(m, n, g)| (m, (n, g))).collect()).unwrap_or_default();
    a.iter()
        .filter_map(|&(minute, _, ga)| {
            let ge = e.iter().find(|x| x.0 == minute)?.2;
            let (n, obs) = exact.get(&minute).map_or((0, None), |&(n, g)| (n, Some(g)));
            Some(CurvePoint { minute, gd: mix(n as f64, obs, ga - ge).round(), games: n })
        })
        .collect()
}

/// Fight rates for `me` vs `enemy`, shrunk towards the average of what each does vs anyone.
pub fn fight(b: &Bundle, me: i32, enemy: i32, r: Role) -> Option<Fight> {
    let a = b.lane_fight.get(&(me, r, 0))?;
    let e = b.lane_fight.get(&(enemy, r, 0))?;
    let x = b.lane_fight.get(&(me, r, enemy));
    let n = x.map_or(0, |x| x.games) as f64;
    let m = |obs: Option<f64>, pri: f64| r3(mix(n, obs, pri));
    Some(Fight {
        games: n as u32,
        kill_first: m(x.map(|x| x.kill_first), (a.kill_first + e.death_first) / 2.0),
        death_first: m(x.map(|x| x.death_first), (a.death_first + e.kill_first) / 2.0),
        solo_kills: m(x.map(|x| x.solo_kills), (a.solo_kills + e.solo_deaths) / 2.0),
        solo_deaths: m(x.map(|x| x.solo_deaths), (a.solo_deaths + e.solo_kills) / 2.0),
        first_blood: m(x.map(|x| x.first_blood), (a.first_blood + e.first_blood_died) / 2.0),
        first_blood_died: m(x.map(|x| x.first_blood_died), (a.first_blood_died + e.first_blood) / 2.0),
    })
}

fn record<'a>(games: impl Iterator<Item = &'a OwnGame>) -> MyRecord {
    let mut rec = MyRecord::default();
    let (mut gd, mut gdn, mut k, mut d) = (0.0, 0u32, 0u32, 0u32);
    for g in games {
        rec.games += 1;
        rec.wins += g.win as u32;
        if let Some(x) = g.gd15 {
            gd += x;
            gdn += 1;
        }
        if let (Some(a), Some(b)) = (g.lane_kills, g.lane_deaths) {
            k += a;
            d += b;
            rec.timeline_games += 1;
        }
    }
    if gdn > 0 {
        rec.gd15 = Some((gd / gdn as f64).round());
    }
    if rec.timeline_games > 0 {
        let r2 = |x: u32| (x as f64 / rec.timeline_games as f64 * 100.0).round() / 100.0;
        rec.lane_kills = Some(r2(k));
        rec.lane_deaths = Some(r2(d));
    }
    rec
}

fn most_played_role(games: &[&OwnGame]) -> Role {
    let mut n: HashMap<Role, u32> = HashMap::new();
    for g in games {
        if let Some(r) = Role::parse(&g.role) {
            *n.entry(r).or_default() += 1;
        }
    }
    n.into_iter().max_by_key(|&(r, c)| (c, std::cmp::Reverse(r as u8))).map_or(Role::Middle, |x| x.0)
}

/// Matchup report for `owner` ("me" or "duo"). `role` None = my most-played role; `me` / `enemy`
/// 0 = my most-played champion / most-faced opponent in that role.
pub fn report(
    b: &Bundle,
    profile: Option<&Profile>,
    owner: &str,
    role: Option<Role>,
    me: i32,
    enemy: i32,
    name: &dyn Fn(i32) -> String,
) -> MatchupReport {
    let mine: Vec<&OwnGame> = profile.map(|p| p.games.iter().filter(|g| g.owner == owner).collect()).unwrap_or_default();
    let role = role.unwrap_or_else(|| most_played_role(&mine));
    let in_role: Vec<&OwnGame> = mine.iter().copied().filter(|g| Role::parse(&g.role) == Some(role)).collect();

    // picker options: champions seen in this role this patch, plus any I played / faced there
    let mut my_n: HashMap<i32, u32> = HashMap::new();
    let mut faced_n: HashMap<i32, u32> = HashMap::new();
    for g in &in_role {
        *my_n.entry(g.champion_id).or_default() += 1;
        if g.opponent_id != 0 {
            *faced_n.entry(g.opponent_id).or_default() += 1;
        }
    }
    let mut pool: Vec<i32> = b.champ_role.keys().filter(|k| k.1 == role).map(|k| k.0).collect();
    pool.extend(my_n.keys().chain(faced_n.keys()));
    pool.sort_unstable();
    pool.dedup();
    let options = |counts: &HashMap<i32, u32>| {
        let mut v: Vec<ChampOption> = pool
            .iter()
            .map(|&id| ChampOption { id, name: name(id), games: counts.get(&id).copied().unwrap_or(0) })
            .collect();
        v.sort_by(|a, b| b.games.cmp(&a.games).then_with(|| a.name.cmp(&b.name)));
        v
    };
    let my_champions = options(&my_n);
    let enemy_champions = options(&faced_n);

    // faced list
    let mut by_enemy: HashMap<i32, Vec<&OwnGame>> = HashMap::new();
    for g in &in_role {
        if g.opponent_id != 0 {
            by_enemy.entry(g.opponent_id).or_default().push(g);
        }
    }
    let mut faced: Vec<FacedRow> = by_enemy
        .iter()
        .map(|(&e, gs)| FacedRow {
            enemy_id: e,
            enemy_name: name(e),
            record: record(gs.iter().copied()),
            last_ts: gs.iter().map(|g| g.start_ts).max().unwrap_or(0),
        })
        .collect();
    faced.sort_by(|a, b| b.record.games.cmp(&a.record.games).then(b.last_ts.cmp(&a.last_ts)));
    faced.truncate(FACED);

    let me = if me != 0 { me } else { my_champions.first().filter(|c| c.games > 0).map_or(0, |c| c.id) };
    let enemy = if enemy != 0 { enemy } else { faced.first().map_or(0, |f| f.enemy_id) };

    let vs: Vec<&OwnGame> = in_role.iter().copied().filter(|g| enemy != 0 && g.opponent_id == enemy).collect();
    let mut recent: Vec<MyGame> = vs
        .iter()
        .rev()
        .take(RECENT)
        .map(|g| MyGame {
            match_id: g.match_id.clone(),
            start_ts: g.start_ts,
            champion_id: g.champion_id,
            champion_name: name(g.champion_id),
            win: g.win,
            gd15: g.gd15,
            lane_kills: g.lane_kills,
            lane_deaths: g.lane_deaths,
        })
        .collect();
    recent.sort_by(|a, b| b.start_ts.cmp(&a.start_ts));

    let both = me != 0 && enemy != 0;
    let counter = both.then(|| b.counter(me, role, enemy, role));
    let note = if profile.is_none() {
        Some("No profile loaded yet: only patch numbers are shown.".into())
    } else if b.lane_curve.is_empty() {
        Some("This bundle has no lane curves yet (it needs bundle v8 with timelines).".into())
    } else if !both {
        Some("Pick both champions to see the matchup.".into())
    } else {
        None
    };

    MatchupReport {
        role: role.as_str().into(),
        me,
        me_name: if me != 0 { name(me) } else { String::new() },
        enemy,
        enemy_name: if enemy != 0 { name(enemy) } else { String::new() },
        win_chance: counter.map(|c| {
            r3(sigmoid(b.strength(me, role) - b.strength(enemy, role) + b.pair_scale * c))
        }),
        counter_pp: counter.map(|c| r1((sigmoid(b.pair_scale * c) - 0.5) * 100.0)),
        forecast: if both { forecast(b, me, enemy, role) } else { None },
        curve: if both { curve(b, me, enemy, role) } else { Vec::new() },
        curve_usual: if me != 0 { curve(b, me, 0, role) } else { Vec::new() },
        fight: if both { fight(b, me, enemy, role) } else { None },
        fight_usual: if me != 0 { b.lane_fight.get(&(me, role, 0)).copied() } else { None },
        lane_end_min: LANE_END_MIN,
        record: record(vs.iter().copied()),
        record_with: record(vs.iter().copied().filter(|g| g.champion_id == me)),
        recent,
        faced,
        my_champions,
        enemy_champions,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lanes::LaneStat;

    fn bundle() -> Bundle {
        let mut b = Bundle { pair_scale: 1.0, ..Default::default() };
        let m = Role::Middle;
        b.lane_champ.insert((1, m), LaneStat { games: 500, gd15: 300.0, ahead15: 0.6, ..Default::default() });
        b.lane_champ.insert((2, m), LaneStat { games: 500, gd15: -200.0, ahead15: 0.4, ..Default::default() });
        b.lane_curve.insert((1, m, 0), vec![(2, 500, 20.0), (10, 500, 200.0)]);
        b.lane_curve.insert((2, m, 0), vec![(2, 500, -10.0), (10, 500, -100.0)]);
        b.lane_curve.insert((1, m, 2), vec![(10, 40, -100.0)]);
        let f = |kf, df, sk, sd| Fight {
            games: 500,
            kill_first: kf,
            death_first: df,
            solo_kills: sk,
            solo_deaths: sd,
            first_blood: 0.1,
            first_blood_died: 0.1,
        };
        b.lane_fight.insert((1, m, 0), f(0.4, 0.2, 0.5, 0.2));
        b.lane_fight.insert((2, m, 0), f(0.3, 0.3, 0.3, 0.3));
        b
    }

    fn g(m: &str, ts: i64, champ: i32, opp: i32, win: bool, gd15: Option<f64>, k: Option<u32>) -> OwnGame {
        OwnGame {
            match_id: m.into(),
            owner: "me".into(),
            start_ts: ts,
            champion_id: champ,
            role: "MIDDLE".into(),
            team: 100,
            win,
            opponent_id: opp,
            gd15,
            lane_kills: k,
            lane_deaths: k.map(|_| 1),
            ..Default::default()
        }
    }

    #[test]
    fn curve_shrinks_towards_prior() {
        let b = bundle();
        let c = curve(&b, 1, 2, Role::Middle);
        // minute 2: prior only 20 − (−10); minute 10: 40 games at −100 vs prior 300 → halfway (k = 40)
        assert_eq!(c.iter().map(|p| (p.minute, p.gd, p.games)).collect::<Vec<_>>(), vec![(2, 30.0, 0), (10, 100.0, 40)]);
        assert!(curve(&b, 1, 9, Role::Middle).is_empty());
        assert_eq!(curve(&b, 1, 0, Role::Middle)[1].gd, 200.0);
    }

    #[test]
    fn fight_prior_averages_both_sides() {
        let f = fight(&bundle(), 1, 2, Role::Middle).unwrap();
        assert_eq!(f.games, 0);
        assert!((f.kill_first - 0.35).abs() < 1e-9 && (f.death_first - 0.25).abs() < 1e-9);
        assert!((f.solo_kills - 0.4).abs() < 1e-9 && (f.solo_deaths - 0.25).abs() < 1e-9);
    }

    #[test]
    fn report_picks_defaults_and_records() {
        let b = bundle();
        let p = Profile {
            games: vec![
                g("a", 1, 1, 2, true, Some(300.0), Some(2)),
                g("b", 2, 1, 2, false, None, None),
                g("c", 3, 3, 2, true, Some(-100.0), Some(0)),
                g("d", 4, 1, 5, true, None, None),
            ],
            ..Default::default()
        };
        let r = report(&b, Some(&p), "me", None, 0, 0, &|c| format!("C{c}"));
        assert_eq!((r.role.as_str(), r.me, r.enemy), ("MIDDLE", 1, 2), "most played / most faced");
        assert_eq!((r.record.games, r.record.wins, r.record.gd15), (3, 2, Some(100.0)));
        assert_eq!((r.record.timeline_games, r.record.lane_kills, r.record.lane_deaths), (2, Some(1.0), Some(1.0)));
        assert_eq!((r.record_with.games, r.record_with.wins), (2, 1));
        assert_eq!(r.recent.iter().map(|g| g.match_id.as_str()).collect::<Vec<_>>(), vec!["c", "b", "a"]);
        assert_eq!(r.faced.iter().map(|f| (f.enemy_id, f.record.games)).collect::<Vec<_>>(), vec![(2, 3), (5, 1)]);
        assert_eq!(r.my_champions[0].id, 1);
        assert!(r.note.is_none() && r.curve.len() == 2 && r.fight.is_some() && r.forecast.is_some());
        assert_eq!(r.win_chance, Some(0.5));
    }
}
