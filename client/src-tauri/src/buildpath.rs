//! Branching build path (Coachless-style): starter → first back → 1st item → boots → 2nd item
//! → 3rd item → late game, each step a ranked "pick one" set by WPA (re-scored
//! for the enemy comp when the bundle has context rows). In game the path is
//! tracked against my inventory: finished steps show what I bought, the current
//! step shows the best options and which components I already hold.
//!
//! With schema v11 bundles every offered 1st item is its own branch: the first back, boots, later
//! items and runes of players who built that item first.

use std::collections::HashSet;

use serde::Serialize;

use crate::bundle::{Bundle, Role};
use crate::ddragon::Names;

/// Options per step, and late-game items.
const STEP_OPTIONS: usize = 4;
const LATE_OPTIONS: usize = 10;
/// Hide options bought in fewer games than this (`comp::rank_slot` drops the rare ones).
const MIN_GAMES: u32 = 30;
/// Win chance before buying this far above the slot's average = bought mostly when ahead ("win more").
const WIN_MORE_P: f64 = 0.05;
/// Budgets for the first back: up to 600, up to 1000, and more gold.
const BACK_BUDGETS: [f64; 2] = [600.0, 1000.0];
/// A first back needs this share of the purchases within its budget.
const MIN_BACK_SHARE: f64 = 0.10;
/// A branch with fewer options than this for a step shows the general ranking instead.
const MIN_BRANCH_OPTIONS: usize = 2;
/// Cheapest item that counts as a first-back purchase (a Glowing Mote or Dagger).
const MIN_GEAR_GOLD: f64 = 200.0;

/// One `build_path` row: what players bought (or which keystone they took) given their first item.
#[derive(Debug, Clone, PartialEq)]
pub struct PathRow {
    /// back | boots | item2 | item3 | keystone
    pub kind: String,
    /// An item id, a keystone id, or for `back` a purchase like `1036x2+1001`.
    pub option: String,
    pub games: u32,
    pub share: f64,
    pub wpa: f64,
    pub wpa_se: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildOption {
    pub item_id: i32,
    /// Further items of a starter (potions etc.), repeated per count.
    pub extra_ids: Vec<i32>,
    pub item_name: String,
    pub gold: f64,
    /// Percentage points, with standard error.
    pub wpa: f64,
    pub wpa_se: f64,
    pub games: u32,
    /// I hold it (or something upgraded from it).
    pub owned: bool,
    /// WPA re-scored for this enemy comp.
    pub vs_comp: bool,
    /// Average win chance (0–1) just before buying it; None in older bundles.
    pub avg_p: Option<f64>,
    /// Bought mostly by players who were already ahead.
    pub win_more: bool,
    /// WPA (points) when bought behind / even / ahead; None = too few games.
    pub behind: Option<f64>,
    pub even: Option<f64>,
    pub ahead: Option<f64>,
    /// Boots picked clearly more against my lane opponent.
    pub vs: Option<crate::vs::VsMark>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub item_id: i32,
    pub gold: f64,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildStep {
    /// start | back | item1 | boots | item2 | item3
    pub kind: String,
    /// done | current | next
    pub status: String,
    /// Best first. A done step lists what I bought first (marked owned).
    pub options: Vec<BuildOption>,
    /// Current step only: recipe of the top option, with what I already hold.
    pub components: Vec<Component>,
    /// Gold still needed for the top option after owned components.
    pub gold_left: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BuildPath {
    pub champion_id: i32,
    pub role: String,
    pub steps: Vec<BuildStep>,
    /// 4th+ items, best first.
    pub late: Vec<BuildOption>,
    /// Enemy-comp flags the ranking used ("healing, tanks"), empty when none.
    pub vs_comp: String,
    pub live: bool,
    /// One per offered 1st item (best first; `steps` and `late` above are the first one). Empty
    /// once the 1st item is bought, or without the data.
    pub branches: Vec<Branch>,
}

/// The build when going for `item_id` first.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub item_id: i32,
    pub steps: Vec<BuildStep>,
    pub late: Vec<BuildOption>,
    /// Keystones taken with this item, most played first.
    pub keystones: Vec<KeystoneShare>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct KeystoneShare {
    pub keystone: i64,
    /// 0-1 of the players who built this item first.
    pub share: f64,
    pub games: u32,
}

/// `1056+2003x2` → [1056, 2003, 2003].
fn parse_start(option: &str) -> Vec<i32> {
    option
        .split('+')
        .flat_map(|part| {
            let (id, n) = part.split_once('x').map(|(a, b)| (a, b.parse().unwrap_or(1))).unwrap_or((part, 1));
            std::iter::repeat_n(id.trim().parse::<i32>().ok(), n)
        })
        .flatten()
        .collect()
}

/// Games-weighted average win chance before buying, over a slot's items.
fn usual_p<'a>(rows: impl Iterator<Item = &'a crate::bundle::ItemWpa>) -> Option<f64> {
    let (s, n) = rows
        .filter_map(|r| r.avg_p.map(|p| (p, r.games as f64)))
        .fold((0.0, 0.0), |(s, n), (p, g)| (s + p * g, n + g));
    (n > 0.0).then(|| s / n)
}

/// First backs worth offering, cheapest first: the best one per budget, plus the best of the rest.
/// How much gold you have decides, so options at different prices are not ranked against each other.
fn back_rows<'a>(rows: &'a [PathRow], names: &Names) -> Vec<(&'a PathRow, Vec<i32>, f64)> {
    let all: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "back" && r.games >= MIN_GAMES)
        .map(|r| {
            let ids = parse_start(&r.option);
            let gold: f64 = ids.iter().map(|i| names.gold(*i)).sum();
            (r, ids, gold)
        })
        .filter(|(_, ids, _)| !ids.is_empty())
        .collect();
    let budget = |g: f64| BACK_BUDGETS.iter().filter(|b| g >= **b).count();
    let mut pool: Vec<_> = Vec::new();
    for k in 0..=BACK_BUDGETS.len() {
        let same: Vec<_> = all.iter().filter(|x| budget(x.2) == k).collect();
        let games: u32 = same.iter().map(|x| x.0.games).sum();
        pool.extend(same.into_iter().filter(|x| x.0.games as f64 >= MIN_BACK_SHARE * games as f64).cloned());
    }
    pool.sort_by(|a, b| b.0.wpa.total_cmp(&a.0.wpa).then(b.0.games.cmp(&a.0.games)));
    let mut out: Vec<_> = Vec::new();
    for k in 0..=BACK_BUDGETS.len() {
        if let Some(p) = pool.iter().position(|x| budget(x.2) == k) {
            out.push(pool.remove(p));
        }
    }
    out.extend(pool.into_iter().take(STEP_OPTIONS - out.len()));
    out.sort_by(|a, b| a.2.total_cmp(&b.2).then(a.0.option.cmp(&b.0.option)));
    out
}

/// Something bought since the start: any held item of value that isn't a start item or grown from one.
fn has_been_back(names: &Names, held: &HashSet<i32>, start: &HashSet<i32>) -> bool {
    held.iter().any(|&i| {
        names.gold(i) >= MIN_GEAR_GOLD
            && !start.contains(&i)
            // quest items grow by themselves, at the price of the start item
            && !start.iter().any(|s| names.derives_from(i, &[*s].into()) && names.gold(i) <= names.gold(*s))
    })
}

/// Build path for `champ` in `role`, with one branch per offered 1st item.
/// `held` = my inventory (empty before the game).
pub fn build_path(
    b: &Bundle,
    names: &Names,
    champ: i32,
    role: Role,
    enemies: &[i32],
    held: &HashSet<i32>,
    live: bool,
) -> Option<BuildPath> {
    let general = plan(b, names, champ, role, enemies, held, live, None)?;
    let known = |i: i32| b.build_path.contains_key(&(champ, role, i));
    let Some(item1) = general.steps.iter().find(|s| s.kind == "item1") else { return Some(general) };
    if item1.status == "done" {
        // Already bought: the rest follows that item.
        let first = item1.options[0].item_id;
        return if known(first) { plan(b, names, champ, role, enemies, held, live, Some(first)) } else { Some(general) };
    }
    let firsts: Vec<i32> = item1.options.iter().map(|o| o.item_id).collect();
    if !firsts.iter().any(|i| known(*i)) {
        return Some(general);
    }
    let branches: Vec<Branch> = firsts
        .iter()
        .filter_map(|&i| {
            let p = plan(b, names, champ, role, enemies, held, live, Some(i))?;
            let mut keystones: Vec<KeystoneShare> = b
                .build_path
                .get(&(champ, role, i))
                .into_iter()
                .flatten()
                .filter(|r| r.kind == "keystone")
                .filter_map(|r| Some(KeystoneShare { keystone: r.option.parse().ok()?, share: r.share, games: r.games }))
                .collect();
            keystones.sort_by(|a, b| b.games.cmp(&a.games).then(a.keystone.cmp(&b.keystone)));
            Some(Branch { item_id: i, steps: p.steps, late: p.late, keystones })
        })
        .collect();
    let top = branches.first()?.clone();
    Some(BuildPath { steps: top.steps, late: top.late, branches, ..general })
}

/// One build; `first` = the 1st item it is for (None = whatever it is).
#[allow(clippy::too_many_arguments)]
fn plan(
    b: &Bundle,
    names: &Names,
    champ: i32,
    role: Role,
    enemies: &[i32],
    held: &HashSet<i32>,
    live: bool,
    first: Option<i32>,
) -> Option<BuildPath> {
    b.item_wpa.get(&(champ, role))?;
    let branch: &[PathRow] = first.and_then(|f| b.build_path.get(&(champ, role, f))).map_or(&[], |v| v);
    let flags = crate::comp::enemy_flags(b, enemies);
    let owned = names.with_components(held);
    let opt = |id: i32, wpa: f64, se: f64, games: u32, vs_comp: bool| BuildOption {
        item_id: id,
        extra_ids: vec![],
        item_name: names.item(id),
        gold: names.gold(id),
        wpa: wpa * 100.0,
        wpa_se: se * 100.0,
        games,
        owned: owned.contains(&id),
        vs_comp,
        avg_p: None,
        win_more: false,
        behind: None,
        even: None,
        ahead: None,
        vs: None,
    };
    // All candidates for a slot (owned included), best first, noise filtered.
    let ranked = |slot: u32| -> Vec<BuildOption> {
        let r = crate::comp::rank_slot(b, champ, role, slot, &HashSet::new(), &flags);
        let usual = usual_p(r.iter().map(|x| x.row));
        let states = b.item_wpa_state.get(&(champ, role));
        r.into_iter()
            .filter(|x| x.row.games >= MIN_GAMES)
            .map(|x| {
                let st = states.and_then(|m| m.get(&(x.row.item_id, slot))).copied().unwrap_or_default();
                let pts = |v: Option<(f64, u32)>| v.map(|(w, _)| w * 100.0);
                BuildOption {
                    avg_p: x.row.avg_p,
                    // Boots come early for everyone: only completed items can be "win more".
                    win_more: slot > 0 && matches!((x.row.avg_p, usual), (Some(p), Some(u)) if p - u >= WIN_MORE_P),
                    behind: pts(st.behind),
                    even: pts(st.even),
                    ahead: pts(st.ahead),
                    ..opt(x.row.item_id, x.wpa, x.wpa_se, x.games, x.ctx.is_some())
                }
            })
            .collect()
    };
    // The same slot among players who built `first`: their numbers, plus what this enemy comp
    // adds to or takes from the item in general.
    let after_first = |kind: &str, slot: u32| -> Vec<BuildOption> {
        let all: Vec<BuildOption> = ranked(slot).into_iter().filter(|o| slot == 0 || Some(o.item_id) != first).collect();
        let base = |id: i32| b.item_wpa[&(champ, role)].iter().find(|r| r.item_id == id && r.slot == slot).map(|r| r.wpa * 100.0);
        let mut out: Vec<BuildOption> = all
            .iter()
            .filter_map(|o| {
                let r = branch.iter().find(|r| r.kind == kind && r.option.parse() == Ok(o.item_id) && r.games >= MIN_GAMES)?;
                let comp = if o.vs_comp { o.wpa - base(o.item_id)? } else { 0.0 };
                Some(BuildOption { wpa: r.wpa * 100.0 + comp, wpa_se: r.wpa_se * 100.0, games: r.games, ..o.clone() })
            })
            .collect();
        if out.len() < MIN_BRANCH_OPTIONS.min(all.len()) {
            return all;
        }
        out.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
        out
    };

    let mut steps: Vec<BuildStep> = Vec::new();
    let mut start_ids: HashSet<i32> = HashSet::new();

    // Starter: pre-game loadout rows (kind "start"), pick one.
    if let Some(lrows) = b.loadout.get(&(champ, role)) {
        let mut starts: Vec<_> = lrows.iter().filter(|r| r.kind == "start" && r.games >= MIN_GAMES).collect();
        starts.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
        start_ids = lrows.iter().filter(|r| r.kind == "start").flat_map(|r| parse_start(&r.option)).collect();
        let options: Vec<BuildOption> = starts
            .iter()
            .take(STEP_OPTIONS)
            .filter_map(|r| {
                let ids = parse_start(&r.option);
                let first = *ids.first()?;
                let mut o = opt(first, r.wpa, r.wpa_se, r.games, false);
                o.gold = ids.iter().map(|i| names.gold(*i)).sum();
                o.extra_ids = ids[1..].to_vec();
                o.owned = held.contains(&first);
                Some(o)
            })
            .collect();
        if !options.is_empty() {
            steps.push(BuildStep {
                kind: "start".into(),
                status: if live { "done" } else { "current" }.into(),
                options,
                components: vec![],
                gold_left: 0.0,
            });
        }
    }

    // First back: until I have bought something.
    let mut back_now = false;
    if !live || !has_been_back(names, held, &start_ids) {
        let mut rows = back_rows(branch, names);
        if rows.is_empty() {
            rows = b.build_path.get(&(champ, role, 0)).map(|v| back_rows(v, names)).unwrap_or_default();
        }
        let options: Vec<BuildOption> = rows
            .into_iter()
            .map(|(r, ids, gold)| BuildOption {
                gold,
                extra_ids: ids[1..].to_vec(),
                owned: false,
                item_name: ids.iter().map(|i| names.item(*i)).collect::<Vec<_>>().join(" + "),
                ..opt(ids[0], r.wpa, r.wpa_se, r.games, false)
            })
            .collect();
        if !options.is_empty() {
            back_now = live;
            steps.push(BuildStep {
                kind: "back".into(),
                status: if live { "current" } else { "next" }.into(),
                options,
                components: vec![],
                gold_left: 0.0,
            });
        }
    }

    // Legendaries I hold, assigned to item1..item3 in order; boots separately.
    let held_boots = owned.iter().any(|i| b.boot_ids.contains(i));
    let mut held_legendaries: Vec<i32> = held
        .iter()
        .copied()
        .filter(|i| !names.derives_from(*i, &b.boot_ids))
        .filter_map(|i| names.completed_base(i, &b.legendary_ids))
        .collect();
    held_legendaries.sort();
    held_legendaries.dedup();
    // Nobody tells us which item came first: of what I hold, the one most often bought first.
    let first_games = |id: i32| {
        b.item_wpa[&(champ, role)].iter().find(|r| r.slot == 1 && r.item_id == id).map_or(0, |r| r.games)
    };
    let mut used: HashSet<i32> = HashSet::new();
    let slot_step = |kind: &str, slot: u32, used: &mut HashSet<i32>| -> BuildStep {
        let mut options = if slot == 1 { ranked(slot) } else { after_first(kind, slot) };
        let done = if slot == 0 {
            held_boots
        } else {
            // best-ranked held item in this slot's list, else any held legendary left
            let mut offered = options.iter().map(|o| o.item_id).filter(|id| held_legendaries.contains(id) && !used.contains(id));
            let pick = if slot == 1 { offered.max_by_key(|id| first_games(*id)) } else { offered.next() }
                .or_else(|| held_legendaries.iter().copied().find(|id| !used.contains(id)));
            if let Some(id) = pick {
                used.insert(id);
                if !options.iter().any(|o| o.item_id == id) {
                    options.insert(0, opt(id, 0.0, 0.0, 0, false));
                }
                // what I bought first
                if let Some(p) = options.iter().position(|o| o.item_id == id) {
                    let o = options.remove(p);
                    options.insert(0, BuildOption { owned: true, ..o });
                }
            }
            pick.is_some()
        };
        if slot == 0 && done {
            if let Some(p) = options.iter().position(|o| o.owned) {
                let o = options.remove(p);
                options.insert(0, o);
            }
        }
        if !done {
            // don't offer items I already hold (bought for another slot)
            options.retain(|o| !o.owned && !used.contains(&o.item_id));
        }
        options.truncate(STEP_OPTIONS);
        BuildStep {
            kind: kind.into(),
            status: if done { "done" } else { "next" }.into(),
            options,
            components: vec![],
            gold_left: 0.0,
        }
    };
    let mut path = vec![
        slot_step("item1", 1, &mut used),
        slot_step("boots", 0, &mut used),
        slot_step("item2", 2, &mut used),
        slot_step("item3", 3, &mut used),
    ];
    path.retain(|s| !s.options.is_empty());

    // Current = first unfinished step; show the recipe of its top option (or the chosen 1st item).
    if let Some(cur) = path.iter_mut().find(|s| s.status == "next").filter(|_| !back_now) {
        cur.status = "current".into();
        let chosen = cur.options.iter().find(|o| cur.kind == "item1" && Some(o.item_id) == first);
        if let Some(top) = chosen.or(cur.options.first()) {
            let from = names.item_from.get(&top.item_id).cloned().unwrap_or_default();
            let mut pool: Vec<i32> = held.iter().copied().collect(); // each held component counts once
            cur.components = from
                .iter()
                .map(|&c| {
                    let have = pool.iter().position(|h| *h == c || names.derives_from(*h, &[c].into()));
                    if let Some(p) = have {
                        pool.remove(p);
                    }
                    Component { item_id: c, gold: names.gold(c), owned: have.is_some() }
                })
                .collect();
            let owned_gold: f64 = cur.components.iter().filter(|c| c.owned).map(|c| c.gold).sum();
            cur.gold_left = (top.gold - owned_gold).max(0.0);
        }
    }
    if !live {
        // pre-game: the starter is the current step, items come after
        for s in path.iter_mut() {
            if s.status == "current" && steps.iter().any(|x| x.status == "current") {
                s.status = "next".into();
            }
        }
    }
    steps.extend(path);

    // Late game: 4th+ slots, best first, not owned or already on the path.
    let on_path: HashSet<i32> = steps.iter().filter(|s| !matches!(s.kind.as_str(), "start" | "back")).flat_map(|s| s.options.iter().map(|o| o.item_id)).collect();
    let mut late: Vec<BuildOption> = Vec::new();
    for slot in 4..=6 {
        for o in ranked(slot) {
            if !owned.contains(&o.item_id) && !on_path.contains(&o.item_id) && !late.iter().any(|l| l.item_id == o.item_id) {
                late.push(o);
            }
        }
    }
    late.sort_by(|a, b| b.wpa.total_cmp(&a.wpa));
    late.truncate(LATE_OPTIONS);

    Some(BuildPath {
        champion_id: champ,
        role: role.as_str().to_string(),
        steps,
        late,
        vs_comp: crate::comp::flags_text(&flags),
        live,
        branches: vec![],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bundle::ItemWpa;

    fn w(item_id: i32, slot: u32, wpa: f64, games: u32) -> ItemWpa {
        ItemWpa { item_id, slot, games, wins: games / 2, wpa, wpa_se: 0.005, avg_minute: 10.0, avg_p: None }
    }

    fn bundle() -> Bundle {
        let mut b = Bundle::default();
        let rows = vec![
            w(3020, 0, 0.01, 500),
            w(3158, 0, 0.02, 400),
            w(6655, 1, 0.01, 900),
            w(4645, 1, 0.03, 300),
            w(9999, 1, 0.09, 5), // too few games: hidden
            w(3089, 2, 0.02, 400),
            w(4645, 2, 0.04, 200),
            w(3157, 3, 0.03, 200),
            w(3135, 4, 0.05, 100),
            w(3089, 5, 0.01, 100),
        ];
        for r in &rows {
            if r.slot == 0 {
                b.boot_ids.insert(r.item_id);
            } else {
                b.legendary_ids.insert(r.item_id);
            }
        }
        b.item_wpa.insert((103, Role::Middle), rows);
        b
    }

    fn names() -> Names {
        Names {
            item_from: [(3175, vec![3020]), (3020, vec![1001]), (4645, vec![3916, 1026])].into_iter().collect(),
            item_gold: [(4645, 2900.0), (3916, 400.0), (1026, 850.0)].into_iter().collect(),
            ..Default::default()
        }
    }

    fn ids(o: &[BuildOption]) -> Vec<i32> {
        o.iter().map(|x| x.item_id).collect()
    }

    #[test]
    fn pregame_path_ranks_each_step() {
        let p = build_path(&bundle(), &names(), 103, Role::Middle, &[], &HashSet::new(), false).unwrap();
        let kinds: Vec<_> = p.steps.iter().map(|s| (s.kind.as_str(), s.status.as_str())).collect();
        assert_eq!(kinds, vec![("item1", "current"), ("boots", "next"), ("item2", "next"), ("item3", "next")]);
        assert_eq!(ids(&p.steps[0].options), vec![4645, 6655]); // 9999 hidden (5 games)
        assert_eq!(ids(&p.steps[1].options), vec![3158, 3020]);
        assert_eq!(ids(&p.late), vec![3135]); // 3089 is already on the path
        // recipe of the top 1st item, nothing owned yet
        assert_eq!(p.steps[0].components.len(), 2);
        assert_eq!(p.steps[0].gold_left, 2900.0);
    }

    #[test]
    fn flags_items_bought_when_already_ahead() {
        let mut b = bundle();
        for r in b.item_wpa.get_mut(&(103, Role::Middle)).unwrap() {
            r.avg_p = Some(if r.item_id == 4645 { 0.60 } else { 0.50 });
        }
        let st = crate::bundle::StateWpa { behind: Some((-0.01, 80)), even: None, ahead: Some((0.04, 200)) };
        b.item_wpa_state.entry((103, Role::Middle)).or_default().insert((4645, 1), st);
        let p = build_path(&b, &names(), 103, Role::Middle, &[], &HashSet::new(), false).unwrap();
        let o = &p.steps[0].options; // 4645 (300 games) and 6655 (900): usual win chance 52.5%
        assert!(o[0].win_more && !o[1].win_more);
        assert_eq!((o[0].behind, o[0].even, o[0].ahead), (Some(-1.0), None, Some(4.0)));
        assert_eq!((o[1].behind, o[1].avg_p), (None, Some(0.50)));
    }

    #[test]
    fn live_tracks_bought_items_and_upgraded_boots() {
        // Holding 1st item 6655, quest-upgraded boots 3175 and a component of 4645.
        let held: HashSet<i32> = [6655, 3175, 1026].into();
        let p = build_path(&bundle(), &names(), 103, Role::Middle, &[], &held, true).unwrap();
        let st = |k: &str| p.steps.iter().find(|s| s.kind == k).unwrap();
        assert_eq!(st("item1").status, "done");
        assert_eq!(st("item1").options[0].item_id, 6655);
        assert!(st("item1").options[0].owned);
        assert_eq!(st("boots").status, "done"); // 3175 counts as boots (upgraded from 3020)
        assert_eq!(st("boots").options[0].item_id, 3020);
        let cur = st("item2");
        assert_eq!(cur.status, "current");
        assert_eq!(ids(&cur.options), vec![4645, 3089]);
        assert_eq!(cur.components.iter().filter(|c| c.owned).count(), 1);
        assert_eq!(cur.gold_left, 2900.0 - 850.0);
    }

    fn row(kind: &str, option: &str, games: u32, share: f64, wpa: f64) -> PathRow {
        PathRow { kind: kind.into(), option: option.into(), games, share, wpa, wpa_se: 0.004 }
    }

    /// 6655 first → 3089 second; 4645 first → no 2nd-item data of its own.
    fn branched() -> (Bundle, Names) {
        let mut b = bundle();
        b.build_path.insert((103, Role::Middle, 0), vec![row("back", "1026", 200, 0.4, 0.01), row("back", "1052x2", 5, 0.01, 0.2)]);
        b.build_path.insert(
            (103, Role::Middle, 6655),
            vec![
                row("item2", "4645", 90, 0.3, 0.005),
                row("item2", "3089", 200, 0.6, 0.03),
                row("item2", "6655", 40, 0.1, 0.09), // never the first item again
                row("boots", "3020", 300, 0.8, 0.02),
                row("boots", "3158", 60, 0.2, 0.01),
                row("keystone", "8112", 100, 0.3, 0.0),
                row("keystone", "8369", 200, 0.7, 0.0),
            ],
        );
        let mut n = names();
        n.item_gold.extend([(1052, 400.0), (3802, 1200.0), (3802, 1200.0), (1082, 350.0), (1056, 400.0), (2003, 50.0)]);
        (b, n)
    }

    #[test]
    fn each_first_item_is_a_branch() {
        let (b, n) = branched();
        let p = build_path(&b, &n, 103, Role::Middle, &[], &HashSet::new(), false).unwrap();
        assert_eq!(p.branches.iter().map(|x| x.item_id).collect::<Vec<_>>(), vec![4645, 6655]);
        let step = |s: &[BuildStep], k: &str| ids(&s.iter().find(|x| x.kind == k).unwrap().options);
        // The path shown first is the best item's branch.
        assert_eq!((&p.steps, &p.late), (&p.branches[0].steps, &p.branches[0].late));
        // Without data of its own a branch keeps the general ranking, minus its first item.
        assert_eq!(step(&p.branches[0].steps, "item2"), vec![3089]);
        assert_eq!(step(&p.branches[1].steps, "item2"), vec![3089, 4645]);
        assert_eq!(step(&p.branches[1].steps, "boots"), vec![3020, 3158]);
        assert_eq!(step(&p.branches[0].steps, "boots"), vec![3158, 3020]);
        // The 1st-item list itself stays the same in every branch, so a click never reorders it.
        assert_eq!(step(&p.branches[0].steps, "item1"), step(&p.branches[1].steps, "item1"));
        assert_eq!(p.branches[1].keystones.iter().map(|k| k.keystone).collect::<Vec<_>>(), vec![8369, 8112]);
        // No first back in the branch: the general one, without the option seen five times.
        assert_eq!(step(&p.branches[1].steps, "back"), vec![1026]);
        // Older bundles: one path, no branches.
        let old = build_path(&bundle(), &n, 103, Role::Middle, &[], &HashSet::new(), false).unwrap();
        assert!(old.branches.is_empty() && old.steps.iter().all(|s| s.kind != "back"));
    }

    #[test]
    fn first_back_has_an_option_per_budget() {
        let (_, n) = branched();
        let rows = vec![
            row("back", "1052", 500, 0.0, -0.01),
            row("back", "1082", 300, 0.0, 0.02),      // 350 g: best cheap one
            row("back", "1026", 200, 0.0, 0.01),      // 850 g
            row("back", "1052x2", 210, 0.0, 0.03),    // 800 g: best of the middle budget
            row("back", "3802", 400, 0.0, 0.00),      // 1200 g: the only expensive one
            row("back", "1026+1052", 32, 0.0, 0.09),  // 1250 g, but 7% of that budget: too rare
        ];
        let got: Vec<_> = back_rows(&rows, &n).into_iter().map(|(r, i, g)| (r.option.clone(), i.len(), g)).collect();
        assert_eq!(got, vec![("1082".into(), 1, 350.0), ("1052x2".into(), 2, 800.0), ("1026".into(), 1, 850.0), ("3802".to_string(), 1, 1200.0)]);
    }

    #[test]
    fn live_first_back_until_something_is_bought() {
        let (mut b, n) = branched();
        b.loadout.insert((103, Role::Middle), vec![crate::bundle::LoadoutRow {
            kind: "start".into(), option: "1056+2003x2".into(), games: 900, pick_rate: 0.9, win_rate: 0.5, wpa: 0.0, wpa_se: 0.01,
        }]);
        let path = |held: &[i32]| build_path(&b, &n, 103, Role::Middle, &[], &held.iter().copied().collect(), true).unwrap();
        let current = |p: &BuildPath| p.steps.iter().filter(|s| s.status == "current").map(|s| s.kind.clone()).collect::<Vec<_>>();
        assert_eq!(current(&path(&[1056, 2003])), vec!["back"]);
        let p = path(&[1056, 1052]);
        assert_eq!(current(&p), vec!["item1"]);
        assert!(p.steps.iter().all(|s| s.kind != "back"));
        // First item bought: its own follow-ups, nothing left to choose.
        let p = path(&[1056, 6655]);
        assert!(p.branches.is_empty());
        assert_eq!(ids(&p.steps.iter().find(|s| s.kind == "item2").unwrap().options), vec![3089, 4645]);
    }

    #[test]
    fn parses_starters() {
        assert_eq!(parse_start("1056+2003x2"), vec![1056, 2003, 2003]);
        assert_eq!(parse_start("1055"), vec![1055]);
    }
}
