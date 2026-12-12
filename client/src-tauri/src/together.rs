//! Duo stats: how me and my duo do when we play together, from the profile's
//! per-game rows (schema v3). Only our own games are used; nothing about other
//! players. A game counts as "together" when both of us are on the same team.

use std::collections::HashMap;

use serde::Serialize;

use crate::bundle::{Bundle, OwnGame, Profile, Role};
use crate::draft::sigmoid;

/// Pseudo-games that pull a pair's or role combo's win rate towards our overall
/// win rate together before ranking them (small samples are noisy).
pub const SHRINK_K: f64 = 10.0;
/// A pair needs this many games to be tagged best/weakest.
pub const TAG_MIN_GAMES: u32 = 3;
/// "With vs without" is only shown when both sides have this many games.
pub const LIFT_MIN_GAMES: u32 = 10;
const RECENT: usize = 20;
const MAX_PAIRS: usize = 40;

#[derive(Debug, Clone, Copy, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub games: u32,
    pub wins: u32,
}

impl Record {
    fn add(&mut self, win: bool) {
        self.games += 1;
        self.wins += win as u32;
    }

    fn wr(&self) -> Option<f64> {
        (self.games > 0).then(|| self.wins as f64 / self.games as f64)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuoCombo {
    pub me_role: String,
    pub duo_role: String,
    pub games: u32,
    pub wins: u32,
    /// Shrunk win rate minus our overall win rate together, in points.
    pub score_pp: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuoPair {
    pub me_champion_id: i32,
    pub me_champion_name: String,
    pub me_role: String,
    pub duo_champion_id: i32,
    pub duo_champion_name: String,
    pub duo_role: String,
    pub games: u32,
    pub wins: u32,
    /// Shrunk win rate minus our overall win rate together, in points.
    pub score_pp: f64,
    /// How this pair does in general this patch (bundle synergy), in points; None if unknown.
    pub synergy_pp: Option<f64>,
    /// Epoch milliseconds of the last game on this pair.
    pub last_ts: i64,
    /// "best" or "weakest" (among pairs with enough games).
    pub tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuoQueue {
    pub queue: i32,
    pub games: u32,
    pub wins: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuoReport {
    /// Window in days (None = everything stored).
    pub days: Option<u32>,
    pub together: Record,
    /// My games without my duo on my team.
    pub me_solo: Record,
    /// My duo's games without me on their team.
    pub duo_solo: Record,
    /// Games where we were on opposite teams (not counted anywhere else).
    pub opposed: u32,
    /// My win rate with my duo minus my win rate without, in points.
    pub lift_pp: Option<f64>,
    pub roles: Vec<DuoCombo>,
    pub pairs: Vec<DuoPair>,
    pub queues: Vec<DuoQueue>,
    /// Last games together, oldest first (true = win).
    pub recent: Vec<bool>,
    /// Epoch milliseconds of the first and last game together.
    pub first_ts: i64,
    pub last_ts: i64,
    /// Shown instead of the report when there's nothing to show.
    pub note: Option<String>,
}

fn shrunk_pp(r: Record, base: f64) -> f64 {
    let p = (r.wins as f64 + SHRINK_K * base) / (r.games as f64 + SHRINK_K);
    ((p - base) * 1000.0).round() / 10.0
}

fn pct(x: f64) -> f64 {
    (x * 1000.0).round() / 10.0
}

pub fn report(
    bundle: Option<&Bundle>,
    profile: &Profile,
    name: &dyn Fn(i32) -> String,
    now_ms: i64,
    days: Option<u32>,
) -> DuoReport {
    let mut out = DuoReport { days, ..Default::default() };
    if profile.games.is_empty() {
        out.note = Some("No per-game history in the profile yet. It arrives with the next plant profile build.".into());
        return out;
    }
    let cut = days.map_or(i64::MIN, |d| now_ms - d as i64 * 86_400_000);
    // match -> (me, duo)
    let mut by_match: HashMap<&str, (Option<&OwnGame>, Option<&OwnGame>)> = HashMap::new();
    for g in profile.games.iter().filter(|g| g.start_ts >= cut) {
        let e = by_match.entry(g.match_id.as_str()).or_default();
        if g.owner == "me" {
            e.0 = Some(g);
        } else {
            e.1 = Some(g);
        }
    }
    let mut together: Vec<(&OwnGame, &OwnGame)> = Vec::new();
    for (_, (me, duo)) in by_match {
        match (me, duo) {
            (Some(m), Some(d)) if m.team == d.team => together.push((m, d)),
            (Some(_), Some(_)) => out.opposed += 1,
            (Some(m), None) => out.me_solo.add(m.win),
            (None, Some(d)) => out.duo_solo.add(d.win),
            (None, None) => {}
        }
    }
    together.sort_by(|a, b| (a.0.start_ts, &a.0.match_id).cmp(&(b.0.start_ts, &b.0.match_id)));
    for (m, _) in &together {
        out.together.add(m.win);
    }
    if together.is_empty() {
        out.note = Some(match days {
            Some(d) => format!("No games together in the last {d} days."),
            None => "No games together yet.".into(),
        });
        return out;
    }
    out.first_ts = together.first().map_or(0, |g| g.0.start_ts);
    out.last_ts = together.last().map_or(0, |g| g.0.start_ts);
    out.recent = together.iter().rev().take(RECENT).rev().map(|(m, _)| m.win).collect();
    let base = out.together.wr().unwrap_or(0.5);
    if out.together.games >= LIFT_MIN_GAMES && out.me_solo.games >= LIFT_MIN_GAMES {
        out.lift_pp = Some(pct(base - out.me_solo.wr().unwrap_or(0.5)));
    }

    let mut roles: HashMap<(String, String), Record> = HashMap::new();
    let mut pairs: HashMap<(i32, String, i32, String), (Record, i64)> = HashMap::new();
    let mut queues: HashMap<i32, Record> = HashMap::new();
    for (m, d) in &together {
        roles.entry((m.role.clone(), d.role.clone())).or_default().add(m.win);
        let p = pairs.entry((m.champion_id, m.role.clone(), d.champion_id, d.role.clone())).or_default();
        p.0.add(m.win);
        p.1 = p.1.max(m.start_ts);
        queues.entry(m.queue).or_default().add(m.win);
    }

    out.roles = roles
        .into_iter()
        .map(|((me_role, duo_role), r)| DuoCombo { me_role, duo_role, games: r.games, wins: r.wins, score_pp: shrunk_pp(r, base) })
        .collect();
    out.roles.sort_by(|a, b| b.games.cmp(&a.games).then(b.score_pp.total_cmp(&a.score_pp)));

    let synergy = |c1: i32, r1: &str, c2: i32, r2: &str| -> Option<f64> {
        let b = bundle?;
        let (r1, r2) = (Role::parse(r1)?, Role::parse(r2)?);
        if !b.champ_role.contains_key(&(c1, r1)) || !b.champ_role.contains_key(&(c2, r2)) {
            return None;
        }
        Some(pct(sigmoid(b.pair_scale * b.synergy(c1, r1, c2, r2)) - 0.5))
    };
    out.pairs = pairs
        .into_iter()
        .map(|((c1, r1, c2, r2), (r, last))| DuoPair {
            me_champion_id: c1,
            me_champion_name: name(c1),
            duo_champion_id: c2,
            duo_champion_name: name(c2),
            synergy_pp: synergy(c1, &r1, c2, &r2),
            me_role: r1,
            duo_role: r2,
            games: r.games,
            wins: r.wins,
            score_pp: shrunk_pp(r, base),
            last_ts: last,
            tag: None,
        })
        .collect();
    out.pairs.sort_by(|a, b| b.games.cmp(&a.games).then(b.last_ts.cmp(&a.last_ts)));
    let tagged = |pairs: &[DuoPair], best: bool| -> Option<usize> {
        pairs
            .iter()
            .enumerate()
            .filter(|(_, p)| p.games >= TAG_MIN_GAMES && if best { p.score_pp > 0.0 } else { p.score_pp < 0.0 })
            .max_by(|a, b| if best { a.1.score_pp.total_cmp(&b.1.score_pp) } else { b.1.score_pp.total_cmp(&a.1.score_pp) })
            .map(|(i, _)| i)
    };
    if let Some(i) = tagged(&out.pairs, true) {
        out.pairs[i].tag = Some("best".into());
    }
    if let Some(i) = tagged(&out.pairs, false) {
        out.pairs[i].tag = Some("weakest".into());
    }
    // keep tagged pairs even when the list is cut
    let mut i = 0;
    out.pairs.retain(|p| {
        i += 1;
        i <= MAX_PAIRS || p.tag.is_some()
    });

    out.queues = queues.into_iter().map(|(queue, r)| DuoQueue { queue, games: r.games, wins: r.wins }).collect();
    out.queues.sort_by(|a, b| b.games.cmp(&a.games));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(m: &str, owner: &str, ts: i64, champ: i32, role: &str, team: i32, win: bool) -> OwnGame {
        OwnGame {
            match_id: m.into(),
            owner: owner.into(),
            start_ts: ts,
            queue: 420,
            champion_id: champ,
            role: role.into(),
            team,
            win,
            ..Default::default()
        }
    }

    fn profile() -> Profile {
        let mut games = Vec::new();
        // 12 games together: Ahri MIDDLE + Lee Sin JUNGLE 8 (6 wins), Lux MIDDLE + Lee 4 (1 win)
        for i in 0..12 {
            let (c, win) = if i < 8 { (103, i < 6) } else { (99, i == 8) };
            let m = format!("EUW1_{i}");
            games.push(g(&m, "me", 1000 + i, c, "MIDDLE", 100, win));
            games.push(g(&m, "duo", 1000 + i, 64, "JUNGLE", 100, win));
        }
        // 10 solo games for me (3 wins), 2 solo for duo, 1 on opposite teams
        for i in 0..10 {
            games.push(g(&format!("EUW1_s{i}"), "me", 500 + i, 103, "MIDDLE", 100, i < 3));
        }
        games.push(g("EUW1_d0", "duo", 600, 64, "JUNGLE", 200, true));
        games.push(g("EUW1_d1", "duo", 601, 64, "JUNGLE", 200, false));
        games.push(g("EUW1_x", "me", 700, 103, "MIDDLE", 100, true));
        games.push(g("EUW1_x", "duo", 700, 64, "JUNGLE", 200, false));
        Profile { games, ..Default::default() }
    }

    #[test]
    fn splits_together_solo_and_opposed() {
        let r = report(None, &profile(), &|c| format!("C{c}"), 2000, None);
        assert_eq!(r.together, Record { games: 12, wins: 7 });
        assert_eq!(r.me_solo, Record { games: 10, wins: 3 });
        assert_eq!(r.duo_solo, Record { games: 2, wins: 1 });
        assert_eq!(r.opposed, 1);
        // 7/12 together vs 3/10 without
        assert_eq!(r.lift_pp, Some(28.3));
        assert_eq!(r.roles.len(), 1);
        assert_eq!(r.recent.len(), 12);
        assert_eq!(r.pairs[0].me_champion_id, 103);
        assert_eq!(r.pairs[0].tag.as_deref(), Some("best"));
        assert_eq!(r.pairs[1].tag.as_deref(), Some("weakest"));
        assert!(r.pairs[0].synergy_pp.is_none());
    }

    #[test]
    fn window_filters_old_games() {
        let r = report(None, &profile(), &|c| format!("C{c}"), 1000 + 86_400_000, Some(1));
        assert_eq!(r.together.games, 12); // all together games are inside the last day
        assert_eq!(r.me_solo.games, 0);
        let r = report(None, &profile(), &|c| format!("C{c}"), 10 * 86_400_000, Some(1));
        assert_eq!(r.together.games, 0);
        assert!(r.note.is_some());
    }
}
