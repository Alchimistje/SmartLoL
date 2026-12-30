//! Game plan per phase: when this matchup favours me, when it doesn't, and when to shop.
//!
//! Policy: the plan is a function of the ten champions and their lanes only. It never sees gold,
//! items, kills or time from the running game, so it is static information that was known before the
//! game, and it is the same at minute 0 and minute 30. The UI only shows which phase the game clock
//! is in. Objectives are the published first spawns; there are no respawn timers.
//!
//! * Lane phases (0-4, 4-8, 8-14 min): kills between the two laners (`lane_phase`, shrunk like the
//!   matchup numbers) and the gold the lane usually moves in that phase. Bot lane counts both pairs.
//! * Mid and late game: both teams' win rates by game length.
//! * "Poke" isn't measured anywhere (Riot's data has no damage per minute): it stands for ranged
//!   against melee in a lane where neither side wins the fights.

use serde::Serialize;
use serde_json::{json, Value};

use crate::bundle::{Bundle, Role};
use crate::ddragon::Names;
use crate::draft::{DraftContext, Slot};
use crate::lanes::{power_curve, LANE_K};

/// Kills per game (mine, theirs) between two laners in one phase.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PhaseKills {
    pub games: u32,
    pub kills: f64,
    pub deaths: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Phase {
    /// first | six | end | mid | late (tips carry the same keys).
    pub key: String,
    pub label: String,
    pub from: i32,
    /// 0 = until the end.
    pub to: i32,
    pub stance: String,
    /// good | even | bad
    pub tone: String,
    pub why: String,
}

/// A neutral objective's first spawn, and when to be done shopping for it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Objective {
    pub name: String,
    pub at: i32,
    pub back_by: i32,
}

/// The purchase to save for on the first back.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FirstBack {
    pub item_ids: Vec<i32>,
    pub name: String,
    pub gold: f64,
}

/// Typical minute a 1st item is finished.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Spike {
    pub item_id: i32,
    pub item_name: String,
    pub minute: Option<f64>,
    pub enemy_minute: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GamePlan {
    pub champion: String,
    pub role: String,
    /// Lane opponent(s) by name; empty = unknown.
    pub against: Vec<String>,
    pub phases: Vec<Phase>,
    pub objectives: Vec<Objective>,
    pub first_back: Option<FirstBack>,
    pub spike: Option<Spike>,
}

/// (key, label, from, to) in minutes; the first three match the plant's `lanes.PHASES`.
const PHASES: [(&str, &str, i32, i32); 5] = [
    ("first", "First levels", 0, 4),
    ("six", "Around level 6", 4, 8),
    ("end", "End of lane", 8, 14),
    ("mid", "Mid game", 14, 25),
    ("late", "Late game", 25, 0),
];
/// Kill balance (mine − theirs, over all kills between us) that counts as winning the fights:
/// 56 against 44. Half the matchups are inside it.
const FIGHT_EDGE: f64 = 0.12;
/// Gold the lane usually moves in a phase before it counts (about the median matchup).
const GOLD_EDGE: [f64; 3] = [70.0, 80.0, 150.0];
/// Win chance in short games minus long games that makes a team early or late.
const CURVE_EDGE: f64 = 0.04;
/// Shop, walk and set up: be done with the back this long before the spawn.
const SETUP_MIN: i32 = 1;

fn mix(n: f64, obs: Option<f64>, prior: f64) -> f64 {
    obs.map_or(prior, |o| (n * o + LANE_K * prior) / (n + LANE_K))
}

/// Kills (mine, theirs) in lane phase `i`, shrunk towards what both do against anyone.
fn phase_kills(b: &Bundle, me: i32, enemy: i32, r: Role, i: usize) -> Option<(f64, f64)> {
    let row = |c: i32, e: i32| b.lane_phase.get(&(c, r, e)).map(|p| p[i]).filter(|p| p.games > 0);
    if let (Some(a), Some(e)) = (row(me, 0), row(enemy, 0)) {
        let x = row(me, enemy);
        let n = x.map_or(0.0, |x| x.games as f64);
        return Some((
            mix(n, x.map(|x| x.kills), (a.kills + e.deaths) / 2.0),
            mix(n, x.map(|x| x.deaths), (a.deaths + e.kills) / 2.0),
        ));
    }
    // Older statistics know the lane as a whole only.
    crate::matchup::fight(b, me, enemy, r).map(|f| (f.kill_first, f.death_first))
}

/// Gold the matchup usually moves between two minutes.
fn gold_swing(b: &Bundle, me: i32, enemy: i32, r: Role, from: i32, to: i32) -> Option<f64> {
    let curve = crate::matchup::curve(b, me, enemy, r);
    let at = |m: i32| if m == 0 { Some(0.0) } else { curve.iter().find(|p| p.minute == m).map(|p| p.gd) };
    Some(at(to)? - at(from)?)
}

/// Stance and tone from the kill balance (−1..1) and the gold swing.
fn lane_stance(role: Role, edge: f64, gold: f64, min_gold: f64, poke: bool) -> (&'static str, &'static str) {
    let side = |x: f64, t: f64| if x >= t { 1 } else if x <= -t { -1 } else { 0 };
    let (k, g) = (side(edge, FIGHT_EDGE), side(gold, min_gold));
    if role == Role::Jungle {
        return match (k, g) {
            (1, -1) => ("Fight", "good"),
            (1, _) => ("Invade", "good"),
            (-1, 1) => ("Farm", "even"),
            (-1, _) => ("Avoid 1v1s", "bad"),
            (_, 1) => ("Farm lead", "good"),
            (_, -1) => ("Play safe", "bad"),
            _ => ("Even", "even"),
        };
    }
    match (k, g) {
        (1, 1) => ("Bully", "good"),
        (1, _) => ("All-in", "good"),
        (0, 1) if poke => ("Poke", "good"),
        (0, 1) => ("Push", "good"),
        (-1, 1) if poke => ("Poke", "even"),
        (-1, 1) => ("Farm", "even"),
        (0, 0) if poke => ("Poke", "even"),
        (0, -1) | (-1, 0) => ("Play safe", "bad"),
        (-1, -1) => ("Survive", "bad"),
        _ => ("Even", "even"),
    }
}

fn signed(x: f64) -> String {
    let r = (x / 10.0).round() * 10.0;
    if r == 0.0 { "even gold".into() } else { format!("{}{:.0} gold", if r > 0.0 { "+" } else { "−" }, r.abs()) }
}

/// My lane's pairs (mine, theirs, role): two in bot lane, one elsewhere.
fn pairs(me: Slot, allies: &[Slot], enemies: &[Slot]) -> Vec<(i32, i32, Role)> {
    let of = |team: &[Slot], r: Role| team.iter().find(|s| s.role == r).map(|s| s.champ);
    let roles: &[Role] = match me.role {
        Role::Bottom | Role::Utility => &[Role::Bottom, Role::Utility],
        Role::Top => &[Role::Top],
        Role::Jungle => &[Role::Jungle],
        Role::Middle => &[Role::Middle],
    };
    roles
        .iter()
        .filter_map(|&r| {
            let mine = if r == me.role { Some(me.champ) } else { of(allies, r) };
            Some((mine?, of(enemies, r)?, r))
        })
        .collect()
}

fn lane_phases(b: &Bundle, me: Slot, lane: &[(i32, i32, Role)]) -> Vec<Phase> {
    if !lane.iter().any(|p| p.2 == me.role) {
        return Vec::new();
    }
    let names: Vec<String> = lane.iter().map(|p| b.name(p.1)).collect();
    let ranged = |c: i32, r: Role| crate::teamcomp::profile(b, c, r).ranged;
    let poke = lane.iter().any(|&(m, e, r)| r == me.role && ranged(m, r) && !ranged(e, r));
    PHASES[..3]
        .iter()
        .enumerate()
        .filter_map(|(i, &(key, label, from, to))| {
            let kd: Vec<(f64, f64)> = lane.iter().filter_map(|&(m, e, r)| phase_kills(b, m, e, r, i)).collect();
            let (k, d) = kd.iter().fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
            if kd.is_empty() || k + d <= 0.0 {
                return None;
            }
            // The support earns little: the carry's gold tells how bot lane goes.
            let gold = lane.iter().filter(|p| p.2 != Role::Utility).find_map(|&(m, e, r)| gold_swing(b, m, e, r, from, to));
            let edge = (k - d) / (k + d);
            let (stance, tone) = lane_stance(me.role, edge, gold.unwrap_or(0.0), GOLD_EDGE[i], poke);
            let share = (k / (k + d) * 100.0).round();
            let gold = gold.map(|g| format!(" · {} by {to} min", signed(g))).unwrap_or_default();
            Some(Phase {
                key: key.into(),
                label: label.into(),
                from,
                to,
                stance: stance.into(),
                tone: tone.into(),
                why: format!("{share:.0}% of kills go your way vs {}{gold}", names.join(" + ")),
            })
        })
        .collect()
}

fn team_phases(b: &Bundle, ours: &[Slot], theirs: &[Slot]) -> Vec<Phase> {
    if ours.len() < 5 || theirs.len() < 5 {
        return Vec::new();
    }
    let Some(p) = power_curve(b, ours, theirs).map(|c| c.ours).filter(|p| p.len() == 4) else { return Vec::new() };
    let (short, long) = (p[0], (p[2] + p[3]) / 2.0);
    let d = short - long;
    let pct = |x: f64| (x * 100.0).round();
    let (mid, late) = if d >= CURVE_EDGE {
        (("Force it", "good"), if long < 0.48 { ("Careful", "bad") } else { ("Even", "even") })
    } else if d <= -CURVE_EDGE {
        (if short < 0.48 { ("Stall", "bad") } else { ("Even", "even") }, ("Take fights", "good"))
    } else {
        (("Even", "even"), ("Even", "even"))
    };
    PHASES[3..]
        .iter()
        .zip([(mid, "in games under 25 min", short, long, "after 30"), (late, "in games over 30 min", long, short, "before 25")])
        .map(|(&(key, label, from, to), ((stance, tone), when, here, other, there))| Phase {
            key: key.into(),
            label: label.into(),
            from,
            to,
            stance: stance.into(),
            tone: tone.into(),
            why: format!("your team wins {:.0}% {when}, {:.0}% {there}", pct(here), pct(other)),
        })
        .collect()
}

/// First spawns that concern my lane (patch 26: dragon 5:00, grubs 8:00, herald 15:00, baron 20:00).
fn objectives(role: Role) -> Vec<Objective> {
    let top = role == Role::Top;
    let bot = matches!(role, Role::Bottom | Role::Utility);
    [("Dragon", 5, !top), ("Voidgrubs", 8, !bot), ("Rift Herald", 15, true), ("Baron", 20, true)]
        .into_iter()
        .filter(|o| o.2)
        .map(|(name, at, _)| Objective { name: name.into(), at, back_by: at - SETUP_MIN })
        .collect()
}

/// The plan for a draft. `classic` = the normal rift game (Swiftplay has other spawn times).
pub fn game_plan(b: &Bundle, names: &Names, ctx: &DraftContext, classic: bool) -> Option<GamePlan> {
    let me = ctx.me_slot()?;
    let lane = pairs(me, &ctx.allies, &ctx.enemies);
    let mut ours = ctx.allies.clone();
    ours.push(me);
    let mut phases = lane_phases(b, me, &lane);
    phases.extend(team_phases(b, &ours, &ctx.enemies));

    let enemy_ids: Vec<i32> = ctx.enemies.iter().map(|s| s.champ).collect();
    let build = crate::buildpath::build_path(b, names, me.champ, me.role, &enemy_ids, &Default::default(), false);
    // The branch of the best 1st item, as in the build panel.
    let steps = build.as_ref().map(|p| p.branches.first().map_or(&p.steps, |x| &x.steps));
    let step = |kind: &str| steps.and_then(|s| s.iter().find(|x| x.kind == kind));
    let first_back = step("back").and_then(|s| {
        let best = s.options.iter().find(|o| s.target != 0 && o.item_id == s.target);
        let o = best.or_else(|| s.options.iter().max_by(|a, b| a.wpa.total_cmp(&b.wpa)))?;
        let item_ids = std::iter::once(o.item_id).chain(o.extra_ids.iter().copied()).collect();
        Some(FirstBack { item_ids, name: o.item_name.clone(), gold: o.gold })
    });
    let foe = lane.iter().find(|p| p.2 == me.role).map(|p| p.1);
    let spike = build.as_ref().and_then(|p| p.branches.first().map(|x| x.item_id)).or_else(|| step("item1")?.options.first().map(|o| o.item_id)).map(|id| {
        let mine = b.item_wpa.get(&(me.champ, me.role)).into_iter().flatten().find(|r| r.slot == 1 && r.item_id == id && r.avg_minute > 0.0);
        Spike {
            item_id: id,
            item_name: names.item(id),
            minute: mine.map(|r| r.avg_minute),
            enemy_minute: foe.and_then(|e| crate::m5::first_item_minute(b, e, me.role)).map(|x| x.0),
        }
    });
    Some(GamePlan {
        champion: b.name(me.champ),
        role: me.role.as_str().into(),
        against: lane.iter().map(|p| b.name(p.1)).collect(),
        phases,
        objectives: if classic { objectives(me.role) } else { Vec::new() },
        first_back,
        spike,
    })
}

/// The plan as numbers for the written tips.
pub fn for_tips(p: &GamePlan) -> Value {
    json!({
        "phases": p.phases.iter().map(|x| json!({
            "phase": x.key, "minutes": if x.to > 0 { format!("{}-{}", x.from, x.to) } else { format!("{}+", x.from) },
            "stance": x.stance, "why": x.why})).collect::<Vec<_>>(),
        "first_back": p.first_back.as_ref().map(|f| json!({"buy": f.name, "gold": f.gold})),
        "first_item": p.spike.as_ref().map(|s| json!({"item": s.item_name, "minute": s.minute.map(f64::round),
            "opponent_minute": s.enemy_minute.map(f64::round)})),
        "objectives": p.objectives.iter().map(|o| json!({"name": o.name, "first_spawn_min": o.at, "back_by_min": o.back_by})).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(champ: i32, role: Role) -> Slot {
        Slot { champ, role }
    }

    fn rows(k: [(f64, f64); 3]) -> [PhaseKills; 3] {
        k.map(|(kills, deaths)| PhaseKills { games: 1000, kills, deaths })
    }

    #[test]
    fn stances_follow_kills_and_gold() {
        let s = |e: f64, g: f64, poke: bool| lane_stance(Role::Middle, e, g, 80.0, poke).0;
        assert_eq!(s(0.3, 200.0, false), "Bully");
        assert_eq!(s(0.3, -200.0, false), "All-in");
        assert_eq!(s(0.0, 200.0, true), "Poke");
        assert_eq!(s(0.0, 200.0, false), "Push");
        assert_eq!(s(-0.3, 200.0, false), "Farm");
        assert_eq!(s(-0.3, 0.0, true), "Play safe");
        assert_eq!(s(-0.3, -200.0, true), "Survive");
        assert_eq!(s(0.05, 20.0, true), "Poke");
        assert_eq!(s(0.05, 20.0, false), "Even");
        assert_eq!(lane_stance(Role::Jungle, 0.3, 0.0, 80.0, false).0, "Invade");
    }

    #[test]
    fn phases_differ_and_mirror() {
        let m = Role::Middle;
        let mut b = Bundle::default();
        b.lane_phase.insert((1, m, 0), rows([(0.2, 0.5), (0.5, 0.5), (0.9, 0.4)]));
        b.lane_phase.insert((2, m, 0), rows([(0.5, 0.2), (0.5, 0.5), (0.4, 0.9)]));
        b.lane_curve.insert((1, m, 0), vec![(4, 900, -100.0), (8, 900, -100.0), (14, 900, 200.0)]);
        b.lane_curve.insert((2, m, 0), vec![(4, 900, 100.0), (8, 900, 100.0), (14, 900, -200.0)]);
        let of = |me: i32, e: i32| {
            lane_phases(&b, slot(me, m), &[(me, e, m)]).into_iter().map(|p| p.stance).collect::<Vec<_>>()
        };
        assert_eq!(of(1, 2), ["Survive", "Even", "Bully"]);
        assert_eq!(of(2, 1), ["Bully", "Even", "Survive"]);
        // Lane opponent unknown: no lane phases, nothing made up.
        assert!(lane_phases(&b, slot(1, m), &[]).is_empty());
    }

    #[test]
    fn bot_lane_counts_both_pairs() {
        let (bot, sup) = (Role::Bottom, Role::Utility);
        let me = slot(1, bot);
        let p = pairs(me, &[slot(3, sup)], &[slot(2, bot), slot(4, sup)]);
        assert_eq!(p, vec![(1, 2, bot), (3, 4, sup)]);
        assert_eq!(pairs(slot(3, sup), &[me], &[slot(2, bot), slot(4, sup)]), p);
        let mut b = Bundle::default();
        b.lane_phase.insert((1, bot, 0), rows([(0.3, 0.3); 3]));
        b.lane_phase.insert((2, bot, 0), rows([(0.3, 0.3); 3]));
        b.lane_phase.insert((3, sup, 0), rows([(0.5, 0.1); 3]));
        b.lane_phase.insert((4, sup, 0), rows([(0.1, 0.5); 3]));
        assert!(lane_phases(&b, me, &p).iter().all(|x| x.stance == "All-in"));
        assert!(lane_phases(&b, me, &p[..1]).iter().all(|x| x.stance == "Even"));
    }

    #[test]
    fn objectives_per_lane() {
        let of = |r: Role| objectives(r).into_iter().map(|o| (o.name, o.at, o.back_by)).collect::<Vec<_>>();
        assert_eq!(of(Role::Bottom)[0], ("Dragon".into(), 5, 4));
        assert!(of(Role::Top).iter().all(|o| o.0 != "Dragon"));
        assert!(of(Role::Utility).iter().all(|o| o.0 != "Voidgrubs"));
        assert_eq!(of(Role::Jungle).len(), 4);
    }
}
