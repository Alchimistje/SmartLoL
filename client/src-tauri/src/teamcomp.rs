//! Team composition: champion profiles (damage type, frontline, range,
//! scaling) and the comp win model from the bundle (schema v5).
//!
//! Teams are judged as they will *end up*: open roles are filled with the
//! role's typical pick (pick-rate weighted), so "no AP yet" with two picks left
//! counts as the chance that it stays that way. The comp model was fitted on
//! top of champion strength, so its terms only add what strength misses.

use std::collections::HashMap;

use serde::Serialize;

use crate::bundle::{Bundle, Role};
use crate::draft::Slot;
use crate::m5::damage_class;

#[derive(Debug, Clone, PartialEq)]
pub struct ChampProfile {
    pub games: u32,
    /// "AD", "AP" or "mixed".
    pub dmg_class: String,
    pub frontline: bool,
    pub ranged: bool,
    /// Win rate in long games minus short games (pp): > 0 scales.
    pub scaling_pp: f64,
    pub cc_per_min: Option<f64>,
    pub taken_share: Option<f64>,
    pub dmg_share: Option<f64>,
}

/// Profile for a champion in a role: exact row, else its main role's, else from class tags.
pub fn profile(b: &Bundle, champ: i32, role: Role) -> ChampProfile {
    if let Some(p) = b.profiles.get(&(champ, role)) {
        return p.clone();
    }
    if let Some(p) = b.roles_of.get(&champ).into_iter().flatten().find_map(|r| b.profiles.get(&(champ, *r))) {
        return p.clone();
    }
    let tags = b.tags.get(&champ).map(Vec::as_slice).unwrap_or_default();
    let has = |t: &str| tags.iter().any(|x| x == t);
    ChampProfile {
        games: 0,
        dmg_class: if damage_class(tags) == "AP" { "AP".into() } else { "AD".into() },
        frontline: has("Tank"),
        ranged: has("Marksman") || has("Mage"),
        scaling_pp: 0.0,
        cc_per_min: None,
        taken_share: None,
        dmg_share: None,
    }
}

/// Attributes counted per team: [AP or mixed, AD or mixed, frontline, ranged].
fn attrs(p: &ChampProfile) -> [f64; 4] {
    let ap = matches!(p.dmg_class.as_str(), "AP" | "mixed");
    let ad = matches!(p.dmg_class.as_str(), "AD" | "mixed");
    [ap as u8 as f64, ad as u8 as f64, p.frontline as u8 as f64, p.ranged as u8 as f64]
}

/// Chance that a typical pick in `role` has each attribute (pick-rate weighted).
pub fn role_priors(b: &Bundle) -> HashMap<Role, [f64; 4]> {
    let mut out = HashMap::new();
    for role in Role::ALL {
        let mut acc = [0.0; 4];
        let mut wsum = 0.0;
        for (&(c, r), cr) in &b.champ_role {
            if r != role || cr.games < crate::draft::MIN_PICK_GAMES {
                continue;
            }
            let a = attrs(&profile(b, c, r));
            for i in 0..4 {
                acc[i] += cr.pick_rate * a[i];
            }
            wsum += cr.pick_rate;
        }
        if wsum > 0.0 {
            out.insert(role, acc.map(|x| x / wsum));
        }
    }
    out
}

/// Distribution of a count over 0..=5 given known members and open roles.
fn count_dist(known: f64, open: &[f64]) -> [f64; 6] {
    let mut d = [0.0; 6];
    d[(known as usize).min(5)] = 1.0;
    for &p in open {
        let mut n = [0.0; 6];
        for k in 0..6 {
            n[k] += d[k] * (1.0 - p);
            n[(k + 1).min(5)] += d[k] * p;
        }
        d = n;
    }
    d
}

pub const FEATURES: [&str; 6] = ["no_ap", "no_ad", "no_frontline", "heavy_frontline", "low_ranged", "high_ranged"];
const INTERACTION: &str = "frontline_vs_mono";

/// Projected flag probabilities of a team, plus P(≥2 frontline) and P(single damage type).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flags {
    pub p: [f64; 6],
    pub front2: f64,
    pub mono: f64,
}

pub fn flags(b: &Bundle, priors: &HashMap<Role, [f64; 4]>, team: &[Slot]) -> Flags {
    let mut known = [0.0; 4];
    for s in team {
        let a = attrs(&profile(b, s.champ, s.role));
        for i in 0..4 {
            known[i] += a[i];
        }
    }
    let open: Vec<[f64; 4]> = Role::ALL
        .iter()
        .filter(|r| !team.iter().any(|s| s.role == **r))
        .map(|r| priors.get(r).copied().unwrap_or([0.5, 0.7, 0.2, 0.4]))
        .collect();
    let dist = |i: usize| count_dist(known[i], &open.iter().map(|o| o[i]).collect::<Vec<_>>());
    let (ap, ad, fr, rg) = (dist(0), dist(1), dist(2), dist(3));
    let le = |d: &[f64; 6], k: usize| d[..=k].iter().sum::<f64>();
    let no_ap = ap[0];
    let no_ad = le(&ad, 1);
    Flags {
        p: [no_ap, no_ad, fr[0], 1.0 - le(&fr, 2), le(&rg, 1), 1.0 - le(&rg, 3)],
        front2: 1.0 - le(&fr, 1),
        mono: no_ap + no_ad - no_ap * no_ad,
    }
}

/// A comp effect counts only when it is measured clearly (2 standard errors) and worth at least
/// this many win-chance points. That leaves damage mix and range; frontline drops out: over
/// 1.1M games a team without one loses 0.2 +/- 0.2 points (2026-12-23).
const MIN_EFFECT_PP: f64 = 0.5;

fn coef(b: &Bundle, f: &str) -> f64 {
    b.comp_coefs.get(f).filter(|(c, se)| c.abs() >= 2.0 * se && pp(*c).abs() >= MIN_EFFECT_PP).map(|c| c.0).unwrap_or(0.0)
}

/// Comp part of our team's log-odds, per feature (ours minus theirs), interaction last.
fn logit_parts(b: &Bundle, ours: &Flags, theirs: &Flags) -> [f64; 7] {
    let mut out = [0.0; 7];
    for (i, f) in FEATURES.iter().enumerate() {
        out[i] = coef(b, f) * (ours.p[i] - theirs.p[i]);
    }
    out[6] = coef(b, INTERACTION) * (ours.front2 * theirs.mono - theirs.front2 * ours.mono);
    out
}

fn phrase(i: usize, improves: bool) -> &'static str {
    match (i, improves) {
        (0, true) => "team comp: adds AP damage",
        (0, false) => "team comp: still no AP damage",
        (1, true) => "team comp: adds AD damage",
        (1, false) => "team comp: short on AD damage",
        (2, true) => "team comp: adds a frontline",
        (2, false) => "team comp: no frontline",
        (3, true) => "team comp: avoids a tank pile",
        (3, false) => "team comp: too many frontliners",
        (4, true) => "team comp: adds range",
        (4, false) => "team comp: short on range",
        (5, true) => "team comp: avoids an all-ranged team",
        (5, false) => "team comp: all-ranged, easy to dive",
        (_, true) => "team comp: frontline into a one-damage-type team",
        (_, false) => "team comp: one damage type into their frontline",
    }
}

/// Log-odds change from adding `c` in `r` to `allies` (vs leaving `r` to a typical pick), with a label.
pub fn pick_term(b: &Bundle, priors: &HashMap<Role, [f64; 4]>, c: i32, r: Role, allies: &[Slot], enemies: &[Slot]) -> (f64, String) {
    if b.comp_coefs.is_empty() {
        return (0.0, String::new());
    }
    let mut with: Vec<Slot> = allies.iter().copied().filter(|s| s.role != r).collect();
    let without = with.clone();
    with.push(Slot { champ: c, role: r });
    let theirs = flags(b, priors, enemies);
    let a = logit_parts(b, &flags(b, priors, &with), &theirs);
    let z = logit_parts(b, &flags(b, priors, &without), &theirs);
    let delta: Vec<f64> = a.iter().zip(z.iter()).map(|(x, y)| x - y).collect();
    let total: f64 = delta.iter().sum();
    let (i, _) = delta
        .iter()
        .enumerate()
        .filter(|(_, d)| d.signum() == total.signum())
        .max_by(|x, y| x.1.abs().total_cmp(&y.1.abs()))
        .unwrap_or((0, &0.0));
    (total, phrase(i, total > 0.0).into())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MemberView {
    pub champion_id: i32,
    pub role: String,
    pub dmg_class: String,
    pub frontline: bool,
    pub ranged: bool,
    pub scaling_pp: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TeamCompView {
    pub members: Vec<MemberView>,
    pub ad: u32,
    pub ap: u32,
    pub mixed: u32,
    pub frontline: u32,
    pub ranged: u32,
    /// Mean scaling of the known members (pp, long minus short games).
    pub scaling_pp: f64,
    pub open_roles: Vec<String>,
}

/// One part of the draft: win-chance points in our favour, both teams together.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EdgePart {
    /// champions | lanes | matchups | synergy | comp
    pub kind: String,
    pub pp: f64,
}

/// What the draft is worth so far, split by cause. Order = how much each part usually matters
/// (typical size over 61k games: 5.2, 2.4, 1.8, 1.4 and 1.0 points).
pub fn edge(b: &Bundle, ours: &[Slot], theirs: &[Slot]) -> Vec<EdgePart> {
    let strength = |t: &[Slot]| t.iter().map(|s| b.strength(s.champ, s.role)).sum::<f64>();
    let pairs = |t: &[Slot]| -> f64 {
        t.iter().enumerate().flat_map(|(i, a)| t[i + 1..].iter().map(move |o| b.synergy(a.champ, a.role, o.champ, o.role))).sum()
    };
    let (mut lane, mut other) = (0.0, 0.0);
    for a in ours {
        for e in theirs {
            let d = b.counter(a.champ, a.role, e.champ, e.role);
            if a.role == e.role { lane += d } else { other += d }
        }
    }
    let (fo, ft) = (flags(b, &b.role_priors, ours), flags(b, &b.role_priors, theirs));
    let comp: f64 = logit_parts(b, &fo, &ft).iter().sum();
    [
        ("champions", strength(ours) - strength(theirs)),
        ("lanes", b.pair_scale * lane),
        ("matchups", b.pair_scale * other),
        ("synergy", b.pair_scale * (pairs(ours) - pairs(theirs))),
        ("comp", comp),
    ]
    .into_iter()
    .map(|(k, z)| EdgePart { kind: k.into(), pp: (pp(z) * 10.0).round() / 10.0 })
    .collect()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompRead {
    /// Where the draft is won or lost, biggest usual cause first.
    pub edge: Vec<EdgePart>,
    pub ours: TeamCompView,
    pub theirs: TeamCompView,
    /// Measured gaps only: ours to cover, theirs to exploit.
    pub notes: Vec<String>,
    /// What our remaining picks should bring, most valuable first.
    pub needs: Vec<String>,
}

fn view(b: &Bundle, team: &[Slot]) -> TeamCompView {
    let members: Vec<MemberView> = team
        .iter()
        .map(|s| {
            let p = profile(b, s.champ, s.role);
            MemberView {
                champion_id: s.champ,
                role: s.role.as_str().into(),
                dmg_class: p.dmg_class,
                frontline: p.frontline,
                ranged: p.ranged,
                scaling_pp: (p.scaling_pp * 10.0).round() / 10.0,
            }
        })
        .collect();
    let count = |f: &dyn Fn(&MemberView) -> bool| members.iter().filter(|m| f(m)).count() as u32;
    TeamCompView {
        ad: count(&|m| m.dmg_class == "AD"),
        ap: count(&|m| m.dmg_class == "AP"),
        mixed: count(&|m| m.dmg_class == "mixed"),
        frontline: count(&|m| m.frontline),
        ranged: count(&|m| m.ranged),
        scaling_pp: if members.is_empty() {
            0.0
        } else {
            (members.iter().map(|m| m.scaling_pp).sum::<f64>() / members.len() as f64 * 10.0).round() / 10.0
        },
        open_roles: Role::ALL.iter().filter(|r| !team.iter().any(|s| s.role == **r)).map(|r| r.as_str().into()).collect(),
        members,
    }
}

/// Win-probability points of a log-odds term near 50%.
fn pp(z: f64) -> f64 {
    z * 25.0
}

const GAP: [&str; 6] = ["AP damage", "AD damage", "a frontline", "fewer frontliners", "range", "a melee threat"];
const THEIR_GAP: [&str; 6] = [
    "They have no AP damage: armor goes a long way.",
    "They are short on AD damage: magic resist pays off.",
    "They have no frontline: dive or poke their backline, they can't hold a fight.",
    "They stack frontliners: bring sustained or percent-health damage.",
    "They are short on range: poke and kite them before fights.",
    "They are all ranged: hard engage and dive punish them.",
];

pub fn read(b: &Bundle, ours: &[Slot], theirs: &[Slot]) -> CompRead {
    let priors = &b.role_priors;
    let (fo, ft) = (flags(b, priors, ours), flags(b, priors, theirs));
    let mut notes = Vec::new();
    let mut needs: Vec<(f64, String)> = Vec::new();
    let left = 5usize.saturating_sub(ours.len());
    for (i, f) in FEATURES.iter().enumerate() {
        let c = coef(b, f);
        // Our gaps: a harmful flag that is likely to stay.
        let cost = pp(c * fo.p[i]);
        if c < 0.0 && fo.p[i] >= 0.25 && cost <= -0.3 {
            let when = if left == 0 {
                "in the final comp".to_string()
            } else {
                format!("{:.0}% likely to stay with {left} pick{} left", fo.p[i] * 100.0, if left == 1 { "" } else { "s" })
            };
            notes.push(format!("Your team lacks {} ({when}): about {:.1} win-probability points.", GAP[i], cost));
            needs.push((cost, GAP[i].to_string()));
        }
        // Their gaps we can exploit.
        if c < 0.0 && ft.p[i] >= 0.6 && pp(c * ft.p[i]) <= -0.3 {
            notes.push(format!("{} (worth about +{:.1} for you)", THEIR_GAP[i], -pp(c * ft.p[i])));
        }
    }
    let (so, st) = (view(b, ours), view(b, theirs));
    // Early or late strength is in the power curve, from the same games.
    needs.sort_by(|a, b| a.0.total_cmp(&b.0));
    CompRead { edge: edge(b, ours, theirs), ours: so, theirs: st, notes, needs: needs.into_iter().map(|(_, n)| n).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_distribution() {
        let d = count_dist(1.0, &[0.5, 0.5]);
        assert!((d[1] - 0.25).abs() < 1e-9 && (d[2] - 0.5).abs() < 1e-9 && (d[3] - 0.25).abs() < 1e-9);
        assert_eq!(count_dist(5.0, &[1.0])[5], 1.0);
    }

    fn bundle() -> Bundle {
        let mut b = Bundle::default();
        let p = |dmg: &str, front: bool, ranged: bool| ChampProfile {
            games: 100, dmg_class: dmg.into(), frontline: front, ranged, scaling_pp: 0.0,
            cc_per_min: None, taken_share: None, dmg_share: None,
        };
        // 1 AD top bruiser, 2 AD jungle, 3 AD mid, 4 AP mid, 5 AD bot, 6 AD support tank
        for (c, r, pr) in [
            (1, Role::Top, p("AD", true, false)),
            (2, Role::Jungle, p("AD", false, false)),
            (3, Role::Middle, p("AD", false, false)),
            (4, Role::Middle, p("AP", false, true)),
            (5, Role::Bottom, p("AD", false, true)),
            (6, Role::Utility, p("AD", true, false)),
        ] {
            b.profiles.insert((c, r), pr);
        }
        b.comp_coefs.insert("no_ap".into(), (-0.2, 0.03));
        b
    }

    #[test]
    fn unclear_or_tiny_effects_do_not_count() {
        let mut b = bundle();
        b.comp_coefs.insert("no_frontline".into(), (-0.009, 0.008)); // -0.2 points, within the noise
        b.comp_coefs.insert("heavy_frontline".into(), (-0.014, 0.001)); // clear, but 0.35 points
        assert_eq!((coef(&b, "no_frontline"), coef(&b, "heavy_frontline"), coef(&b, "no_ap")), (0.0, 0.0, -0.2));
        let r = read(&b, &[Slot { champ: 5, role: Role::Bottom }], &[]);
        assert!(!r.needs.iter().any(|n| n.contains("frontline")), "{:?}", r.needs);
    }

    #[test]
    fn edge_splits_the_draft_by_cause() {
        use crate::bundle::ChampRole;
        let mut b = Bundle { pair_scale: 1.0, ..Default::default() };
        b.champ_role.insert((1, Role::Top), ChampRole { strength: 0.08, ..Default::default() });
        b.champ_role.insert((9, Role::Top), ChampRole { strength: -0.04, ..Default::default() });
        b.counter.insert((1, Role::Top, 9, Role::Top), -0.04);
        b.counter.insert((1, Role::Top, 8, Role::Middle), 0.02);
        let t = |champ, role| Slot { champ, role };
        let e = edge(&b, &[t(1, Role::Top)], &[t(9, Role::Top), t(8, Role::Middle)]);
        let got: Vec<_> = e.iter().map(|p| (p.kind.as_str(), p.pp)).collect();
        assert_eq!(got, vec![("champions", 3.0), ("lanes", -1.0), ("matchups", 0.5), ("synergy", 0.0), ("comp", 0.0)]);
    }

    #[test]
    fn ap_pick_gets_comp_bonus_when_team_has_none() {
        let mut b = bundle();
        // every role's typical pick is AD
        b.role_priors = Role::ALL.iter().map(|r| (*r, [0.0, 1.0, 0.2, 0.4])).collect();
        let allies = [Slot { champ: 1, role: Role::Top }, Slot { champ: 2, role: Role::Jungle }, Slot { champ: 5, role: Role::Bottom }];
        let (ap, label) = pick_term(&b, &b.role_priors, 4, Role::Middle, &allies, &[]);
        let (ad, _) = pick_term(&b, &b.role_priors, 3, Role::Middle, &allies, &[]);
        assert!(ap > 0.15, "{ap}");
        assert!(ad.abs() < 1e-9, "{ad}");
        assert_eq!(label, "team comp: adds AP damage");
        let r = read(&b, &allies, &[]);
        assert_eq!(r.needs, vec!["AP damage"]);
        assert!(r.notes[0].contains("lacks AP damage"), "{:?}", r.notes);
    }
}
