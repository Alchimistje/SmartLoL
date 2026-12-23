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
