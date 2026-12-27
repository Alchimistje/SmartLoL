//! Kai'Sa's evolves: which basic abilities my items and level already upgrade, and which offered
//! items would complete the next one.
//!
//! The game counts permanent stats from items and level growth only, so runes and buffs (and with
//! them the live stat totals) say too much. Stats an item builds up over time (Rod of Ages, a Tear
//! item, Dark Seal) are not in its base stats: progress can be a little higher than shown.

use serde::Serialize;

use crate::buildpath::{parts_toward, BuildPath};
use crate::ddragon::Names;

const KAISA: i32 = 145;
/// Ability, stat, and what each needs (patch 16.24 game data).
const NEEDS: [(&str, &str, f64); 3] = [("Q", "AD", 100.0), ("W", "AP", 100.0), ("E", "AS", 100.0)];
/// Growth per level of attack damage, ability power and attack speed (%).
const GROWTH: [f64; 3] = [2.6, 0.0, 1.8];

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Evolve {
    /// Q | W | E
    pub ability: String,
    /// AD | AP | AS
    pub stat: String,
    pub have: f64,
    pub need: f64,
}

fn stats(names: &Names, bag: &[i32], level: u32) -> [f64; 3] {
    let n = level.clamp(1, 18) as f64 - 1.0;
    let mut s = GROWTH.map(|g| g * n * (0.7025 + 0.0175 * n));
    for i in bag {
        for (sum, x) in s.iter_mut().zip(names.item_stats.get(i).copied().unwrap_or_default()) {
            *sum += x;
        }
    }
    s
}

fn done(s: [f64; 3]) -> [bool; 3] {
    std::array::from_fn(|k| s[k] + 1e-6 >= NEEDS[k].2)
}

/// Fill in my progress and mark the items (and parts) that complete an evolve.
pub fn mark(names: &Names, path: &mut BuildPath, bag: &[i32], level: u32) {
    if path.champion_id != KAISA || names.item_stats.is_empty() {
        return;
    }
    let now = stats(names, bag, level);
    path.evolve = NEEDS
        .iter()
        .zip(now)
        .map(|((ability, stat, need), have)| Evolve { ability: ability.to_string(), stat: stat.to_string(), have, need: *need })
        .collect();
    let had = done(now);
    let completes = |item: i32| -> Vec<String> {
        let mut after = bag.to_vec();
        parts_toward(names, item, &mut after); // used up by the purchase
        after.push(item);
        let has = done(stats(names, &after, level));
        (0..3).filter(|&k| has[k] && !had[k]).map(|k| NEEDS[k].0.to_string()).collect()
    };
    let steps = path.steps.iter_mut().chain(path.branches.iter_mut().flat_map(|b| b.steps.iter_mut()));
    for s in steps.filter(|s| s.status != "done" && !matches!(s.kind.as_str(), "start" | "back")) {
        for o in s.options.iter_mut().filter(|o| !o.owned) {
            o.evolves = completes(o.item_id);
        }
        for c in s.components.iter_mut().filter(|c| !c.owned) {
            c.evolves = completes(c.item_id);
        }
    }
    for o in path.late.iter_mut().chain(path.branches.iter_mut().flat_map(|b| b.late.iter_mut())) {
        o.evolves = completes(o.item_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Names {
        Names {
            item_from: [(3115, vec![1026, 3108])].into(),
            item_stats: [(6672, [45.0, 0.0, 40.0]), (3124, [30.0, 30.0, 25.0]), (3115, [0.0, 80.0, 50.0]), (1026, [0.0, 45.0, 0.0]), (3108, [0.0, 25.0, 0.0])].into(),
            ..Default::default()
        }
    }

    #[test]
    fn levels_and_items_count() {
        let n = names();
        assert_eq!(stats(&n, &[], 1), [0.0; 3]);
        let s = stats(&n, &[], 18);
        assert!((s[0] - 44.2).abs() < 1e-9 && (s[2] - 30.6).abs() < 1e-9, "full growth at 18: {s:?}");
        // Kraken Slayer and Rageblade: Q at level 11 (75 AD + 22.8), not yet; at 12 it is there.
        assert!(!done(stats(&n, &[6672, 3124], 11))[0]);
        assert!(done(stats(&n, &[6672, 3124], 12))[0]);
    }

    #[test]
    fn an_item_replaces_its_parts() {
        let n = names();
        let mut p = BuildPath { champion_id: KAISA, live: true, ..Default::default() };
        let opt = |id| crate::buildpath::BuildOption { item_id: id, ..Default::default() };
        p.late = vec![opt(3115), opt(1026)];
        // 30 + 45 AP held; Nashor's eats the wand: 110 AP and 100+% attack speed.
        mark(&n, &mut p, &[6672, 3124, 1026], 9);
        assert_eq!(p.evolve.iter().map(|e| e.have.round()).collect::<Vec<_>>(), vec![93.0, 75.0, 77.0]);
        assert_eq!(p.late[0].evolves, vec!["W", "E"]);
        assert_eq!(p.late[1].evolves, vec!["W"], "a second wand would do for W");
        p.champion_id = 222;
        p.evolve.clear();
        mark(&n, &mut p, &[6672], 9);
        assert!(p.evolve.is_empty(), "other champions don't evolve like this");
    }
}
