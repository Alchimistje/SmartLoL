//! Enemy-comp aware item ranking.
//!
//! The plant splits item WPA by enemy-comp flags (`item_wpa_ctx`, schema v4)
//! and ships the flag rules in bundle meta (`enemy_ctx`), so the client flags
//! a live or drafted enemy team exactly like the training data was flagged.

use std::collections::HashSet;

use serde::Deserialize;

use crate::bundle::{Bundle, ItemWpa, Role};
use crate::m5::damage_class;

/// A context estimate needs at least this many games to override the overall WPA.
pub const MIN_CTX_GAMES: u32 = 30;
/// An item needs this share of the games of its slot's most bought item to be ranked at all:
/// rare buys top a list on noise alone.
pub const MIN_ITEM_SHARE: f64 = 0.02;
/// The plant shrinks a context row towards 0 with this many pseudo-games, at this average weight
/// per game. Put the item's own score in their place, or every small sample looks bad.
const CTX_PRIOR_GAMES: f64 = 50.0;
const CTX_GAME_WEIGHT: f64 = 0.42;

/// Flag rules from bundle meta `enemy_ctx`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct CtxRules {
    pub healers: HashSet<i32>,
    pub ad_heavy: usize,
    pub ap_heavy: usize,
    pub tanky: usize,
    pub healing: usize,
}

impl Default for CtxRules {
    fn default() -> Self {
        CtxRules { healers: HashSet::new(), ad_heavy: 3, ap_heavy: 3, tanky: 2, healing: 2 }
    }
}

/// One `item_wpa_ctx` row.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemWpaCtx {
    pub item_id: i32,
    pub slot: u32,
    pub ctx: String,
    pub games: u32,
    pub wins: u32,
    pub wpa: f64,
    pub wpa_se: f64,
}

pub fn label(flag: &str) -> &'static str {
    match flag {
        "ad_heavy" => "AD-heavy",
        "ap_heavy" => "AP-heavy",
        "tanky" => "tanky",
        "healing" => "healing",
        _ => "",
    }
}

/// Flags the enemy team triggers (champion ids; unknown ids are ignored).
pub fn enemy_flags(b: &Bundle, enemies: &[i32]) -> Vec<&'static str> {
    let r = &b.ctx_rules;
    let class = |c: &i32| damage_class(b.tags.get(c).map(Vec::as_slice).unwrap_or_default());
    let count = |k: &str| enemies.iter().filter(|c| class(c) == k).count();
    let healers = enemies.iter().filter(|c| r.healers.contains(c)).count();
    let mut out = Vec::new();
    if count("AD") >= r.ad_heavy {
        out.push("ad_heavy");
    }
    if count("AP") >= r.ap_heavy {
        out.push("ap_heavy");
    }
    if count("tank") >= r.tanky {
        out.push("tanky");
    }
    if !r.healers.is_empty() && healers >= r.healing {
        out.push("healing");
    }
    out
}

/// Item WPA under the active flags, games-weighted over flags with enough games.
#[derive(Debug, Clone, PartialEq)]
pub struct CtxScore {
    pub wpa: f64,
    pub wpa_se: f64,
    pub games: u32,
    pub wins: u32,
    /// Flags that contributed, strongest effect first.
    pub flags: Vec<&'static str>,
}

/// `overall`: the item's WPA over all games in this slot.
pub fn ctx_score(
    b: &Bundle,
    champ: i32,
    role: Role,
    item: i32,
    slot: u32,
    flags: &[&'static str],
    overall: f64,
) -> Option<CtxScore> {
    let rows = b.item_wpa_ctx.get(&(champ, role))?;
    let towards_overall = |r: &ItemWpaCtx| {
        r.wpa + CTX_PRIOR_GAMES * overall / (CTX_GAME_WEIGHT * r.games as f64 + CTX_PRIOR_GAMES)
    };
    let mut used: Vec<(&'static str, &ItemWpaCtx)> = flags
        .iter()
        .filter_map(|f| {
            rows.iter()
                .find(|r| r.item_id == item && r.slot == slot && r.ctx == *f && r.games >= MIN_CTX_GAMES)
                .map(|r| (*f, r))
        })
        .collect();
    if used.is_empty() {
        return None;
    }
    used.sort_by(|a, b| b.1.wpa.abs().total_cmp(&a.1.wpa.abs()));
    let g: f64 = used.iter().map(|(_, r)| r.games as f64).sum();
    let wpa = used.iter().map(|(_, r)| towards_overall(r) * r.games as f64).sum::<f64>() / g;
    let se = (used.iter().map(|(_, r)| (r.wpa_se * r.games as f64).powi(2)).sum::<f64>()).sqrt() / g;
    // Games and wins of the same (biggest) sample, so the win rate belongs to one.
    let (games, wins) = used.iter().map(|(_, r)| (r.games, r.wins)).max().unwrap_or((0, 0));
    Some(CtxScore {
        wpa,
        wpa_se: se,
        games,
        wins,
        flags: used.into_iter().map(|(f, _)| f).collect(),
    })
}

/// An `item_wpa` row re-scored for this enemy comp (falls back to the overall WPA).
#[derive(Debug, Clone)]
pub struct Ranked<'a> {
    pub row: &'a ItemWpa,
    pub wpa: f64,
    pub wpa_se: f64,
    pub games: u32,
    pub ctx: Option<CtxScore>,
}

/// Candidates for `slot` that people actually buy, not owned, best first under the enemy comp.
pub fn rank_slot<'a>(
    b: &'a Bundle,
    champ: i32,
    role: Role,
    slot: u32,
    owned: &HashSet<i32>,
    flags: &[&'static str],
) -> Vec<Ranked<'a>> {
    let Some(rows) = b.item_wpa.get(&(champ, role)) else { return vec![] };
    let top = rows.iter().filter(|r| r.slot == slot).map(|r| r.games).max().unwrap_or(0) as f64;
    let mut out: Vec<Ranked> = rows
        .iter()
        // On all games of the item: its games against this comp say nothing about how common it is.
        .filter(|r| r.slot == slot && r.games as f64 >= top * MIN_ITEM_SHARE && !owned.contains(&r.item_id))
        .map(|r| match ctx_score(b, champ, role, r.item_id, slot, flags, r.wpa) {
            Some(c) => Ranked { row: r, wpa: c.wpa, wpa_se: c.wpa_se, games: c.games, ctx: Some(c) },
            None => Ranked { row: r, wpa: r.wpa, wpa_se: r.wpa_se, games: r.games, ctx: None },
        })
        .collect();
    out.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
    out
}

pub fn flags_text(flags: &[&str]) -> String {
    flags.iter().map(|f| label(f)).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> Bundle {
        let mut b = Bundle::default();
        let tag = |s: &str| vec![s.to_string()];
        for (id, t) in [(1, "Fighter"), (2, "Marksman"), (3, "Assassin"), (4, "Mage"), (5, "Tank"), (6, "Tank")] {
            b.tags.insert(id, tag(t));
        }
        b.ctx_rules = CtxRules { healers: [4, 5].into_iter().collect(), ..Default::default() };
        let w = |item, wpa, games| ItemWpa { item_id: item, slot: 1, games, wins: games / 2, wpa, wpa_se: 0.01, avg_minute: 12.0, avg_p: None };
        b.item_wpa.insert((10, Role::Top), vec![w(100, 0.02, 500), w(200, 0.01, 500)]);
        let c = |item, ctx: &str, wpa, games| ItemWpaCtx { item_id: item, slot: 1, ctx: ctx.into(), games, wins: games / 2, wpa, wpa_se: 0.02 };
        b.item_wpa_ctx.insert(
            (10, Role::Top),
            vec![c(200, "ad_heavy", 0.05, 100), c(100, "ad_heavy", -0.01, 100), c(100, "healing", 0.03, 10)],
        );
        b
    }

    #[test]
    fn flags() {
        let b = bundle();
        assert_eq!(enemy_flags(&b, &[1, 2, 3, 4, 5]), vec!["ad_heavy", "healing"]);
        assert_eq!(enemy_flags(&b, &[4, 5, 6]), vec!["tanky", "healing"]);
        assert!(enemy_flags(&b, &[]).is_empty());
    }

    #[test]
    fn ranking_uses_context() {
        let b = bundle();
        let none = rank_slot(&b, 10, Role::Top, 1, &HashSet::new(), &[]);
        assert_eq!(none[0].row.item_id, 100);
        let ad = rank_slot(&b, 10, Role::Top, 1, &HashSet::new(), &["ad_heavy", "healing"]);
        assert_eq!(ad[0].row.item_id, 200);
        assert_eq!(ad[0].ctx.as_ref().unwrap().flags, vec!["ad_heavy"]);
        // the healing row has too few games to count
        assert_eq!(ad[1].ctx.as_ref().unwrap().flags, vec!["ad_heavy"]);
        assert_eq!(flags_text(&["ad_heavy", "healing"]), "AD-heavy, healing");
        // Small context samples lean on the item's own score, not on zero.
        let s = ad[0].ctx.as_ref().unwrap();
        assert!(s.wpa > 0.05 && s.wpa < 0.06, "{}", s.wpa);
    }

    #[test]
    fn rare_items_stay_out_under_a_flag() {
        let mut b = bundle();
        let rows = b.item_wpa.get_mut(&(10, Role::Top)).unwrap();
        rows[0].games = 100_000;
        rows[1].games = 90_000;
        // 170 games against 100,000: tops the list on noise, and has no context row of its own.
        rows.push(ItemWpa { item_id: 300, games: 170, wpa: 0.2, ..rows[0].clone() });
        let ad = rank_slot(&b, 10, Role::Top, 1, &HashSet::new(), &["ad_heavy"]);
        assert_eq!(ad.iter().map(|r| r.row.item_id).collect::<Vec<_>>(), vec![200, 100]);
    }
}
