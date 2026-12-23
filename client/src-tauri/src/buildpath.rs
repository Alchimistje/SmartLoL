//! Branching build path (Coachless-style): starter → 1st item → boots → 2nd item
//! → 3rd item → late game, each step a ranked "pick one" set by WPA (re-scored
//! for the enemy comp when the bundle has context rows). In game the path is
//! tracked against my inventory: finished steps show what I bought, the current
//! step shows the best options and which components I already hold.

use std::collections::HashSet;

use serde::Serialize;

use crate::bundle::{Bundle, Role};
use crate::ddragon::Names;

/// Options per step, and late-game items.
const STEP_OPTIONS: usize = 4;
const LATE_OPTIONS: usize = 10;
/// Hide options bought in fewer games than this, or under 2% of the slot's most-bought option.
const MIN_GAMES: u32 = 30;
const MIN_SHARE: f64 = 0.02;
/// Win chance before buying this far above the slot's average = bought mostly when ahead ("win more").
const WIN_MORE_P: f64 = 0.05;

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
    /// start | item1 | boots | item2 | item3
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

/// Build path for `champ` in `role`. `held` = my inventory (empty before the game).
pub fn build_path(
    b: &Bundle,
    names: &Names,
    champ: i32,
    role: Role,
    enemies: &[i32],
    held: &HashSet<i32>,
    live: bool,
) -> Option<BuildPath> {
    b.item_wpa.get(&(champ, role))?;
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
    };
    // All candidates for a slot (owned included), best first, noise filtered.
    let ranked = |slot: u32| -> Vec<BuildOption> {
        let r = crate::comp::rank_slot(b, champ, role, slot, &HashSet::new(), &flags);
        let top = r.iter().map(|x| x.games).max().unwrap_or(0) as f64;
        let usual = usual_p(r.iter().map(|x| x.row));
        let states = b.item_wpa_state.get(&(champ, role));
        r.into_iter()
            .filter(|x| x.games >= MIN_GAMES && x.games as f64 >= top * MIN_SHARE)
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

    let mut steps: Vec<BuildStep> = Vec::new();

    // Starter: pre-game loadout rows (kind "start"), pick one.
    if let Some(lrows) = b.loadout.get(&(champ, role)) {
        let mut starts: Vec<_> = lrows.iter().filter(|r| r.kind == "start" && r.games >= MIN_GAMES).collect();
        starts.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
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

    // Legendaries I hold, assigned to item1..item3 in order; boots separately.
    let held_boots = owned.iter().any(|i| b.boot_ids.contains(i));
    let mut held_legendaries: Vec<i32> = held
        .iter()
        .copied()
        .filter(|i| b.legendary_ids.contains(i) && !names.derives_from(*i, &b.boot_ids))
        .collect();
    held_legendaries.sort();
    let mut used: HashSet<i32> = HashSet::new();
    let slot_step = |kind: &str, slot: u32, used: &mut HashSet<i32>| -> BuildStep {
        let mut options = ranked(slot);
        let done = if slot == 0 {
            held_boots
        } else {
            // best-ranked held item in this slot's list, else any held legendary left
            let pick = options
                .iter()
                .map(|o| o.item_id)
                .find(|id| held_legendaries.contains(id) && !used.contains(id))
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

    // Current = first unfinished step; show its top option's recipe.
    if let Some(cur) = path.iter_mut().find(|s| s.status == "next") {
        cur.status = "current".into();
        if let Some(top) = cur.options.first() {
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
    let on_path: HashSet<i32> = steps.iter().filter(|s| s.kind != "start").flat_map(|s| s.options.iter().map(|o| o.item_id)).collect();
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

    #[test]
    fn parses_starters() {
        assert_eq!(parse_start("1056+2003x2"), vec![1056, 2003, 2003]);
        assert_eq!(parse_start("1055"), vec![1055]);
    }
}
