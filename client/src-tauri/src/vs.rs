//! "Picked more against <opponent>" marks on runes, spells and boots (bundle schema v10).
//!
//! What players pick in this lane matchup, not a better win rate: the ranking itself stays over
//! all games, because win rates per opponent did not improve it on held-out games.

use serde::Serialize;

use crate::buildpath::BuildPath;
use crate::bundle::{Bundle, Role};
use crate::draft::DraftContext;
use crate::stats::{Loadout, LoadoutPick};

/// A lane guess below this is too shaky to name an opponent.
const MIN_LANE_PROB: f64 = 0.6;

/// One `loadout_vs` row.
#[derive(Debug, Clone, PartialEq)]
pub struct VsRow {
    pub kind: String,
    pub option: String,
    pub games: u32,
    pub share: f64,
    pub usual_share: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VsMark {
    pub champion_id: i32,
    pub champion_name: String,
    /// Pick share in this matchup and against everyone else (0-1).
    pub share: f64,
    pub usual_share: f64,
    /// Games with this option in the matchup.
    pub games: u32,
}

/// A part players buy in the first ten minutes clearly more against my lane opponent.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VsPart {
    pub item_id: i32,
    pub item_name: String,
    pub gold: f64,
    pub vs: VsMark,
}

/// Parts shown at once.
const MAX_PARTS: usize = 2;

/// The parts to think of against `enemy`, biggest difference first, until I hold them or have my
/// 1st item. `held` = my inventory (empty before the game).
pub fn mark_parts(b: &Bundle, names: &crate::ddragon::Names, path: &mut BuildPath, role: Role, enemy: Option<i32>, held: &std::collections::HashSet<i32>) {
    let Some(enemy) = enemy.filter(|_| path.role == role.as_str()) else { return };
    if path.steps.iter().any(|s| s.kind == "item1" && s.status == "done") {
        return;
    }
    let champ = path.champion_id;
    let owned = names.with_components(held);
    let Some(rows) = b.loadout_vs.get(&(champ, role, enemy)) else { return };
    let mut rows: Vec<(i32, &VsRow)> = rows.iter().filter(|r| r.kind == "part").filter_map(|r| Some((r.option.parse().ok()?, r))).collect();
    rows.sort_by(|a, b| (b.1.share - b.1.usual_share).total_cmp(&(a.1.share - a.1.usual_share)));
    let mut out: Vec<VsPart> = Vec::new();
    for (id, r) in rows {
        // Null-Magic Mantle or the Spectre's Cowl made from it: one of them says it.
        let same = out.iter().any(|p| names.derives_from(p.item_id, &[id].into()) || names.derives_from(id, &[p.item_id].into()));
        if same || owned.contains(&id) || crate::exclusive::clashes(&b.item_groups, names, id, held) {
            continue;
        }
        let Some(vs) = mark(b, champ, role, enemy, "part", &r.option) else { continue };
        out.push(VsPart { item_id: id, item_name: names.item(id), gold: names.gold(id), vs });
    }
    out.truncate(MAX_PARTS);
    path.vs_parts = out;
}

/// The revealed enemy I (or my duo) will lane against in `role`, when its lane is clear enough.
pub fn opponent(ctx: &DraftContext, role: Role) -> Option<i32> {
    let e = ctx.enemies.iter().find(|s| s.role == role)?.champ;
    ctx.enemy_roles.iter().any(|g| g.champion_id == e && g.prob >= MIN_LANE_PROB).then_some(e)
}

fn mark(b: &Bundle, champ: i32, role: Role, enemy: i32, kind: &str, option: &str) -> Option<VsMark> {
    let r = b.loadout_vs.get(&(champ, role, enemy))?.iter().find(|r| r.kind == kind && r.option == option)?;
    Some(VsMark {
        champion_id: enemy,
        champion_name: b.name(enemy),
        share: r.share,
        usual_share: r.usual_share,
        games: r.games,
    })
}

/// Mark the offered rune pages (by keystone), spell pairs and boots. `role` = the lane `enemy` is in.
pub fn mark_loadout(b: &Bundle, l: &mut Loadout, role: Role, enemy: Option<i32>) {
    // The loadout can fall back to the champion's main role: then this is another lane's opponent.
    let Some(enemy) = enemy.filter(|_| l.role == role.as_str()) else { return };
    let champ = l.champion_id;
    let set = |p: &mut LoadoutPick| {
        p.vs = match p.kind.as_str() {
            "runes" => crate::draft::keystone(&p.option)
                .and_then(|k| mark(b, champ, role, enemy, "keystone", &k.to_string())),
            k @ ("keystone" | "spells" | "boots") => mark(b, champ, role, enemy, k, &p.option),
            _ => None,
        };
    };
    l.picks.iter_mut().chain(l.rune_options.iter_mut()).chain(l.spell_options.iter_mut()).for_each(set);
}

/// Mark the boots in the build path and its branches.
pub fn mark_build(b: &Bundle, path: &mut BuildPath, role: Role, enemy: Option<i32>) {
    let Some(enemy) = enemy.filter(|_| path.role == role.as_str()) else { return };
    let champ = path.champion_id;
    let steps = path.steps.iter_mut().chain(path.branches.iter_mut().flat_map(|x| x.steps.iter_mut()));
    for o in steps.filter(|s| s.kind == "boots").flat_map(|s| s.options.iter_mut()) {
        o.vs = mark(b, champ, role, enemy, "boots", &o.item_id.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::RoleGuess;

    fn bundle() -> Bundle {
        let mut b = Bundle::default();
        let row = |kind: &str, option: &str| VsRow { kind: kind.into(), option: option.into(), games: 120, share: 0.34, usual_share: 0.21 };
        b.loadout_vs.insert((1, Role::Middle, 238), vec![row("keystone", "8112"), row("spells", "4+21"), row("boots", "3047")]);
        b
    }

    fn pick(kind: &str, option: &str) -> LoadoutPick {
        LoadoutPick { kind: kind.into(), label: String::new(), option: option.into(), wpa: 0.0, win_rate: 0.5, games: 100, share: 0.0, vs: None }
    }

    fn loadout() -> Loadout {
        Loadout {
            champion_id: 1,
            champion_name: "Annie".into(),
            role: "MIDDLE".into(),
            sample_size: 1000,
            picks: vec![pick("boots", "3047"), pick("start", "3047")],
            rune_options: vec![pick("runes", "8100:8112,8139|8200:8210|5005"), pick("runes", "8200:8229,8226|8100:8139|5005")],
            spell_options: vec![pick("spells", "4+14"), pick("spells", "4+21")],
        }
    }

    #[test]
    fn marks_only_what_is_picked_more() {
        let b = bundle();
        let mut l = loadout();
        mark_loadout(&b, &mut l, Role::Middle, Some(238));
        let on = |v: &[LoadoutPick]| v.iter().map(|p| p.vs.is_some()).collect::<Vec<_>>();
        assert_eq!((on(&l.picks), on(&l.rune_options), on(&l.spell_options)), (vec![true, false], vec![true, false], vec![false, true]));
        let m = l.rune_options[0].vs.clone().unwrap();
        assert_eq!((m.champion_id, m.games, m.share, m.usual_share), (238, 120, 0.34, 0.21));
        // Nothing about the ranking or the numbers changes.
        for (a, z) in l.rune_options.iter().zip(loadout().rune_options.iter()) {
            assert_eq!((&a.option, a.wpa, a.games), (&z.option, z.wpa, z.games));
        }
        for (role, enemy) in [(Role::Middle, None), (Role::Middle, Some(99)), (Role::Top, Some(238))] {
            let mut l = loadout();
            mark_loadout(&b, &mut l, role, enemy);
            assert_eq!(l, loadout(), "{role:?} {enemy:?}");
        }
    }

    #[test]
    fn parts_against_the_opponent_until_i_hold_them() {
        let mut b = bundle();
        let part = |id: i32, share| VsRow { kind: "part".into(), option: id.to_string(), games: 90, share, usual_share: 0.1 };
        b.loadout_vs.insert((1, Role::Middle, 238), vec![part(1029, 0.3), part(2420, 0.6), part(1033, 0.25), part(1057, 0.4), part(3076, 0.22)]);
        let names = crate::ddragon::Names { item_from: [(1057, vec![1033]), (3076, vec![1029])].into(), ..Default::default() };
        let get = |held: &[i32], done: bool, enemy| {
            let step = crate::buildpath::BuildStep {
                kind: "item1".into(), status: if done { "done" } else { "next" }.into(), options: vec![], components: vec![], gold_left: 0.0, target: 0,
            };
            let mut p = BuildPath { champion_id: 1, role: "MIDDLE".into(), steps: vec![step], ..Default::default() };
            mark_parts(&b, &names, &mut p, Role::Middle, enemy, &held.iter().copied().collect());
            p.vs_parts.iter().map(|x| x.item_id).collect::<Vec<_>>()
        };
        assert_eq!(get(&[], false, Some(238)), vec![2420, 1057]);
        assert_eq!(get(&[2420], false, Some(238)), vec![1057, 1029], "held ones make room, a part of one listed doesn't count twice");
        assert!(get(&[], true, Some(238)).is_empty() && get(&[], false, Some(99)).is_empty() && get(&[], false, None).is_empty());
    }

    #[test]
    fn opponent_needs_a_clear_lane() {
        let guess = |prob| vec![RoleGuess { champion_id: 238, role: "MIDDLE".into(), prob }];
        let ctx = |prob| DraftContext {
            blue: true, my_role: Some(Role::Middle), my_champ: 1, allies: vec![],
            enemies: vec![crate::draft::Slot { champ: 238, role: Role::Middle }],
            unavailable: Default::default(), enemy_roles: guess(prob),
        };
        assert_eq!(opponent(&ctx(0.9), Role::Middle), Some(238));
        assert_eq!(opponent(&ctx(0.4), Role::Middle), None);
        assert_eq!(opponent(&ctx(0.9), Role::Top), None);
    }
}
