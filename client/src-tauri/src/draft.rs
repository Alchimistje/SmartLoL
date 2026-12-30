//! Draft advice from the M1 stats bundle.
//!
//! Team logit (from our side):
//!   side·(blue ? 1 : −1) + Σ strength(ally) − Σ strength(enemy)
//!   + pair_scale · (Σ synergy(ally pairs) − Σ synergy(enemy pairs) + Σ counter(ally vs enemy))
//! Missing rows count as 0. Pick Δwp = σ(L with candidate) − σ(L with an average
//! filler, strength 0 and no pair terms).

use std::collections::{HashMap, HashSet};

use crate::bundle::{Bundle, ItemWpa, Profile, Role};
use crate::ddragon::Names;
use crate::lcu::model::{AllGameData, ChampSelectView};
use crate::stats::{ChampSuggestion, ItemSuggestion, Loadout, LoadoutPick};

pub const MIN_PICK_GAMES: u32 = 30;
/// Off-role pocket picks (Nunu mid, Olaf mid…) are played mostly by one-tricks, so their
/// win rate is inflated. Suggest a champion only if it has this share of the role's games,
/// unless I have played it there myself.
pub const MIN_PICK_RATE: f64 = 0.01;
pub const MIN_LOADOUT_GAMES: u32 = 20;
pub const MAX_PICKS: usize = 15;
pub const MAX_BANS: usize = 5;

/// How much each part of the pick score counts (1 = as measured). Set from the user's settings.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DraftWeights {
    /// Your experience and results on the champion.
    pub comfort: f64,
    /// Champion strength this patch (and blind-pick risk).
    pub strength: f64,
    /// Lane and team matchups against revealed enemies.
    pub matchup: f64,
    /// Synergy with picked allies.
    pub synergy: f64,
    /// Team-comp balance (damage mix, range).
    pub comp: f64,
    /// Only suggest champions from my pool: the ones I flagged for the lane, else
    /// 3+ games in the role or 50k+ mastery.
    pub pool_only: bool,
    /// Shape of the comfort term.
    pub curve: crate::bundle::ComfortCurve,
}

impl DraftWeights {
    pub const DEFAULT: DraftWeights =
        DraftWeights {
        comfort: 1.0,
        strength: 1.0,
        matchup: 1.0,
        synergy: 1.0,
        comp: 1.0,
        pool_only: false,
        curve: crate::bundle::ComfortCurve::DEFAULT,
    };
}

impl Default for DraftWeights {
    fn default() -> Self {
        Self::DEFAULT
    }
}

static WEIGHTS: std::sync::RwLock<DraftWeights> = std::sync::RwLock::new(DraftWeights::DEFAULT);

pub fn set_weights(w: DraftWeights) {
    *WEIGHTS.write().unwrap() = w;
}

/// Champions I flagged per lane in the settings (role key -> ids).
static MY_POOL: std::sync::RwLock<std::collections::BTreeMap<String, Vec<i32>>> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

pub fn set_pool(p: std::collections::BTreeMap<String, Vec<i32>>) {
    *MY_POOL.write().unwrap() = p;
}

/// My flagged champions for `r`; `None` when I flagged none for that lane.
pub fn flagged(r: Role) -> Option<Vec<i32>> {
    MY_POOL.read().unwrap().get(r.as_str()).filter(|v| !v.is_empty()).cloned()
}

thread_local! {
    static OVERRIDE: std::cell::Cell<Option<DraftWeights>> = const { std::cell::Cell::new(None) };
}

pub fn weights() -> DraftWeights {
    OVERRIDE.with(|o| o.get()).unwrap_or_else(|| *WEIGHTS.read().unwrap())
}

/// Run `f` with `w` on this thread only (tests run in parallel threads).
pub fn with_weights<R>(w: DraftWeights, f: impl FnOnce() -> R) -> R {
    let prev = OVERRIDE.with(|o| o.replace(Some(w)));
    let r = f();
    OVERRIDE.with(|o| o.set(prev));
    r
}

/// Loadout kinds in display order.
pub const LOADOUT_KINDS: [&str; 10] =
    ["runes", "keystone", "spells", "start", "skill_max", "core_path", "core1", "core2", "core3", "boots"];

pub fn sigmoid(x: f64) -> f64 {
    1.0 / (1.0 + (-x).exp())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub champ: i32,
    pub role: Role,
}

#[derive(Debug, Clone, Default)]
pub struct DraftContext {
    pub blue: bool,
    pub my_role: Option<Role>,
    /// My locked pick, else my hover (0 = none).
    pub my_champ: i32,
    /// Locked allies other than me.
    pub allies: Vec<Slot>,
    /// Revealed enemies, roles inferred from the bundle.
    pub enemies: Vec<Slot>,
    /// Picked, banned or hovered by an ally: never suggested.
    pub unavailable: HashSet<i32>,
    /// Predicted lane per revealed enemy, with confidence (shown in the UI).
    pub enemy_roles: Vec<crate::stats::RoleGuess>,
}

/// Give each champion its most-played role that is still free.
pub fn assign_roles(b: &Bundle, champs: &[i32], taken: &mut HashSet<Role>) -> Vec<Slot> {
    predict_roles(b, champs, taken).into_iter().map(|(s, _)| s).collect()
}

/// Share of a champion's games played in `role`, with a small floor so rare roles stay possible.
fn role_share(b: &Bundle, champ: i32, role: Role) -> f64 {
    let total: u32 = Role::ALL.iter().filter_map(|r| b.champ_role.get(&(champ, *r))).map(|x| x.games).sum();
    let g = b.champ_role.get(&(champ, role)).map(|x| x.games).unwrap_or(0);
    if total == 0 { 0.2 } else { (g as f64 / total as f64).max(0.002) }
}

/// Most likely role per champion, jointly: every way to give the champions distinct free roles
/// is weighted by the product of their role shares. Returns, in input order, each champion's role
/// in the best assignment and how likely that role is (marginal over all assignments).
/// Marks the predicted roles as taken.
pub fn predict_roles(b: &Bundle, champs: &[i32], taken: &mut HashSet<Role>) -> Vec<(Slot, f64)> {
    let free: Vec<Role> = Role::ALL.iter().copied().filter(|r| !taken.contains(r)).collect();
    let n = champs.len();
    if n == 0 {
        return vec![];
    }
    if n > free.len() {
        // More champions than open roles (bad LCU data): main role each, no confidence.
        return champs
            .iter()
            .filter_map(|&c| b.main_role(c).map(|r| (Slot { champ: c, role: r }, 0.0)))
            .collect();
    }
    let share: Vec<Vec<f64>> = champs.iter().map(|&c| free.iter().map(|&r| role_share(b, c, r)).collect()).collect();
    let mut marg = vec![vec![0.0; free.len()]; n];
    let mut total = 0.0;
    let mut best = (0.0, vec![0usize; n]);
    let mut cur = vec![0usize; n];
    let mut used = vec![false; free.len()];
    fn walk(
        i: usize, w: f64, share: &[Vec<f64>], cur: &mut Vec<usize>, used: &mut Vec<bool>,
        marg: &mut [Vec<f64>], total: &mut f64, best: &mut (f64, Vec<usize>),
    ) {
        if i == share.len() {
            *total += w;
            for (c, &r) in cur.iter().enumerate() {
                marg[c][r] += w;
            }
            if w > best.0 {
                *best = (w, cur.clone());
            }
            return;
        }
        for r in 0..used.len() {
            if !used[r] {
                used[r] = true;
                cur[i] = r;
                walk(i + 1, w * share[i][r], share, cur, used, marg, total, best);
                used[r] = false;
            }
        }
    }
    walk(0, 1.0, &share, &mut cur, &mut used, &mut marg, &mut total, &mut best);
    champs
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let r = best.1[i];
            taken.insert(free[r]);
            (Slot { champ: c, role: free[r] }, if total > 0.0 { marg[i][r] / total } else { 0.0 })
        })
        .collect()
}

/// Champions nobody can take any more: banned, picked, or hovered by an ally. `skip_cell`: leave
/// that player's hover out (for advice to them; my own hover never counts).
pub fn unavailable(v: &ChampSelectView, skip_cell: Option<i64>) -> HashSet<i32> {
    let mut out: HashSet<i32> = v.my_bans.iter().chain(&v.their_bans).copied().collect();
    for s in v.my_team.iter().chain(&v.their_team) {
        out.insert(s.champion_id);
        if !s.is_me && Some(s.cell_id) != skip_cell {
            out.insert(s.hover_champion_id);
        }
    }
    out.retain(|c| *c > 0);
    out
}

impl DraftContext {
    pub fn from_view(v: &ChampSelectView, b: &Bundle) -> Self {
        let me = v.my_team.iter().find(|s| s.is_me);
        let my_champ = me.map(|s| if s.champion_id > 0 { s.champion_id } else { s.hover_champion_id }).unwrap_or(0);
        let mut my_role = Role::parse(&v.my_role);
        if my_role.is_none() && my_champ > 0 {
            my_role = b.main_role(my_champ);
        }

        let unavailable = unavailable(v, None);

        // Allies: LCU role when known, else inferred among the free roles.
        let mut taken: HashSet<Role> = my_role.into_iter().collect();
        let mut allies = Vec::new();
        let mut unknown = Vec::new();
        for s in v.my_team.iter().filter(|s| !s.is_me && s.champion_id > 0) {
            match Role::parse(&s.role) {
                Some(r) => {
                    taken.insert(r);
                    allies.push(Slot { champ: s.champion_id, role: r });
                }
                None => unknown.push(s.champion_id),
            }
        }
        allies.extend(assign_roles(b, &unknown, &mut taken));

        let enemy_champs: Vec<i32> = v.their_team.iter().filter(|s| s.champion_id > 0).map(|s| s.champion_id).collect();
        let predicted = predict_roles(b, &enemy_champs, &mut HashSet::new());
        let enemy_roles = predicted
            .iter()
            .map(|(s, p)| crate::stats::RoleGuess { champion_id: s.champ, role: s.role.as_str().into(), prob: *p })
            .collect();
        let enemies = predicted.into_iter().map(|(s, _)| s).collect();

        DraftContext { blue: v.blue_side, my_role, my_champ, allies, enemies, unavailable, enemy_roles }
    }

    /// The draft of a running game: champions and lanes only.
    pub fn from_live(b: &Bundle, d: &AllGameData) -> Option<Self> {
        let me = d.me()?;
        let my_champ = crate::ingame::champion_id(b, &me.champion_name)?;
        let team = |mine: bool| {
            let mut taken = HashSet::new();
            let mut slots = Vec::new();
            let mut unknown = Vec::new();
            for p in d.all_players.iter().filter(|p| p.team.eq_ignore_ascii_case(&me.team) == mine) {
                let Some(champ) = crate::ingame::champion_id(b, &p.champion_name) else { continue };
                match Role::parse(&p.position).filter(|r| taken.insert(*r)) {
                    Some(role) => slots.push(Slot { champ, role }),
                    None => unknown.push(champ),
                }
            }
            slots.extend(assign_roles(b, &unknown, &mut taken));
            slots
        };
        let (mut allies, enemies) = (team(true), team(false));
        let my_role = allies.iter().find(|s| s.champ == my_champ).map(|s| s.role);
        allies.retain(|s| s.champ != my_champ);
        let enemy_roles = enemies
            .iter()
            .map(|s| crate::stats::RoleGuess { champion_id: s.champ, role: s.role.as_str().into(), prob: 1.0 })
            .collect();
        let blue = me.team.eq_ignore_ascii_case("ORDER");
        Some(DraftContext { blue, my_role, my_champ, allies, enemies, unavailable: HashSet::new(), enemy_roles })
    }

    pub fn me_slot(&self) -> Option<Slot> {
        (self.my_champ > 0).then_some(()).and(self.my_role).map(|r| Slot { champ: self.my_champ, role: r })
    }
}

pub fn team_logit(b: &Bundle, blue: bool, allies: &[Slot], enemies: &[Slot]) -> f64 {
    let mut l = if blue { b.side } else { -b.side };
    l += allies.iter().map(|a| b.strength(a.champ, a.role)).sum::<f64>();
    l -= enemies.iter().map(|e| b.strength(e.champ, e.role)).sum::<f64>();
    let mut pairs = 0.0;
    for (i, a) in allies.iter().enumerate() {
        for a2 in &allies[i + 1..] {
            pairs += b.synergy(a.champ, a.role, a2.champ, a2.role);
        }
        for e in enemies {
            pairs += b.counter(a.champ, a.role, e.champ, e.role);
        }
    }
    for (i, e) in enemies.iter().enumerate() {
        for e2 in &enemies[i + 1..] {
            pairs -= b.synergy(e.champ, e.role, e2.champ, e2.role);
        }
    }
    l + b.pair_scale * pairs
}

/// Win-probability points (0–100 scale) that a logit term is worth at `base`.
fn pp(base: f64, term: f64) -> f64 {
    (sigmoid(base + term) - sigmoid(base)) * 100.0
}

fn fmt_pp(x: f64) -> String {
    format!("{}{:.1}", if x >= 0.0 { "+" } else { "−" }, x.abs())
}

fn reason(base: f64, mut terms: Vec<(f64, String)>) -> String {
    terms.retain(|(t, _)| t.abs() > 1e-9);
    terms.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let parts: Vec<String> = terms
        .iter()
        .take(3)
        .map(|(t, label)| (pp(base, *t), label))
        .filter(|(p, _)| p.abs() >= 0.05)
        .map(|(p, label)| format!("{} {label}", fmt_pp(p)))
        .collect();
    if parts.is_empty() { "close to average".into() } else { parts.join(", ") }
}

/// Comfort for a candidate of `owner` ("me" / "duo"): profile row, else "never played", else 0 without a profile.
fn comfort_of(profile: Option<&Profile>, owner: &str, champ: i32, role: Role) -> f64 {
    match profile {
        Some(p) => p.comfort(owner, champ, role).unwrap_or_else(|| weights().curve.never_played()),
        None => 0.0,
    }
}

/// Logit terms of picking `c` in `r` next to `allies` against `enemies`, for `owner`'s comfort.
pub fn candidate_terms(
    b: &Bundle,
    profile: Option<&Profile>,
    owner: &str,
    c: i32,
    r: Role,
    allies: &[Slot],
    enemies: &[Slot],
) -> Vec<(f64, String)> {
    let w = weights();
    let strength = b.champ_role.get(&(c, r)).map(|x| x.strength).unwrap_or(0.0);
    let mut terms: Vec<(f64, String)> = vec![(w.strength * strength, "champion strength".into())];
    for a in allies {
        let s = b.pair_scale * b.synergy(c, r, a.champ, a.role);
        terms.push((w.synergy * s, format!("synergy with {}", b.name(a.champ))));
    }
    for e in enemies {
        let k = b.pair_scale * b.counter(c, r, e.champ, e.role);
        let lane = if e.role == r { " lane" } else { "" };
        terms.push((w.matchup * k, format!("vs {}{lane}", b.name(e.champ))));
    }
    let blind = b.champ_role.get(&(c, r)).map(|x| x.blind_risk).unwrap_or(0.0);
    if !enemies.iter().any(|e| e.role == r) && blind != 0.0 {
        terms.push((-w.matchup * blind, "blind-pick risk".into()));
    }
    if let Some((t, label)) = crate::lanes::econ_term(b, c, r, enemies) {
        terms.push((w.matchup * t, label));
    }
    let (comp, label) = crate::teamcomp::pick_term(b, &b.role_priors, c, r, allies, enemies);
    if comp != 0.0 {
        terms.push((w.comp * comp, label));
    }
    let who = |what: &str| if owner == "me" { what.to_string() } else { format!("{owner} {what}") };
    let comfort = comfort_of(profile, owner, c, r);
    if comfort != 0.0 {
        let label = if profile.is_some_and(|p| p.comfort(owner, c, r).is_none()) { who("never played") } else { who("comfort") };
        terms.push((w.comfort * comfort, label));
    }
    if let Some(res) = profile.and_then(|p| p.results(owner, c, r)) {
        terms.push((w.comfort * res, if owner == "me" { "your results".into() } else { format!("{owner}'s results") }));
    }
    terms
}

/// Whether `c` in `r` is a sensible suggestion for `owner` (enough games, not an off-meta pocket pick).
pub fn eligible(b: &Bundle, profile: Option<&Profile>, owner: &str, c: i32, r: Role) -> bool {
    if !b.champ_role.contains_key(&(c, r)) {
        return false;
    }
    if weights().pool_only {
        if owner == "me" {
            if let Some(list) = flagged(r) {
                // My own choice: no pick-rate floor.
                return list.contains(&c);
            }
        }
        if profile.is_some_and(|p| !p.in_pool(owner, c, r)) {
            return false;
        }
    }
    playable(b, profile, owner, c, r)
}

/// Whether `c` is a real pick in `r`: enough games and a meaningful pick rate there, or the
/// owner plays it in that role themselves. Only games in this role lift the pick-rate
/// floor: mid games on Veigar don't make Veigar a jungle pick.
pub fn playable(b: &Bundle, profile: Option<&Profile>, owner: &str, c: i32, r: Role) -> bool {
    let Some(cr) = b.champ_role.get(&(c, r)) else { return false };
    let played = profile.is_some_and(|p| p.played_in(owner, c, r));
    cr.games >= MIN_PICK_GAMES && (cr.pick_rate >= MIN_PICK_RATE || played)
}

pub fn pick_suggestions(b: &Bundle, profile: Option<&Profile>, ctx: &DraftContext) -> Vec<ChampSuggestion> {
    pick_suggestions_as(b, profile, ctx, "me")
}

pub fn pick_suggestions_as(b: &Bundle, profile: Option<&Profile>, ctx: &DraftContext, owner: &str) -> Vec<ChampSuggestion> {
    let base = team_logit(b, ctx.blue, &ctx.allies, &ctx.enemies);
    let roles: Vec<Role> = match ctx.my_role {
        Some(r) => vec![r],
        None => Role::ALL.to_vec(),
    };
    let mut best: std::collections::HashMap<i32, (f64, ChampSuggestion)> = Default::default();
    for (&(c, r), cr) in &b.champ_role {
        if !roles.contains(&r) || ctx.unavailable.contains(&c) || !eligible(b, profile, owner, c, r) {
            continue;
        }
        let terms = candidate_terms(b, profile, owner, c, r, &ctx.allies, &ctx.enemies);
        let total: f64 = terms.iter().map(|t| t.0).sum();
        let delta = sigmoid(base + total) - sigmoid(base);
        let s = ChampSuggestion {
            champion_id: c,
            champion_name: b.name(c),
            role: r.as_str().into(),
            delta_wp: delta * 100.0,
            sample_size: cr.games,
            reason: reason(base, terms),
        };
        let e = best.entry(c).or_insert((f64::NEG_INFINITY, s.clone()));
        if delta > e.0 {
            *e = (delta, s);
        }
    }
    let mut out: Vec<ChampSuggestion> = best.into_values().map(|(_, s)| s).collect();
    out.sort_by(|a, b| b.delta_wp.total_cmp(&a.delta_wp).then(a.champion_id.cmp(&b.champion_id)));
    out.truncate(MAX_PICKS);
    out
}

/// Score of the champion I hovered or locked, in my role, even when the list leaves it out
/// (off-role, rarely picked, or outside the top MAX_PICKS), so every pick is tracked.
pub fn my_pick(b: &Bundle, profile: Option<&Profile>, ctx: &DraftContext) -> Option<ChampSuggestion> {
    let c = ctx.my_champ;
    if c <= 0 {
        return None;
    }
    let r = ctx.my_role.or_else(|| b.main_role(c))?;
    let mut s = ChampSuggestion {
        champion_id: c,
        champion_name: b.name(c),
        role: r.as_str().into(),
        delta_wp: 0.0,
        sample_size: 0,
        reason: format!("no {} games on this patch yet: no score", r.as_str().to_lowercase()),
    };
    let Some(cr) = b.champ_role.get(&(c, r)) else { return Some(s) };
    let base = team_logit(b, ctx.blue, &ctx.allies, &ctx.enemies);
    let terms = candidate_terms(b, profile, "me", c, r, &ctx.allies, &ctx.enemies);
    let total: f64 = terms.iter().map(|t| t.0).sum();
    s.delta_wp = (sigmoid(base + total) - sigmoid(base)) * 100.0;
    s.sample_size = cr.games;
    s.reason = reason(base, terms);
    Some(s)
}

/// Points of all matchups together: beyond the first about 1 in 8 drafts is this hard (or easy),
/// beyond the second about 1 in 4 (measured over patch 16.24).
const HARD_PP: f64 = 1.5;
const TOUGH_PP: f64 = 0.8;

/// How hard the revealed enemies are for my champion: the sum of its measured matchups, and which
/// ones decide it. Deliberately leaves out team comp guesses: over a million games, carries did no
/// worse into three divers than into one.
pub fn difficulty(b: &Bundle, ctx: &DraftContext) -> Option<crate::stats::Difficulty> {
    let me = ctx.me_slot()?;
    if ctx.enemies.is_empty() || !b.champ_role.contains_key(&(me.champ, me.role)) {
        return None;
    }
    let mut parts: Vec<crate::stats::MatchupPart> = ctx
        .enemies
        .iter()
        .map(|e| crate::stats::MatchupPart {
            champion_id: e.champ,
            champion_name: b.name(e.champ),
            lane: e.role == me.role,
            pp: pp(0.0, b.pair_scale * b.counter(me.champ, me.role, e.champ, e.role)),
        })
        .collect();
    let total: f64 = parts.iter().map(|p| p.pp).sum();
    let level = match total {
        t if t <= -HARD_PP => "hard",
        t if t <= -TOUGH_PP => "tough",
        t if t >= HARD_PP => "easy",
        t if t >= TOUGH_PP => "good",
        _ => "even",
    };
    // Name what explains the verdict: for an even draft, the biggest either way.
    parts.retain(|p| p.pp.abs() >= 0.2 && (level == "even" || (p.pp > 0.0) == (total > 0.0)));
    parts.sort_by(|a, b| b.pp.abs().total_cmp(&a.pp.abs()));
    parts.truncate(3);
    Some(crate::stats::Difficulty {
        level: level.into(),
        pp: total,
        because: parts,
        unknown: 5u32.saturating_sub(ctx.enemies.len() as u32),
    })
}

pub fn ban_suggestions(b: &Bundle, ctx: &DraftContext) -> Vec<ChampSuggestion> {
    ban_suggestions_with(b, None, ctx)
}

/// How much of my own losing against `enemy` counts in the ban score (1 = as measured).
const PERSONAL_BAN_WEIGHT: f64 = 0.6;
/// Pseudo-games at my average when judging my record against one champion.
const PERSONAL_PRIOR_GAMES: f64 = 5.0;

/// My record against `enemy` as a lane opponent (in my role when known): (extra loss rate over
/// my average, shrunk; games; wins). `None` with fewer than 2 games or no profile.
pub fn personal_vs(profile: Option<&Profile>, my_role: Option<Role>, enemy: i32) -> Option<(f64, u32, u32)> {
    let p = profile?;
    let avg = p.avg_wr.get("me").copied().unwrap_or(0.5);
    let (mut n, mut w) = (0u32, 0u32);
    for g in p.games.iter().filter(|g| g.owner == "me" && g.opponent_id == enemy) {
        if my_role.is_some_and(|r| g.role != r.as_str()) {
            continue;
        }
        n += 1;
        w += g.win as u32;
    }
    if n < 2 {
        return None;
    }
    let loss = (f64::from(n - w) + PERSONAL_PRIOR_GAMES * (1.0 - avg)) / (f64::from(n) + PERSONAL_PRIOR_GAMES);
    Some((loss - (1.0 - avg), n, w))
}

/// Ban suggestions: how much each champion would hurt us (strength, synergy with their picks,
/// counters to ours), weighted by how often it's picked and banned, plus my own losses against it.
pub fn ban_suggestions_with(b: &Bundle, profile: Option<&Profile>, ctx: &DraftContext) -> Vec<ChampSuggestion> {
    let mut ours = ctx.allies.clone();
    ours.extend(ctx.me_slot());
    let base = team_logit(b, ctx.blue, &ours, &ctx.enemies);
    let enemy_roles: HashSet<Role> = ctx.enemies.iter().map(|e| e.role).collect();
    let mut best: std::collections::HashMap<i32, (f64, ChampSuggestion)> = Default::default();
    for (&(e, er), cr) in &b.champ_role {
        // An off-role pick is no threat in that role, however often the champion is banned.
        if cr.games < MIN_PICK_GAMES || cr.pick_rate < MIN_PICK_RATE || enemy_roles.contains(&er) {
            continue;
        }
        // Never my own hover: banning it would cost me the pick.
        if ctx.unavailable.contains(&e) || e == ctx.my_champ {
            continue;
        }
        // Contribution to OUR logit if the enemy adds this champion.
        let mut terms: Vec<(f64, String)> = vec![(-cr.strength, "champion strength".into())];
        for k in &ctx.enemies {
            let s = -b.pair_scale * b.synergy(e, er, k.champ, k.role);
            terms.push((s, format!("synergy with {}", b.name(k.champ))));
        }
        for a in &ours {
            let s = b.pair_scale * b.counter(a.champ, a.role, e, er);
            terms.push((s, format!("vs {}", b.name(a.champ))));
        }
        let total: f64 = terms.iter().map(|t| t.0).sum();
        let mut threat = sigmoid(base) - sigmoid(base + total);
        // My own record against it, as my lane opponent (any role when mine isn't known).
        let lane_opp = ctx.my_role.is_none_or(|r| r == er);
        let mine = if lane_opp { personal_vs(profile, ctx.my_role, e) } else { None };
        if let Some((extra_loss, _, _)) = mine {
            threat += PERSONAL_BAN_WEIGHT * extra_loss;
        }
        // Banned often = feared by many players; counts half as much as being picked.
        let score = (cr.pick_rate + 0.5 * cr.ban_rate) * threat.max(0.0);
        if score <= 0.0 {
            continue;
        }
        // Express reasons as the enemy's gain.
        let flipped: Vec<(f64, String)> = terms.into_iter().map(|(t, l)| (-t, l)).collect();
        let mut why = reason(-base, flipped);
        if let Some((_, n, w)) = mine.filter(|m| m.0 > 0.0) {
            why = format!("you're {w}–{} against it · {why}", n - w);
        }
        let s = ChampSuggestion {
            champion_id: e,
            champion_name: b.name(e),
            role: er.as_str().into(),
            delta_wp: threat * 100.0,
            sample_size: cr.games,
            reason: if cr.ban_rate >= 0.05 {
                format!("{why} · picked {:.0}% · banned {:.0}%", cr.pick_rate * 100.0, cr.ban_rate * 100.0)
            } else {
                format!("{why} · picked {:.0}%", cr.pick_rate * 100.0)
            },
        };
        let entry = best.entry(e).or_insert((f64::NEG_INFINITY, s.clone()));
        if score > entry.0 {
            *entry = (score, s);
        }
    }
    let mut out: Vec<(f64, ChampSuggestion)> = best.into_values().collect();
    out.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.champion_id.cmp(&b.1.champion_id)));
    out.into_iter().take(MAX_BANS).map(|(_, s)| s).collect()
}

/// Best option per loadout kind by WPA (min games), for my locked/hovered champion.
/// Pre-game loadout. `enemies` (revealed enemy champion ids) adds a "vs comp"
/// row: the best item per legendary slot 1–3 re-ranked for the enemy comp.
pub fn loadout(b: &Bundle, names: &Names, champ: i32, role: Option<Role>, enemies: &[i32]) -> Option<Loadout> {
    if champ <= 0 {
        return None;
    }
    let mut role = role.or_else(|| b.main_role(champ))?;
    if !b.loadout.contains_key(&(champ, role)) {
        role = b.main_role(champ).filter(|r| b.loadout.contains_key(&(champ, *r)))?;
    }
    let rows = b.loadout.get(&(champ, role))?;
    let (rune_options, spell_options) = (rune_options(names, rows), spell_options(names, rows));
    // Runes and spells default to the most played option (the first one offered); the other
    // kinds to the best WPA among established options.
    let default_key = rune_options.first().and_then(|o| keystone(&o.option)).map(|k| k.to_string());
    let mut picks: Vec<LoadoutPick> = LOADOUT_KINDS
        .iter()
        .filter_map(|kind| match *kind {
            "runes" => rune_options.first().cloned(),
            "spells" => spell_options.first().cloned(),
            // Without full rune pages there is no default: then the best keystone itself.
            "keystone" => rows
                .iter()
                .find(|r| r.kind == "keystone" && Some(&r.option) == default_key.as_ref())
                .or_else(|| best_established(rows.iter().filter(|r| r.kind == "keystone")))
                .map(|r| loadout_pick(names, r, 0.0)),
            _ => best_established(rows.iter().filter(|r| r.kind == *kind)).map(|r| loadout_pick(names, r, 0.0)),
        })
        .collect();
    if let Some(p) = vs_comp_pick(b, names, champ, role, enemies) {
        picks.push(p);
    }
    if picks.is_empty() {
        return None;
    }
    Some(Loadout {
        champion_id: champ,
        champion_name: b.name(champ),
        role: role.as_str().into(),
        sample_size: b.champ_role.get(&(champ, role)).map(|c| c.games).unwrap_or(0),
        picks,
        rune_options,
        spell_options,
    })
}

/// Rune pages offered per keystone.
pub const MAX_KEYSTONES: usize = 5;
/// A keystone needs this share of the champion's rune games to be offered.
pub const MIN_KEYSTONE_SHARE: f64 = 0.02;
pub const MAX_SPELL_OPTIONS: usize = 4;

/// `8100:8112,8139,…|8200:…|shards` → 8112.
pub fn keystone(option: &str) -> Option<i64> {
    option.split('|').next()?.split_once(':')?.1.split(',').next()?.trim().parse().ok()
}

fn loadout_pick(names: &Names, r: &crate::bundle::LoadoutRow, share: f64) -> LoadoutPick {
    LoadoutPick {
        kind: r.kind.clone(),
        label: names.label(&r.kind, &r.option),
        option: r.option.clone(),
        wpa: r.wpa * 100.0,
        win_rate: r.win_rate,
        games: r.games,
        share,
        vs: None,
    }
}

/// An option counts as established with this share of the most played option's games.
pub const ESTABLISHED_SHARE: f64 = 0.25;

/// Highest WPA among the options people actually play: at least `MIN_LOADOUT_GAMES` games and
/// `ESTABLISHED_SHARE` of the most played one. Rare options top the list on noise alone.
fn best_established<'a>(
    rows: impl Iterator<Item = &'a crate::bundle::LoadoutRow>,
) -> Option<&'a crate::bundle::LoadoutRow> {
    let rows: Vec<_> = rows.collect();
    let most = rows.iter().map(|r| r.games).max()?;
    rows.into_iter()
        .filter(|r| r.games >= MIN_LOADOUT_GAMES && r.games as f64 >= ESTABLISHED_SHARE * most as f64)
        .max_by(|a, b| a.wpa.total_cmp(&b.wpa).then(a.games.cmp(&b.games)))
}

/// The best established page for each keystone, most played keystone first (the default).
/// The keystone of the page with the highest WPA overall is always offered.
fn rune_options(names: &Names, rows: &[crate::bundle::LoadoutRow]) -> Vec<LoadoutPick> {
    let runes: Vec<_> = rows.iter().filter(|r| r.kind == "runes").collect();
    let total: u32 = runes.iter().map(|r| r.games).sum();
    if total == 0 {
        return vec![];
    }
    let mut by_key: HashMap<i64, Vec<&crate::bundle::LoadoutRow>> = HashMap::new();
    for r in &runes {
        if let Some(k) = keystone(&r.option) {
            by_key.entry(k).or_default().push(r);
        }
    }
    let best_key = runes
        .iter()
        .filter(|r| r.games >= MIN_LOADOUT_GAMES)
        .max_by(|a, b| a.wpa.total_cmp(&b.wpa).then(a.games.cmp(&b.games)))
        .and_then(|r| keystone(&r.option));
    let mut keys: Vec<(i64, u32, &crate::bundle::LoadoutRow)> =
        by_key
            .into_iter()
            .filter_map(|(k, v)| Some((k, v.iter().map(|r| r.games).sum(), best_established(v.into_iter())?)))
            .collect();
    keys.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut out: Vec<LoadoutPick> = keys
        .iter()
        .filter(|(k, g, _)| Some(*k) == best_key || *g as f64 / total as f64 >= MIN_KEYSTONE_SHARE)
        .take(MAX_KEYSTONES)
        .map(|(_, g, r)| loadout_pick(names, r, *g as f64 / total as f64))
        .collect();
    if let Some((_, g, r)) = keys.iter().find(|(k, _, _)| Some(*k) == best_key) {
        if !out.iter().any(|o| o.option == r.option) {
            out.pop();
            out.push(loadout_pick(names, r, *g as f64 / total as f64));
        }
    }
    out
}

/// Spell pairs with enough games, most played first.
fn spell_options(names: &Names, rows: &[crate::bundle::LoadoutRow]) -> Vec<LoadoutPick> {
    let spells: Vec<_> = rows.iter().filter(|r| r.kind == "spells").collect();
    let total: u32 = spells.iter().map(|r| r.games).sum();
    let mut out: Vec<_> = spells.into_iter().filter(|r| r.games >= MIN_LOADOUT_GAMES).collect();
    out.sort_by(|a, b| b.games.cmp(&a.games));
    out.into_iter()
        .take(MAX_SPELL_OPTIONS)
        .map(|r| loadout_pick(names, r, r.games as f64 / total.max(1) as f64))
        .collect()
}

pub fn draft(b: &Bundle, profile: Option<&Profile>, names: &Names, v: &ChampSelectView) -> crate::stats::DraftAdvice {
    let ctx = DraftContext::from_view(v, b);
    let enemy_ids: Vec<i32> = ctx.enemies.iter().map(|s| s.champ).collect();
    let mut ours = ctx.allies.clone();
    ours.extend(ctx.me_slot());
    let my_role = ctx.my_role.or_else(|| b.main_role(ctx.my_champ));
    let lane_enemy = my_role.and_then(|r| crate::vs::opponent(&ctx, r));
    let mut my_loadout = loadout(b, names, ctx.my_champ, ctx.my_role, &enemy_ids);
    if let (Some(l), Some(r)) = (my_loadout.as_mut(), my_role) {
        crate::vs::mark_loadout(b, l, r, lane_enemy);
    }
    crate::stats::DraftAdvice {
        picks: pick_suggestions(b, profile, &ctx),
        my_pick: my_pick(b, profile, &ctx),
        bans: ban_suggestions_with(b, profile, &ctx),
        loadout: my_loadout,
        scout: crate::m5::scout(b, &ctx),
        enemy_roles: ctx.enemy_roles.clone(),
        duo: crate::duo::advise(b, profile, names, v, &ctx),
        difficulty: difficulty(b, &ctx),
        comp: (!b.profiles.is_empty()).then(|| crate::teamcomp::read(b, &ours, &ctx.enemies)),
        lanes: crate::lanes::lanes(b, &ours, &ctx.enemies),
        curve: crate::lanes::power_curve(b, &ours, &ctx.enemies),
        build: my_role.and_then(|r| {
            let mut p = crate::buildpath::build_path(b, names, ctx.my_champ, r, &enemy_ids, &HashSet::new(), false)?;
            crate::vs::mark_build(b, &mut p, r, lane_enemy);
            crate::vs::mark_parts(b, names, &mut p, r, lane_enemy, &HashSet::new());
            Some(p)
        }),
    }
}

/// In-game build path, tracked against my inventory.
pub fn live_build(b: &Bundle, names: &Names, raw: &AllGameData) -> Option<crate::buildpath::BuildPath> {
    let me = raw.me()?;
    let champ = crate::ingame::champion_id(b, &me.champion_name)?;
    let role = Role::parse(&me.position)
        .filter(|r| b.item_wpa.contains_key(&(champ, *r)))
        .or_else(|| b.main_role(champ))?;
    let bag: Vec<i32> = me.items.iter().flat_map(|i| std::iter::repeat_n(i.item_id, i.count.max(1) as usize)).collect();
    let enemies: Vec<i32> = raw
        .all_players
        .iter()
        .filter(|p| !p.team.eq_ignore_ascii_case(&me.team))
        .filter_map(|p| crate::ingame::champion_id(b, &p.champion_name))
        .collect();
    let lane_enemy = raw
        .all_players
        .iter()
        .filter(|p| !p.team.eq_ignore_ascii_case(&me.team) && Role::parse(&p.position) == Some(role))
        .find_map(|p| crate::ingame::champion_id(b, &p.champion_name));
    let mut path = crate::buildpath::live_path(b, names, champ, role, &enemies, &bag)?;
    crate::vs::mark_build(b, &mut path, role, lane_enemy);
    crate::vs::mark_parts(b, names, &mut path, role, lane_enemy, &bag.iter().copied().collect());
    crate::evolve::mark(names, &mut path, &bag, me.level);
    Some(path)
}

/// In-game next items (M3): `item_wpa` rows for my champion/role at my next
/// legendary slot (owned completed legendaries + 1), best WPA first, plus the
/// best boots while I have none. Falls back to the pre-game core path when the
/// bundle has no item WPA.
pub fn next_items(b: &Bundle, names: &Names, raw: &AllGameData) -> Vec<ItemSuggestion> {
    let Some(me) = raw.me() else { return vec![] };
    let Some(champ) = crate::ingame::champion_id(b, &me.champion_name) else { return vec![] };
    let held: HashSet<i32> = me.items.iter().map(|i| i.item_id).collect();
    // Upgraded items (quest boots) count as owning what they came from.
    let owned = names.with_components(&held);
    let role = Role::parse(&me.position)
        .filter(|r| b.item_wpa.contains_key(&(champ, *r)) || b.loadout.contains_key(&(champ, *r)))
        .or_else(|| b.main_role(champ));
    let Some(role) = role else { return vec![] };

    if b.item_wpa.contains_key(&(champ, role)) {
        let legendaries = held
            .iter()
            .filter(|i| !names.derives_from(**i, &b.boot_ids))
            .filter_map(|i| names.completed_base(*i, &b.legendary_ids))
            .collect::<HashSet<i32>>()
            .len() as u32;
        let slot = (legendaries + 1).min(6);
        let my_team = &me.team;
        let enemies: Vec<i32> = raw
            .all_players
            .iter()
            .filter(|p| !p.team.eq_ignore_ascii_case(my_team))
            .filter_map(|p| crate::ingame::champion_id(b, &p.champion_name))
            .collect();
        let flags = crate::comp::enemy_flags(b, &enemies);
        let mut out: Vec<ItemSuggestion> = crate::comp::rank_slot(b, champ, role, slot, &owned, &flags)
            .into_iter()
            .filter(|r| !crate::exclusive::clashes(&b.item_groups, names, r.row.item_id, &held))
            .take(3)
            .map(|r| ranked_suggestion(names, &r, &format!("legendary #{slot}")))
            .collect();
        if !owned.iter().any(|i| b.boot_ids.contains(i)) {
            if let Some(r) = crate::comp::rank_slot(b, champ, role, 0, &owned, &flags).first() {
                out.push(ranked_suggestion(names, r, "boots"));
            }
        }
        return out;
    }
    pregame_core_items(b, names, champ, role, &owned)
}

fn ranked_suggestion(names: &Names, r: &crate::comp::Ranked, why: &str) -> ItemSuggestion {
    let mut s = item_suggestion(names, r.row, why);
    if let Some(c) = &r.ctx {
        s.wpa = c.wpa * 100.0;
        s.wpa_se = c.wpa_se * 100.0;
        s.sample_size = c.games;
        s.reason = format!("{} · vs {} comp", s.reason, crate::comp::flags_text(&c.flags));
    }
    s
}

/// Best item per legendary slot 1–3 for this enemy comp, as one loadout row
/// (`vs_comp`, option `id>id>id`). `None` without flags or context data.
fn vs_comp_pick(b: &Bundle, names: &Names, champ: i32, role: Role, enemies: &[i32]) -> Option<LoadoutPick> {
    let flags = crate::comp::enemy_flags(b, enemies);
    if flags.is_empty() {
        return None;
    }
    let mut chosen: HashSet<i32> = HashSet::new();
    let mut picked: Vec<crate::comp::Ranked> = Vec::new();
    for slot in 1..=3 {
        let best = crate::comp::rank_slot(b, champ, role, slot, &chosen, &flags)
            .into_iter()
            .find(|r| !crate::exclusive::clashes(&b.item_groups, names, r.row.item_id, &chosen))?;
        chosen.insert(best.row.item_id);
        picked.push(best);
    }
    if picked.iter().all(|r| r.ctx.is_none()) {
        return None; // nothing comp-specific to say
    }
    let used: Vec<&'static str> = flags
        .iter()
        .copied()
        .filter(|f| picked.iter().any(|r| r.ctx.as_ref().is_some_and(|c| c.flags.contains(f))))
        .collect();
    let option = picked.iter().map(|r| r.row.item_id.to_string()).collect::<Vec<_>>().join(">");
    let games = picked.iter().map(|r| r.games).min().unwrap_or(0);
    // win rate of the first item (the one bought into this comp first)
    let (w0, g0) = picked[0].ctx.as_ref().map(|c| (c.wins, c.games)).unwrap_or((picked[0].row.wins, picked[0].row.games));
    let wpa = picked.iter().map(|r| r.wpa).sum::<f64>() / picked.len() as f64;
    Some(LoadoutPick {
        kind: "vs_comp".into(),
        label: format!("vs {}: {}", crate::comp::flags_text(&used), names.label("core_path", &option)),
        option,
        wpa: wpa * 100.0,
        win_rate: if g0 > 0 { w0 as f64 / g0 as f64 } else { 0.5 },
        games,
        share: 0.0,
        vs: None,
    })
}

fn item_suggestion(names: &Names, r: &ItemWpa, why: &str) -> ItemSuggestion {
    ItemSuggestion {
        item_id: r.item_id,
        item_name: names.item(r.item_id),
        slot: r.slot,
        wpa: r.wpa * 100.0,
        wpa_se: r.wpa_se * 100.0,
        sample_size: r.games,
        reason: format!("{why} · usually bought ~{:.0} min", r.avg_minute),
    }
}

/// v1 fallback: best pre-game core path minus owned items.
fn pregame_core_items(b: &Bundle, names: &Names, champ: i32, role: Role, owned: &HashSet<i32>) -> Vec<ItemSuggestion> {
    let Some(rows) = b.loadout.get(&(champ, role)) else { return vec![] };
    let best = |kind: &str| {
        rows.iter()
            .filter(|r| r.kind == kind && r.games >= MIN_LOADOUT_GAMES)
            .max_by(|a, b| a.wpa.total_cmp(&b.wpa))
    };
    let mut out: Vec<ItemSuggestion> = Vec::new();
    let mut push = |id: i32, wpa: f64, se: f64, games: u32, why: &str| {
        if id > 0 && !owned.contains(&id) && !out.iter().any(|o| o.item_id == id) {
            out.push(ItemSuggestion {
                item_id: id,
                item_name: names.item(id),
                slot: 0,
                wpa: wpa * 100.0,
                wpa_se: se * 100.0,
                sample_size: games,
                reason: why.into(),
            });
        }
    };
    if let Some(p) = best("core_path") {
        for id in p.option.split('>').filter_map(|x| x.parse::<i32>().ok()) {
            push(id, p.wpa, p.wpa_se, p.games, "best core path (pre-game WPA)");
        }
    }
    for kind in ["core1", "core2", "core3", "boots"] {
        if let Some(r) = best(kind) {
            if let Ok(id) = r.option.parse::<i32>() {
                push(id, r.wpa, r.wpa_se, r.games, "best by pre-game WPA");
            }
        }
    }
    out.truncate(2);
    out
}

#[cfg(test)]
mod ban_tests {
    use super::*;
    use crate::bundle::OwnGame;

    #[test]
    fn personal_record_against_a_lane_opponent() {
        let g = |win: bool, opp: i32, role: &str| OwnGame {
            owner: "me".into(),
            win,
            opponent_id: opp,
            role: role.into(),
            ..Default::default()
        };
        let mut p = Profile::default();
        p.avg_wr.insert("me".into(), 0.5);
        p.games = vec![g(false, 7, "MIDDLE"), g(false, 7, "MIDDLE"), g(false, 7, "MIDDLE"), g(true, 7, "MIDDLE"), g(true, 7, "TOP"), g(false, 9, "MIDDLE")];
        let (extra, n, w) = personal_vs(Some(&p), Some(Role::Middle), 7).unwrap();
        assert_eq!((n, w), (4, 1));
        // 3 losses in 4, shrunk with 5 games at 50%: (3 + 2.5) / 9 - 0.5 ≈ 0.11
        assert!((extra - (5.5 / 9.0 - 0.5)).abs() < 1e-9);
        assert_eq!(personal_vs(Some(&p), None, 7).map(|x| x.1), Some(5));
        assert!(personal_vs(Some(&p), Some(Role::Middle), 9).is_none(), "one game is too few");
        assert!(personal_vs(None, None, 7).is_none());
    }

    #[test]
    fn difficulty_sums_my_matchups_and_names_the_reason() {
        use crate::bundle::ChampRole;
        let mut b = Bundle { pair_scale: 1.0, ..Default::default() };
        b.champ_role.insert((1, Role::Middle), ChampRole { games: 1000, ..Default::default() });
        b.counter.insert((1, Role::Middle, 7, Role::Middle), -0.09); // about -2.2 points
        b.counter.insert((1, Role::Middle, 8, Role::Top), 0.02); // about +0.5
        let mut ctx = DraftContext {
            blue: true,
            my_role: Some(Role::Middle),
            my_champ: 1,
            allies: vec![],
            enemies: vec![Slot { champ: 7, role: Role::Middle }, Slot { champ: 8, role: Role::Top }],
            unavailable: Default::default(),
            enemy_roles: vec![],
        };
        let d = difficulty(&b, &ctx).unwrap();
        assert_eq!((d.level.as_str(), d.unknown), ("hard", 3));
        assert_eq!(d.because.len(), 1, "only what makes it hard");
        assert!(d.because[0].lane && d.because[0].champion_id == 7 && (d.pp + 1.75).abs() < 0.05);
        ctx.enemies.remove(0);
        assert_eq!(difficulty(&b, &ctx).unwrap().level, "even");
        ctx.enemies.clear();
        assert!(difficulty(&b, &ctx).is_none(), "nobody revealed yet");
    }

    #[test]
    fn games_in_other_roles_do_not_make_a_pick_playable() {
        use crate::bundle::{ChampRole, Exp};
        let mut b = Bundle::default();
        let cr = |games, pick_rate| ChampRole { games, pick_rate, ..Default::default() };
        b.champ_role.insert((34, Role::Middle), cr(3804, 0.02));
        b.champ_role.insert((34, Role::Top), cr(1255, 0.007)); // real but rare in top
        b.champ_role.insert((34, Role::Jungle), cr(3, 0.0)); // not a jungler
        let mut p = Profile::default();
        let e = |games| Exp { games, wins: games / 2, mastery: 400_000, recent: 5 };
        p.exp.insert(("me".into(), 34, "MIDDLE".into()), e(200));
        p.exp.insert(("me".into(), 34, "ANY".into()), e(200));
        assert!(playable(&b, Some(&p), "me", 34, Role::Middle));
        assert!(!playable(&b, Some(&p), "me", 34, Role::Top), "mid games don't lift the top pick-rate floor");
        assert!(!playable(&b, Some(&p), "me", 34, Role::Jungle));
        p.exp.insert(("me".into(), 34, "TOP".into()), e(4));
        assert!(playable(&b, Some(&p), "me", 34, Role::Top), "own games in top do");
    }

    fn row(kind: &str, option: &str, games: u32, wpa: f64) -> crate::bundle::LoadoutRow {
        crate::bundle::LoadoutRow { kind: kind.into(), option: option.into(), games, pick_rate: 0.0, win_rate: 0.5, wpa, wpa_se: 0.01 }
    }

    #[test]
    fn rune_pages_per_keystone() {
        assert_eq!(keystone("8100:8112,8139,8140,8106|8200:8210,8226|5005,5008,5001"), Some(8112));
        assert_eq!(keystone("garbage"), None);
        let rows = vec![
            row("runes", "8100:8112,8139|8200:8210|5005", 5000, -0.01),
            row("runes", "8100:8112,8143|8200:8210|5005", 1900, 0.02),
            row("runes", "8100:8112,8126|8200:8210|5005", 60, 0.04), // rare next to the main page
            row("runes", "8200:8229,8226|8100:8139|5005", 800, 0.01),
            row("runes", "8200:8229,8224|8100:8139|5005", 10, 0.30), // too few games
            row("runes", "8000:8010,8009|8400:8444|5005", 30, 0.05), // 0.4%: only as the overall best
            row("spells", "4+14", 3000, 0.0),
            row("spells", "4+12", 1000, -0.01),
            row("spells", "4+6", 5, 0.2),
        ];
        let r = rune_options(&Names::default(), &rows);
        let keys: Vec<_> = r.iter().map(|o| keystone(&o.option).unwrap()).collect();
        assert_eq!(keys, vec![8112, 8229, 8010], "most played first, the overall best always offered");
        assert_eq!(r[0].option, "8100:8112,8143|8200:8210|5005", "best established page within the keystone");
        assert!((r[0].share - 6960.0 / 7800.0).abs() < 1e-9);
        let sp = spell_options(&Names::default(), &rows);
        assert_eq!(sp.iter().map(|o| o.option.as_str()).collect::<Vec<_>>(), vec!["4+14", "4+12"]);
    }

    #[test]
    fn loadout_defaults_to_the_most_played() {
        let mut b = Bundle::default();
        b.loadout.insert((103, Role::Middle), vec![
            row("runes", "8200:8229,8226|8100:8139|5005", 800, 0.03), // better number, played less
            row("runes", "8100:8112,8139|8200:8210|5005", 5000, 0.01),
            row("keystone", "8229", 800, 0.03),
            row("keystone", "8112", 5000, 0.01),
            row("spells", "4+12", 100, 0.05),
            row("spells", "4+14", 3000, 0.0),
            row("boots", "3020", 3000, 0.0),
            row("boots", "3158", 1500, 0.01),
            row("boots", "3047", 25, 0.2), // rare: noise
        ]);
        let l = loadout(&b, &Names::default(), 103, Some(Role::Middle), &[]).unwrap();
        let get = |k: &str| l.picks.iter().find(|p| p.kind == k).unwrap();
        assert_eq!(get("runes").option, "8100:8112,8139|8200:8210|5005");
        assert_eq!(get("keystone").option, "8112", "same keystone as the page");
        assert_eq!(get("spells").option, "4+14");
        assert_eq!(get("boots").option, "3158", "best WPA among established options");
        assert!(l.rune_options[0].share > l.rune_options[1].share);
    }

    #[test]
    fn loadout_choice_only_from_the_offered_options() {
        let rows = vec![row("runes", "8100:8112|8200:8210|5005", 500, 0.01), row("runes", "8200:8229|8100:8139|5005", 400, 0.0),
                        row("spells", "4+14", 500, 0.0), row("spells", "4+12", 400, 0.01)];
        let l = crate::stats::Loadout {
            champion_id: 103,
            champion_name: "Ahri".into(),
            role: "MIDDLE".into(),
            sample_size: 900,
            picks: vec![loadout_pick(&Names::default(), &rows[0], 0.0), loadout_pick(&Names::default(), &rows[3], 0.0)],
            rune_options: rune_options(&Names::default(), &rows),
            spell_options: spell_options(&Names::default(), &rows),
        };
        let c = l.clone().with_choice(Some("8200:8229|8100:8139|5005"), Some("4+14"));
        assert_eq!(c.picks[0].option, "8200:8229|8100:8139|5005");
        assert_eq!(c.picks[1].option, "4+14");
        let n = l.clone().with_choice(Some("not offered"), None);
        assert_eq!(n.picks, l.picks);
    }

    #[test]
    fn my_pick_is_scored_even_off_the_list() {
        use crate::bundle::ChampRole;
        let mut b = Bundle::default();
        b.champ_role.insert((34, Role::Jungle), ChampRole { games: 3, pick_rate: 0.0, ..Default::default() });
        let ctx = DraftContext {
            blue: true,
            my_role: Some(Role::Jungle),
            my_champ: 34,
            allies: vec![],
            enemies: vec![],
            unavailable: HashSet::new(),
            enemy_roles: vec![],
        };
        assert!(pick_suggestions(&b, None, &ctx).is_empty(), "too rare to suggest");
        let p = my_pick(&b, None, &ctx).expect("still tracked");
        assert_eq!((p.champion_id, p.sample_size, p.role.as_str()), (34, 3, "JUNGLE"));

        let off = DraftContext { my_role: Some(Role::Utility), ..ctx };
        let p = my_pick(&b, None, &off).expect("no data in the role is still shown");
        assert_eq!(p.sample_size, 0);
        assert!(p.reason.contains("no utility games"), "{}", p.reason);
        assert!(my_pick(&b, None, &DraftContext { my_champ: 0, ..off }).is_none());
    }
}
