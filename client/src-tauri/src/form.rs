//! Account analysis ("form"): my per-game numbers from the review export,
//! compared with the bundle's benchmark for the same champion and role.
//!
//! Each game-metric becomes a score `z = (mine − typical) / sd`, flipped so
//! that positive is always better (fewer early deaths, earlier first item).
//! The report averages those over my last games, per metric and per champion,
//! and names the weakest metrics as focus points. Only my and my duo's games.

use std::collections::HashMap;

use serde::Serialize;

use crate::bundle::Role;
use crate::review::Review;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Bench {
    pub games: u32,
    pub avg: f64,
    pub sd: f64,
}

pub struct MetricDef {
    pub key: &'static str,
    pub label: &'static str,
    /// "", "%", "min", "g"
    pub unit: &'static str,
    pub lower_is_better: bool,
}

pub const METRICS: &[MetricDef] = &[
    MetricDef { key: "cs10", label: "CS at 10", unit: "", lower_is_better: false },
    MetricDef { key: "gd15", label: "Gold diff at 15", unit: "g", lower_is_better: false },
    MetricDef { key: "xpd15", label: "XP diff at 15", unit: "", lower_is_better: false },
    MetricDef { key: "csd15", label: "CS diff at 15", unit: "", lower_is_better: false },
    MetricDef { key: "deaths14", label: "Deaths before 14", unit: "", lower_is_better: true },
    MetricDef { key: "vision_pm", label: "Vision per minute", unit: "", lower_is_better: false },
    MetricDef { key: "kp", label: "Kill participation", unit: "%", lower_is_better: false },
    MetricDef { key: "dmg_pm", label: "Damage per minute", unit: "", lower_is_better: false },
    MetricDef { key: "item1_min", label: "First item", unit: "min", lower_is_better: true },
];

/// This many focus points (weakest metrics) and strengths (strongest).
const MAX_POINTS: usize = 3;
const MIN_FOCUS_GAMES: u32 = 5;

/// Per-role benchmark: games-weighted mean of the champion rows (and their SDs).
pub fn role_fallback(bench: &HashMap<(i32, Role, String), Bench>) -> HashMap<(Role, String), Bench> {
    let mut acc: HashMap<(Role, String), (f64, f64, f64)> = HashMap::new();
    for ((_, role, m), b) in bench {
        let e = acc.entry((*role, m.clone())).or_default();
        let w = b.games as f64;
        e.0 += w;
        e.1 += w * b.avg;
        e.2 += w * b.sd;
    }
    acc.into_iter()
        .filter(|(_, (w, _, _))| *w > 0.0)
        .map(|(k, (w, a, s))| (k, Bench { games: w as u32, avg: a / w, sd: s / w }))
        .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormMetric {
    pub key: String,
    pub label: String,
    pub unit: String,
    pub lower_is_better: bool,
    /// Games with this metric and a benchmark.
    pub games: u32,
    /// My average, and the average benchmark of the same champion-roles.
    pub mine: f64,
    pub typical: f64,
    /// Average score in SDs, positive = better than typical.
    pub z: f64,
    /// Average per-game percentile vs the benchmark (0–100).
    pub percentile: f64,
    /// Per-game scores, oldest first.
    pub trend: Vec<f64>,
    /// Start (epoch ms) of the game behind each score.
    pub trend_ts: Vec<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormChamp {
    pub champion_id: i32,
    pub champion_name: String,
    pub role: String,
    pub games: u32,
    pub wins: u32,
    /// metric -> average score.
    pub z: HashMap<String, f64>,
    /// Average over all metrics.
    pub overall: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormReport {
    pub owner: String,
    pub games: u32,
    pub wins: u32,
    pub metrics: Vec<FormMetric>,
    pub champions: Vec<FormChamp>,
    /// Metric keys to work on, weakest first.
    pub focus: Vec<String>,
    /// Metric keys that are clearly above the benchmark, strongest first.
    pub strengths: Vec<String>,
    /// Why the report is empty, if it is.
    pub note: Option<String>,
}

/// Normal CDF (Abramowitz–Stegun 7.1.26 via erf).
fn phi(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let y = 1.0
        - (((((1.061_405_429 * t - 1.453_152_027) * t) + 1.421_413_741) * t - 0.284_496_736) * t + 0.254_829_592)
            * t
            * (-x * x).exp();
    0.5 * (1.0 + if x >= 0.0 { y } else { -y })
}

fn score(def: &MetricDef, v: f64, b: &Bench) -> f64 {
    // SD floor: tiny benchmark spreads would blow small differences up.
    let sd = b.sd.max(1e-6).max(0.05 * b.avg.abs());
    let z = (v - b.avg) / sd;
    (if def.lower_is_better { -z } else { z }).clamp(-3.0, 3.0)
}

pub fn report(
    review: &Review,
    owner: &str,
    limit: usize,
    bench: &dyn Fn(i32, &str, &str) -> Option<Bench>,
    champ: &dyn Fn(i32) -> String,
) -> FormReport {
    let mut out = FormReport { owner: owner.to_string(), ..Default::default() };
    // My last `limit` games that have form rows, newest first in `order`.
    let games: Vec<_> = review
        .order
        .iter()
        .filter_map(|m| {
            let g = review.games.get(m)?.iter().find(|g| g.owner == owner)?;
            let f = review.form.get(m)?;
            let mine: HashMap<&str, f64> =
                f.iter().filter(|(o, _, _)| o == owner).map(|(_, k, v)| (k.as_str(), *v)).collect();
            (!mine.is_empty()).then_some((g, mine))
        })
        .take(limit)
        .collect();
    if games.is_empty() {
        out.note = Some(if review.form.is_empty() {
            "The review export has no per-game numbers yet (plant update pending).".into()
        } else {
            "No games with timeline data in the review window.".into()
        });
        return out;
    }
    out.games = games.len() as u32;
    out.wins = games.iter().filter(|(g, _)| g.win).count() as u32;

    let mut per_champ: HashMap<(i32, String), (u32, u32, HashMap<&str, (f64, u32)>)> = HashMap::new();
    for (g, _) in &games {
        let e = per_champ.entry((g.champion_id, g.role.clone())).or_default();
        e.0 += 1;
        e.1 += g.win as u32;
    }
    for def in METRICS {
        let (mut n, mut sum_v, mut sum_b, mut sum_z, mut sum_p) = (0u32, 0.0, 0.0, 0.0, 0.0);
        let mut trend = Vec::new();
        let mut trend_ts = Vec::new();
        for (g, mine) in games.iter().rev() {
            let (Some(&v), Some(b)) = (mine.get(def.key), bench(g.champion_id, &g.role, def.key)) else {
                continue;
            };
            let z = score(def, v, &b);
            n += 1;
            sum_v += v;
            sum_b += b.avg;
            sum_z += z;
            sum_p += phi(z);
            trend.push((z * 100.0).round() / 100.0);
            trend_ts.push(g.start_ts);
            let c = per_champ.get_mut(&(g.champion_id, g.role.clone())).expect("champ row");
            let e = c.2.entry(def.key).or_default();
            e.0 += z;
            e.1 += 1;
        }
        if n == 0 {
            continue;
        }
        let nf = n as f64;
        out.metrics.push(FormMetric {
            key: def.key.into(),
            label: def.label.into(),
            unit: def.unit.into(),
            lower_is_better: def.lower_is_better,
            games: n,
            mine: sum_v / nf,
            typical: sum_b / nf,
            z: sum_z / nf,
            percentile: 100.0 * sum_p / nf,
            trend,
            trend_ts,
        });
    }
    // Always the weakest and strongest few, even when nothing stands out much.
    let mut ranked: Vec<_> =
        out.metrics.iter().filter(|m| m.games >= MIN_FOCUS_GAMES).map(|m| (m.z, m.key.clone())).collect();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let n_focus = MAX_POINTS.min(ranked.len());
    let n_strong = MAX_POINTS.min(ranked.len() - n_focus);
    out.focus = ranked.iter().take(n_focus).map(|(_, k)| k.clone()).collect();
    out.strengths = ranked.iter().rev().take(n_strong).map(|(_, k)| k.clone()).collect();

    let mut champs: Vec<FormChamp> = per_champ
        .into_iter()
        .map(|((id, role), (games, wins, zs))| {
            let z: HashMap<String, f64> = zs.into_iter().map(|(k, (s, n))| (k.to_string(), s / n as f64)).collect();
            let overall = if z.is_empty() { 0.0 } else { z.values().sum::<f64>() / z.len() as f64 };
            FormChamp { champion_id: id, champion_name: champ(id), role, games, wins, z, overall }
        })
        .collect();
    champs.sort_by(|a, b| b.games.cmp(&a.games).then(b.overall.total_cmp(&a.overall)));
    out.champions = champs;
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phi_is_a_cdf() {
        assert!((phi(0.0) - 0.5).abs() < 1e-6);
        assert!((phi(1.0) - 0.8413).abs() < 1e-3);
        assert!((phi(-1.96) - 0.025).abs() < 1e-3);
    }

    #[test]
    fn lower_is_better_flips_the_score() {
        let b = Bench { games: 100, avg: 2.0, sd: 1.0 };
        let deaths = METRICS.iter().find(|m| m.key == "deaths14").unwrap();
        let cs = METRICS.iter().find(|m| m.key == "cs10").unwrap();
        assert!(score(deaths, 1.0, &b) > 0.0);
        assert!(score(cs, 1.0, &b) < 0.0);
    }
}
