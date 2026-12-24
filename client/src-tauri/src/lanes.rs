//! Lane phase and game-length statistics (bundle schema v6).
//!
//! * Econ / snowball: how a champion does after a lost or won lane, compared with the average
//!   champion in its role (win-probability points). Used as a small draft term: when blind or in a
//!   losing lane, resilient champions get a bonus; in a winning lane, snowballers do.
//! * Lane forecast: expected gold/XP/CS difference at 15 minutes for a matchup, shrunk towards the
//!   additive prior `me vs anyone − enemy vs anyone` so rare matchups stay sensible.
//! * Power curve: a team's win chance per game-length bucket, from each champion's shrunk win-rate
//!   deviation in that bucket.

use std::collections::HashMap;

use serde::Serialize;

use crate::bundle::{Bundle, Role};
use crate::draft::{sigmoid, Slot};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Econ {
    pub games: u32,
    pub behind: u32,
    pub ahead: u32,
    pub econ_pp: f64,
    pub snowball_pp: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LaneStat {
    pub games: u32,
    pub gd10: f64,
    pub gd15: f64,
    pub xpd15: f64,
    pub csd15: f64,
    pub ahead15: f64,
}

/// Pseudo-games of prior in a lane forecast.
pub const LANE_K: f64 = 40.0;
/// Log-odds per econ/snowball point in the draft term (before the matchup weight).
pub const ECON_SCALE: f64 = 0.25 * 0.04;
/// Lane forecast thresholds (share of games ahead at 15) for "winning" / "losing" lane.
pub const WINNING_LANE: f64 = 0.55;
pub const LOSING_LANE: f64 = 0.45;
/// Game-length bucket labels when the bundle meta has none.
pub const DEFAULT_BUCKETS: [&str; 4] = ["<25", "25–30", "30–35", "35+"];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaneForecast {
    pub gd15: f64,
    pub xpd15: f64,
    pub csd15: f64,
    /// Chance to be ahead in gold at 15 (0–1).
    pub ahead15: f64,
    /// Games of this exact matchup behind the estimate (0 = prior only).
    pub games: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaneRow {
    pub role: String,
    pub ours: i32,
    pub theirs: i32,
    /// From our side; `None` until both laners are known.
    pub forecast: Option<LaneForecast>,
    /// Econ / snowball of each laner (pp), when known.
    pub ours_econ: Option<[f64; 2]>,
    pub theirs_econ: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PowerCurve {
    pub labels: Vec<String>,
    /// Our win chance per bucket (0–1) from the champions known so far.
    pub ours: Vec<f64>,
    /// Short read: where we are stronger.
    pub note: String,
}

impl Bundle {
    pub fn econ(&self, c: i32, r: Role) -> Option<Econ> {
        self.econ.get(&(c, r)).copied()
    }
}

/// Expected lane from `me`'s side against `enemy` in the same role.
pub fn forecast(b: &Bundle, me: i32, enemy: i32, r: Role) -> Option<LaneForecast> {
    let a = b.lane_champ.get(&(me, r))?;
    let e = b.lane_champ.get(&(enemy, r))?;
    let prior = LaneStat {
        games: 0,
        gd10: a.gd10 - e.gd10,
        gd15: a.gd15 - e.gd15,
        xpd15: a.xpd15 - e.xpd15,
        csd15: a.csd15 - e.csd15,
        ahead15: (0.5 + (a.ahead15 - 0.5) - (e.ahead15 - 0.5)).clamp(0.02, 0.98),
    };
    let m = b.lane_matchup.get(&(me, r, enemy)).copied();
    let n = m.map_or(0, |m| m.games) as f64;
    let mix = |obs: Option<f64>, pri: f64| match obs {
        Some(o) => (n * o + LANE_K * pri) / (n + LANE_K),
        None => pri,
    };
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    Some(LaneForecast {
        gd15: mix(m.map(|m| m.gd15), prior.gd15).round(),
        xpd15: mix(m.map(|m| m.xpd15), prior.xpd15).round(),
        csd15: r1(mix(m.map(|m| m.csd15), prior.csd15)),
        ahead15: (mix(m.map(|m| m.ahead15), prior.ahead15) * 1000.0).round() / 1000.0,
        games: n as u32,
    })
}

/// Econ/snowball draft term (log-odds, before the matchup weight) and its label.
/// Blind or losing lane: resilience counts; winning lane: converting the lead counts.
pub fn econ_term(b: &Bundle, c: i32, r: Role, enemies: &[Slot]) -> Option<(f64, String)> {
    let e = b.econ(c, r)?;
    let lane = enemies.iter().find(|s| s.role == r);
    let (pp, what) = match lane.and_then(|s| forecast(b, c, s.champ, r)) {
        None if lane.is_some() => return None,
        None => (e.econ_pp, if e.econ_pp >= 0.0 { "holds up if countered" } else { "falls off if countered" }),
        Some(f) if f.ahead15 >= WINNING_LANE => {
            (e.snowball_pp, if e.snowball_pp >= 0.0 { "snowballs a winning lane" } else { "converts leads poorly" })
        }
        Some(f) if f.ahead15 <= LOSING_LANE => {
            (e.econ_pp, if e.econ_pp >= 0.0 { "holds up in a losing lane" } else { "falls off in a losing lane" })
        }
        Some(_) => return None,
    };
    let t = ECON_SCALE * pp;
    (t.abs() >= 0.002).then(|| (t, what.to_string()))
}

/// One row per role: our laner vs theirs, with the forecast when both are known.
pub fn lanes(b: &Bundle, ours: &[Slot], theirs: &[Slot]) -> Vec<LaneRow> {
    if b.lane_champ.is_empty() {
        return Vec::new();
    }
    Role::ALL
        .iter()
        .map(|&r| {
            let o = ours.iter().find(|s| s.role == r).map_or(0, |s| s.champ);
            let t = theirs.iter().find(|s| s.role == r).map_or(0, |s| s.champ);
            let ec = |c: i32| b.econ(c, r).map(|e| [e.econ_pp, e.snowball_pp]);
            LaneRow {
                role: r.as_str().into(),
                ours: o,
                theirs: t,
                forecast: (o != 0 && t != 0).then(|| forecast(b, o, t, r)).flatten(),
                ours_econ: (o != 0).then(|| ec(o)).flatten(),
                theirs_econ: (t != 0).then(|| ec(t)).flatten(),
            }
        })
        .collect()
}

/// Our win chance per game-length bucket from the champions known so far.
pub fn power_curve(b: &Bundle, ours: &[Slot], theirs: &[Slot]) -> Option<PowerCurve> {
    if b.curve.is_empty() || (ours.is_empty() && theirs.is_empty()) {
        return None;
    }
    let n = b.curve_labels.len();
    let sum = |team: &[Slot], i: usize| -> f64 {
        team.iter().filter_map(|s| b.curve.get(&(s.champ, s.role)).and_then(|d| d.get(i))).sum()
    };
    let ours_p: Vec<f64> =
        (0..n).map(|i| (sigmoid(sum(ours, i) - sum(theirs, i)) * 1000.0).round() / 1000.0).collect();
    let note = curve_note(&b.curve_labels, &ours_p);
    Some(PowerCurve { labels: b.curve_labels.clone(), ours: ours_p, note })
}

fn curve_note(labels: &[String], p: &[f64]) -> String {
    if p.is_empty() {
        return String::new();
    }
    let (first, last) = (p[0], p[p.len() - 1]);
    let best = p.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |x| x.0);
    // Where the last change of favourite happens; only a real one when the ends disagree.
    let cross = p.windows(2).rposition(|w| (w[0] >= 0.5) != (w[1] >= 0.5)).filter(|_| (first >= 0.5) != (last >= 0.5));
    match cross {
        _ if (last - first).abs() < 0.03 => {
            format!("Even across game lengths ({}% {})", (first * 100.0).round(), if first >= 0.5 { "for us" } else { "" })
                .trim_end()
                .replace(" )", ")")
        }
        Some(i) if first > last => format!("Stronger early: try to end before {} min", labels[i + 1].trim_end_matches('+')),
        Some(i) => format!("Stronger late: survive until {} min", labels[i + 1].trim_end_matches('+')),
        None if last > first => format!("Gets better the longer it goes (best at {} min)", labels[best]),
        None => format!("Best early (at {} min); falls off later", labels[best]),
    }
}

/// Parse the bucket labels from meta `lanes.curve_buckets` ([[lo, hi], …] minutes).
pub fn bucket_labels(meta: Option<&serde_json::Value>) -> Vec<String> {
    let parsed: Option<Vec<String>> = meta
        .and_then(|m| m.get("curve_buckets"))
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| {
                    let lo = x.get(0)?.as_i64()?;
                    let hi = x.get(1)?.as_i64()?;
                    Some(if lo == 0 { format!("<{hi}") } else if hi >= 999 { format!("{lo}+") } else { format!("{lo}–{hi}") })
                })
                .collect()
        });
    parsed.filter(|v| !v.is_empty()).unwrap_or_else(|| DEFAULT_BUCKETS.iter().map(|s| s.to_string()).collect())
}

pub type CurveMap = HashMap<(i32, Role), Vec<f64>>;

#[cfg(test)]
mod tests {
    use super::*;

    fn stat(games: u32, gd15: f64, ahead15: f64) -> LaneStat {
        LaneStat { games, gd15, ahead15, ..Default::default() }
    }

    fn bundle() -> Bundle {
        let mut b = Bundle { curve_labels: bucket_labels(None), ..Default::default() };
        let m = Role::Middle;
        b.lane_champ.insert((1, m), stat(500, 300.0, 0.6));
        b.lane_champ.insert((2, m), stat(500, -200.0, 0.4));
        b.lane_champ.insert((3, m), stat(500, 0.0, 0.5));
        b.econ.insert((1, m), Econ { econ_pp: -3.0, snowball_pp: 4.0, ..Default::default() });
        b.econ.insert((3, m), Econ { econ_pp: 5.0, snowball_pp: -1.0, ..Default::default() });
        b
    }

    #[test]
    fn forecast_uses_prior_then_matchup() {
        let mut b = bundle();
        let f = forecast(&b, 1, 2, Role::Middle).unwrap();
        assert_eq!((f.gd15, f.games), (500.0, 0), "prior = 300 − (−200)");
        assert!((f.ahead15 - 0.7).abs() < 1e-9);
        // 40 real games at −100 pull it halfway (k = 40).
        b.lane_matchup.insert((1, Role::Middle, 2), stat(40, -100.0, 0.3));
        let f = forecast(&b, 1, 2, Role::Middle).unwrap();
        assert_eq!((f.gd15, f.games), (200.0, 40));
        assert!(forecast(&b, 1, 9, Role::Middle).is_none(), "unknown enemy");
    }

    #[test]
    fn econ_term_by_lane_state() {
        let b = bundle();
        let mid = |c| vec![Slot { champ: c, role: Role::Middle }];
        // Blind: resilience counts (3 holds up, 1 falls off).
        assert!(econ_term(&b, 3, Role::Middle, &[]).unwrap().0 > 0.0);
        assert!(econ_term(&b, 1, Role::Middle, &[]).unwrap().0 < 0.0);
        // 1 vs 2: winning lane (70% ahead) → snowball +4 counts.
        let (t, label) = econ_term(&b, 1, Role::Middle, &mid(2)).unwrap();
        assert!(t > 0.0 && label.contains("snowball"), "{label}");
        // 3 vs 1: losing lane (40% ahead) → econ +5 counts.
        let (t, label) = econ_term(&b, 3, Role::Middle, &mid(1)).unwrap();
        assert!(t > 0.0 && label.contains("losing lane"), "{label}");
    }

    #[test]
    fn curve_note_follows_the_ends() {
        let l: Vec<String> = ["0-25", "25-30", "30-35", "35+"].map(String::from).into();
        let note = |p: [f64; 4]| curve_note(&l, &p);
        assert!(note([0.52, 0.49, 0.51, 0.53]).starts_with("Even"), "{}", note([0.52, 0.49, 0.51, 0.53]));
        assert!(note([0.55, 0.49, 0.51, 0.46]).starts_with("Stronger early: try to end before 35"));
        assert!(note([0.46, 0.51, 0.49, 0.56]).starts_with("Stronger late: survive until 35"));
        assert!(note([0.52, 0.49, 0.53, 0.58]).starts_with("Gets better"));
        assert!(note([0.60, 0.57, 0.55, 0.53]).starts_with("Best early"));
    }

    #[test]
    fn power_curve_reads_crossover() {
        let mut b = bundle();
        b.curve.insert((1, Role::Middle), vec![0.3, 0.1, -0.1, -0.3]);
        let c = power_curve(&b, &[Slot { champ: 1, role: Role::Middle }], &[]).unwrap();
        assert!(c.ours[0] > 0.5 && c.ours[3] < 0.5);
        assert!(c.note.starts_with("Stronger early"), "{}", c.note);
        let c = power_curve(&b, &[], &[Slot { champ: 1, role: Role::Middle }]).unwrap();
        assert!(c.note.starts_with("Stronger late"), "{}", c.note);
    }
}
