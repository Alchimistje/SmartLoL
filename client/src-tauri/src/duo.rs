//! Duo draft advice: picks from the duo's seat (their comfort, my pick as an
//! ally), me+duo pairs scored jointly with their synergy, a role-swap hint and
//! the duo's loadout. Only me and my party member are ever named.

use std::collections::HashSet;

use serde::Serialize;

use crate::bundle::{Bundle, Profile, Role};
use crate::ddragon::Names;
use crate::draft::{self, sigmoid, DraftContext, Slot};
use crate::lcu::model::ChampSelectView;
use crate::stats::{ChampSuggestion, Loadout};

/// Candidates per side when pairing.
const PAIR_POOL: usize = 10;
const MAX_PAIRS: usize = 3;
/// A role swap must be worth at least this many win-probability points.
const SWAP_MIN_PP: f64 = 1.5;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairSuggestion {
    pub me_champion_id: i32,
    pub me_role: String,
    pub duo_champion_id: i32,
    pub duo_role: String,
    /// Joint change in win probability (pp) of both picks, synergy included.
    pub delta_wp: f64,
    /// The pair's own synergy, in pp.
    pub synergy_pp: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuoAdvice {
    pub riot_id: Option<String>,
    pub role: String,
    /// Locked pick, else hover (0 = none).
    pub champion_id: i32,
    pub locked: bool,
    pub picks: Vec<ChampSuggestion>,
    pub pairs: Vec<PairSuggestion>,
    pub swap: Option<String>,
    pub loadout: Option<Loadout>,
}

fn total(terms: &[(f64, String)]) -> f64 {
    terms.iter().map(|t| t.0).sum()
}

/// Best candidate value (logit) for `owner` in `role`, and its champion.
fn best_in(
    b: &Bundle,
    profile: Option<&Profile>,
    owner: &str,
    role: Role,
    allies: &[Slot],
    ctx: &DraftContext,
    skip: &HashSet<i32>,
) -> Option<(f64, i32)> {
    b.champ_role
        .keys()
        .filter(|(c, r)| *r == role && !ctx.unavailable.contains(c) && !skip.contains(c))
        .filter(|(c, r)| draft::eligible(b, profile, owner, *c, *r))
        .map(|&(c, r)| (total(&draft::candidate_terms(b, profile, owner, c, r, allies, &ctx.enemies)), c))
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

pub fn advise(
    b: &Bundle,
    profile: Option<&Profile>,
    names: &Names,
    v: &ChampSelectView,
    ctx: &DraftContext,
) -> Option<DuoAdvice> {
    let slot = v.my_team.iter().find(|s| s.is_duo)?;
    let me = v.my_team.iter().find(|s| s.is_me);
    let me_locked = me.is_some_and(|s| s.champion_id > 0);
    let locked = slot.champion_id > 0;
    let duo_champ = if locked { slot.champion_id } else { slot.hover_champion_id };
    let role = Role::parse(&slot.role)
        .or_else(|| ctx.allies.iter().find(|a| a.champ == duo_champ && duo_champ > 0).map(|a| a.role))
        .or_else(|| b.main_role(duo_champ))?;

    // Team without the duo; with and without me.
    let others: Vec<Slot> = ctx.allies.iter().copied().filter(|a| !(locked && a.champ == duo_champ)).collect();
    let me_slot = (ctx.my_champ > 0).then_some(()).and(ctx.my_role).map(|r| Slot { champ: ctx.my_champ, role: r });
    let mut with_me = others.clone();
    with_me.extend(me_slot);

    let mut unavailable = ctx.unavailable.clone();
    unavailable.remove(&slot.hover_champion_id);
    if ctx.my_champ > 0 {
        unavailable.insert(ctx.my_champ);
    }
    let duo_ctx = DraftContext {
        blue: ctx.blue,
        my_role: Some(role),
        my_champ: duo_champ,
        allies: with_me.clone(),
        enemies: ctx.enemies.clone(),
        unavailable,
        enemy_roles: vec![],
    };
    let picks = if locked { vec![] } else { draft::pick_suggestions_as(b, profile, &duo_ctx, "duo") };

    // Pairs: both still choosing and my role known.
    let mut pairs = Vec::new();
    let my_role = ctx.my_role;
    if let (false, false, Some(my_role)) = (me_locked, locked, my_role) {
        let base = draft::team_logit(b, ctx.blue, &others, &ctx.enemies);
        let pool = |owner: &str, r: Role| -> Vec<(i32, f64)> {
            let mut c: Vec<(i32, f64)> = b
                .champ_role
                .keys()
                .filter(|(c, rr)| *rr == r && (!ctx.unavailable.contains(c) || *c == slot.hover_champion_id))
                .filter(|(c, rr)| draft::eligible(b, profile, owner, *c, *rr))
                .map(|&(c, rr)| (c, total(&draft::candidate_terms(b, profile, owner, c, rr, &others, &ctx.enemies))))
                .collect();
            c.sort_by(|a, b| b.1.total_cmp(&a.1));
            c.truncate(PAIR_POOL);
            c
        };
        let mine = pool("me", my_role);
        let theirs = pool("duo", role);
        for &(c1, t1) in &mine {
            for &(c2, t2) in &theirs {
                if c1 == c2 {
                    continue;
                }
                let syn = b.pair_scale * b.synergy(c1, my_role, c2, role);
                let delta = sigmoid(base + t1 + t2 + syn) - sigmoid(base);
                let syn_pp = (sigmoid(base + t1 + t2 + syn) - sigmoid(base + t1 + t2)) * 100.0;
                pairs.push(PairSuggestion {
                    me_champion_id: c1,
                    me_role: my_role.as_str().into(),
                    duo_champion_id: c2,
                    duo_role: role.as_str().into(),
                    delta_wp: delta * 100.0,
                    synergy_pp: syn_pp,
                });
            }
        }
        pairs.sort_by(|a, b| b.delta_wp.total_cmp(&a.delta_wp));
        // Distinct champions across the shown pairs where possible.
        let mut seen = HashSet::new();
        pairs.retain(|p| seen.insert((p.me_champion_id, 0)) | seen.insert((p.duo_champion_id, 1)));
        pairs.truncate(MAX_PAIRS);
    }

    // Role swap: only with a profile (comfort is what makes a swap worth it).
    let swap = match (profile, me_locked || locked, my_role) {
        (Some(_), false, Some(my_role)) if my_role != role => {
            let base = draft::team_logit(b, ctx.blue, &others, &ctx.enemies);
            let none = HashSet::new();
            let pair = |r_me: Role, r_duo: Role| -> Option<(f64, i32, i32)> {
                let (a, c1) = best_in(b, profile, "me", r_me, &others, ctx, &none)?;
                let (d, c2) = best_in(b, profile, "duo", r_duo, &others, ctx, &[c1].into_iter().collect())?;
                Some((sigmoid(base + a + d), c1, c2))
            };
            match (pair(my_role, role), pair(role, my_role)) {
                (Some(now), Some(sw)) if (sw.0 - now.0) * 100.0 >= SWAP_MIN_PP => Some(format!(
                    "Swap roles? You {} ({}), duo {} ({}): about +{:.1} win-probability points over your best picks now.",
                    label(role),
                    b.name(sw.1),
                    label(my_role),
                    b.name(sw.2),
                    (sw.0 - now.0) * 100.0
                )),
                _ => None,
            }
        }
        _ => None,
    };

    let enemy_ids: Vec<i32> = ctx.enemies.iter().map(|s| s.champ).collect();
    let mut loadout = (duo_champ > 0).then(|| draft::loadout(b, names, duo_champ, Some(role), &enemy_ids)).flatten();
    if let Some(l) = loadout.as_mut() {
        crate::vs::mark_loadout(b, l, role, crate::vs::opponent(ctx, role));
    }

    Some(DuoAdvice {
        riot_id: slot.riot_id.clone(),
        role: role.as_str().into(),
        champion_id: duo_champ,
        locked,
        picks,
        pairs,
        swap,
        loadout,
    })
}

fn label(r: Role) -> &'static str {
    match r {
        Role::Top => "Top",
        Role::Jungle => "Jungle",
        Role::Middle => "Mid",
        Role::Bottom => "Bot",
        Role::Utility => "Support",
    }
}
