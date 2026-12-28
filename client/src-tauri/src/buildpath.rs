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
/// An item only a branch buys (too rare for the general list) needs this share of its purchases.
const MIN_BRANCH_SHARE: f64 = 0.03;
/// A start set needs this share of the champion's games: the rare ones only differ by chance.
const MIN_START_SHARE: f64 = 0.05;
/// Late items cover three slots at once, so each has a smaller share.
const MIN_LATE_SHARE: f64 = 0.02;
/// A branch with fewer options than this for a step shows the general ranking instead.
const MIN_BRANCH_OPTIONS: usize = 2;
/// Parts for another option than the best one count as "building that" from this much more gold,
/// and this share of its price.
const STARTED_GOLD: f64 = 300.0;
const STARTED_SHARE: f64 = 0.35;
/// Cheapest item that counts as a first-back purchase (a Glowing Mote or Dagger).
const MIN_GEAR_GOLD: f64 = 200.0;

/// Tear of the Goddess. It charges over the game, so it is bought long before the item it goes into:
/// 92% of players with a Tear item 2nd had it before their 1st item, half of them by 3:35 (83% with
/// one 3rd; 124k games, 2026-12-28).
const TEAR: i32 = 3070;
/// Boots go before the 1st item, or after the 2nd, when most players of the build do that.
const BOOTS_SHARE: f64 = 0.5;
/// A champion that hardly ever buys boots (Yuumi) gets no boots step.
const NO_BOOTS_SHARE: f64 = 0.8;

/// One `build_path` row: what players bought (or which keystone they took) given their first item.
#[derive(Debug, Clone, PartialEq)]
pub struct PathRow {
    /// back | boots | item2 | item3 | late | keystone, and what players do when: early2 | early3
    /// (option `part>item`) | boots_at (option before1 | before2 | never)
    pub kind: String,
    /// An item id, a keystone id, or for `back` a purchase like `1036x2+1001`.
    pub option: String,
    pub games: u32,
    pub share: f64,
    pub wpa: f64,
    pub wpa_se: f64,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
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
    /// Kai'Sa: abilities this purchase would evolve.
    pub evolves: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub item_id: i32,
    pub gold: f64,
    pub owned: bool,
    pub evolves: Vec<String>,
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
    /// Current step only: recipe of the marked option, with what I already hold.
    pub components: Vec<Component>,
    /// Gold still needed for the marked option after owned components.
    pub gold_left: f64,
    /// Current step: the marked option (the best one, or the one my parts go into). First back: the
    /// part to buy early. Later step: the option my Tear goes into. 0 = none.
    pub target: i32,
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
    /// One per offered 1st item, best first (`steps` and `late` above are the one marked). Empty
    /// once the 1st item is bought, or without the data.
    pub branches: Vec<Branch>,
    /// The part to buy ahead of its item, until I hold it.
    pub early: Option<Early>,
    /// Parts players buy early clearly more against my lane opponent (see `vs`).
    pub vs_parts: Vec<crate::vs::VsPart>,
    /// Kai'Sa in game: progress per ability, else empty.
    pub evolve: Vec<crate::evolve::Evolve>,
}

/// A part to buy long before the item it goes into.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Early {
    pub item_id: i32,
    pub item_name: String,
    pub gold: f64,
    /// The item of this build it is for.
    pub for_item: i32,
    pub for_name: String,
    /// Share (0-1) of the item's buyers who had it before the item before; None for the Tear.
    pub share: Option<f64>,
}

/// The build when going for `item_id` first.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub item_id: i32,
    pub steps: Vec<BuildStep>,
    pub late: Vec<BuildOption>,
    pub early: Option<Early>,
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

/// Gold of the parts in `bag` that go into `item`, taking them out. Parts of parts count too.
pub(crate) fn parts_toward(names: &Names, item: i32, bag: &mut Vec<i32>) -> f64 {
    let mut gold = 0.0;
    for &c in names.item_from.get(&item).into_iter().flatten() {
        gold += match bag.iter().position(|h| *h == c) {
            Some(p) => names.gold(bag.swap_remove(p)),
            None => parts_toward(names, c, bag),
        };
    }
    gold
}

/// The part to buy long before `item` when that is my `slot`th item, and the share of players who do.
/// The Tear always; other parts when at least half of this champion's players buy them ahead.
fn ahead(names: &Names, any: &[PathRow], item: i32, slot: u32) -> Option<(i32, Option<f64>)> {
    if names.item_from.get(&item).is_some_and(|f| f.contains(&TEAR)) {
        return Some((TEAR, None));
    }
    let kind = format!("early{slot}");
    any.iter().filter(|r| r.kind == kind).find_map(|r| {
        let (part, of) = r.option.split_once('>')?;
        (of.parse() == Ok(item)).then_some((part.parse().ok()?, Some(r.share)))
    })
}

fn slot_of(kind: &str) -> u32 {
    kind.strip_prefix("item").and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// The first such part I don't hold, for the items this build is heading for (the best of each open step).
fn early_part(names: &Names, any: &[PathRow], path: &[BuildStep], first: Option<i32>, free: impl Fn(i32) -> bool) -> Option<Early> {
    path.iter()
        .filter(|s| s.status != "done" && s.kind != "boots")
        .filter_map(|s| {
            let item = match first {
                Some(f) if s.kind == "item1" => f,
                _ => s.options.first()?.item_id,
            };
            let (part, share) = ahead(names, any, item, slot_of(&s.kind)).filter(|(p, _)| free(*p))?;
            Some(Early {
                item_id: part,
                item_name: names.item(part),
                gold: names.gold(part),
                for_item: item,
                for_name: names.item(item),
                share,
            })
        })
        .next()
}

/// Puts the early part among the first backs: the most played purchase with it, and the most
/// played bigger one. The list itself follows the 1st item, whatever players bought after it.
fn offer_early<'a>(
    names: &Names,
    step: &mut BuildStep,
    early: &Early,
    rows: impl Iterator<Item = &'a PathRow>,
    opt: &dyn Fn(i32, f64, f64, u32, bool) -> BuildOption,
) {
    let has = |o: &BuildOption| o.item_id == early.item_id || o.extra_ids.contains(&early.item_id);
    for o in step.options.iter_mut() {
        if let Some(p) = o.extra_ids.iter().position(|i| *i == early.item_id) {
            o.extra_ids[p] = std::mem::replace(&mut o.item_id, early.item_id);
        }
    }
    let mut found: Vec<BuildOption> = Vec::new();
    for r in rows.filter(|r| r.kind == "back" && r.games >= MIN_GAMES) {
        let mut ids = parse_start(&r.option);
        // the part itself first: that is what the option is about
        let Some(p) = ids.iter().position(|i| *i == early.item_id) else { continue };
        ids.swap(0, p);
        let o = BuildOption {
            gold: ids.iter().map(|i| names.gold(*i)).sum(),
            extra_ids: ids[1..].to_vec(),
            item_name: ids.iter().map(|i| names.item(*i)).collect::<Vec<_>>().join(" + "),
            owned: false,
            ..opt(ids[0], r.wpa, r.wpa_se, r.games, false)
        };
        // the branch's rows come first: the general ones only fill in what it lacks
        if !found.iter().any(|f| f.gold == o.gold && f.item_name == o.item_name) {
            found.push(o);
        }
    }
    let big = |o: &BuildOption| o.gold >= BACK_BUDGETS[0];
    for size in [false, true] {
        if step.options.iter().any(|o| has(o) && big(o) == size) {
            continue;
        }
        let best = found.iter().filter(|o| big(o) == size).max_by_key(|o| o.games).cloned();
        // A Tear alone always belongs there, even when too few games show it.
        let plain = || BuildOption { owned: false, ..opt(early.item_id, 0.0, 0.0, 0, false) };
        let Some(add) = best.or_else(|| (!size && early.item_id == TEAR).then(plain)) else { continue };
        if step.options.len() >= STEP_OPTIONS {
            // makes room for it: the weakest option of the same size, else the weakest one
            let weakest = |same: bool| {
                (0..step.options.len())
                    .filter(|i| !has(&step.options[*i]) && (!same || big(&step.options[*i]) == size))
                    .min_by(|a, b| step.options[*a].wpa.total_cmp(&step.options[*b].wpa))
            };
            let Some(i) = weakest(true).or_else(|| weakest(false)) else { continue };
            step.options.remove(i);
        }
        step.options.push(add);
    }
    step.options.sort_by(|a, b| a.gold.total_cmp(&b.gold).then(a.item_id.cmp(&b.item_id)));
    if step.options.iter().any(has) {
        step.target = early.item_id;
    }
}

/// The option to mark, and the gold of its parts I hold: the first one, unless what I hold
/// clearly goes into another.
fn started(names: &Names, options: &[BuildOption], bag: &[i32]) -> Option<(i32, f64)> {
    let have = |o: &BuildOption| parts_toward(names, o.item_id, &mut bag.to_vec());
    let top = options.first()?;
    let base = have(top);
    let other = options[1..]
        .iter()
        .map(|o| (o, have(o)))
        .filter(|(o, g)| *g >= base + STARTED_GOLD && *g >= STARTED_SHARE * o.gold)
        .fold(None, |best: Option<(&BuildOption, f64)>, x| if best.is_some_and(|b| b.1 >= x.1) { best } else { Some(x) });
    Some(other.map_or((top.item_id, base), |(o, g)| (o.item_id, g)))
}

/// `build_path` in game. `bag` = every item I hold, copies included.
pub fn live_path(b: &Bundle, names: &Names, champ: i32, role: Role, enemies: &[i32], bag: &[i32]) -> Option<BuildPath> {
    path_for(b, names, champ, role, enemies, bag, true)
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
    path_for(b, names, champ, role, enemies, &held.iter().copied().collect::<Vec<_>>(), live)
}

fn path_for(b: &Bundle, names: &Names, champ: i32, role: Role, enemies: &[i32], held: &[i32], live: bool) -> Option<BuildPath> {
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
            Some(Branch { item_id: i, steps: p.steps, late: p.late, early: p.early, keystones })
        })
        .collect();
    // Without a click: the item my parts go into, else the best one.
    let going = item1.target;
    let top = branches.iter().find(|x| x.item_id == going).or(branches.first())?.clone();
    Some(BuildPath { steps: top.steps, late: top.late, early: top.early, branches, ..general })
}

/// One build; `first` = the 1st item it is for (None = whatever it is).
#[allow(clippy::too_many_arguments)]
fn plan(
    b: &Bundle,
    names: &Names,
    champ: i32,
    role: Role,
    enemies: &[i32],
    bag: &[i32],
    live: bool,
    first: Option<i32>,
) -> Option<BuildPath> {
    b.item_wpa.get(&(champ, role))?;
    let any: &[PathRow] = b.build_path.get(&(champ, role, 0)).map_or(&[], |v| v);
    let branch: &[PathRow] = first.and_then(|f| b.build_path.get(&(champ, role, f))).map_or(&[], |v| v);
    let flags = crate::comp::enemy_flags(b, enemies);
    let held: &HashSet<i32> = &bag.iter().copied().collect();
    let owned = names.with_components(held);
    // The game won't sell it next to what I hold, nor (after the 1st item) next to the item this
    // build starts with.
    let blocked = |id: i32, slot: u32| {
        crate::exclusive::clashes(&b.item_groups, names, id, held)
            || slot > 1 && crate::exclusive::clashes(&b.item_groups, names, id, first.as_ref())
    };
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
        evolves: vec![],
    };
    // All candidates for a slot (owned included), best first, noise filtered.
    let ranked = |slot: u32| -> Vec<BuildOption> {
        let r = crate::comp::rank_slot(b, champ, role, slot, &HashSet::new(), &flags);
        let usual = usual_p(r.iter().map(|x| x.row));
        let states = b.item_wpa_state.get(&(champ, role));
        r.into_iter()
            .filter(|x| x.row.games >= MIN_GAMES && !blocked(x.row.item_id, slot))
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
        for r in branch.iter().filter(|r| r.kind == kind && r.games >= MIN_GAMES && r.share >= MIN_BRANCH_SHARE) {
            let Ok(id) = r.option.parse::<i32>() else { continue };
            if Some(id) != first && !blocked(id, slot) && !out.iter().any(|o| o.item_id == id) {
                out.push(opt(id, r.wpa, r.wpa_se, r.games, false));
            }
        }
        if out.len() < MIN_BRANCH_OPTIONS.min(all.len()) {
            return all;
        }
        out.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
        out
    };

    let mut steps: Vec<BuildStep> = Vec::new();
    let mut start_ids: HashSet<i32> = HashSet::new();

    // Bought my starting item (or anything since). Without prices nobody can tell: assume so.
    let started_game = held.iter().any(|i| names.gold(*i) >= MIN_GEAR_GOLD) || names.item_gold.is_empty();
    let mut start_now = false;

    // Starter: pre-game loadout rows (kind "start"), pick one.
    if let Some(lrows) = b.loadout.get(&(champ, role)) {
        let mut starts: Vec<_> = lrows.iter().filter(|r| r.kind == "start" && r.games >= MIN_GAMES).collect();
        if starts.iter().any(|r| r.pick_rate >= MIN_START_SHARE) {
            starts.retain(|r| r.pick_rate >= MIN_START_SHARE);
        }
        starts.sort_by(|a, b| b.wpa.total_cmp(&a.wpa).then(b.games.cmp(&a.games)));
        start_ids = lrows.iter().filter(|r| r.kind == "start").flat_map(|r| parse_start(&r.option)).collect();
        let mut options: Vec<BuildOption> = starts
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
            start_now = live && !started_game;
            options.sort_by_key(|o| !o.owned); // what I bought first
            steps.push(BuildStep {
                kind: "start".into(),
                status: if live && !start_now { "done" } else { "current" }.into(),
                options,
                components: vec![],
                gold_left: 0.0,
                target: 0,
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
            back_now = live && !start_now;
            steps.push(BuildStep {
                kind: "back".into(),
                status: if back_now { "current" } else { "next" }.into(),
                options,
                components: vec![],
                gold_left: 0.0,
                target: 0,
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
        // A Tear (or such a part) I hold has one use: the item it goes into.
        let mine = |o: &BuildOption| ahead(names, any, o.item_id, slot).is_some_and(|(p, _)| held.contains(&p));
        let mut target = 0;
        if slot >= 2 && !done {
            if let Some(p) = options.iter().position(mine) {
                target = options[p].item_id;
                if p >= STEP_OPTIONS {
                    let o = options.remove(p);
                    options.insert(STEP_OPTIONS - 1, o);
                }
            }
        }
        options.truncate(STEP_OPTIONS);
        BuildStep {
            kind: kind.into(),
            status: if done { "done" } else { "next" }.into(),
            options,
            components: vec![],
            gold_left: 0.0,
            target,
        }
    };
    let mut path = vec![
        slot_step("item1", 1, &mut used),
        slot_step("boots", 0, &mut used),
        slot_step("item2", 2, &mut used),
        slot_step("item3", 3, &mut used),
    ];
    // Boots come when most players of this build get them.
    let boots_at = |option: &str| {
        let of = |rows: &[PathRow]| rows.iter().find(|r| r.kind == "boots_at" && r.option == option).map(|r| r.share);
        of(branch).or_else(|| of(any))
    };
    if boots_at("before1").is_some_and(|s| s >= BOOTS_SHARE) {
        path.swap(0, 1);
    } else if boots_at("before2").is_some_and(|s| s < BOOTS_SHARE) {
        path.swap(1, 2);
        if !held_boots && boots_at("never").is_some_and(|s| s >= NO_BOOTS_SHARE) {
            path.retain(|s| s.kind != "boots");
        }
    }
    path.retain(|s| !s.options.is_empty());
    // One Tear, one item.
    let mut taken: Vec<i32> = Vec::new();
    for s in path.iter_mut().filter(|s| s.target != 0) {
        let part = ahead(names, any, s.target, slot_of(&s.kind)).map_or(0, |a| a.0);
        if taken.contains(&part) {
            s.target = 0;
        }
        taken.push(part);
    }
    let early = early_part(names, any, &path, first, |p| !owned.contains(&p) && !blocked(p, 1));
    if let (Some(e), Some(s)) = (&early, steps.iter_mut().find(|s| s.kind == "back")) {
        offer_early(names, s, e, branch.iter().chain(any), &opt);
    }

    // Current = first unfinished step, or the item after the boots when I'm already building that
    // one. Show the recipe of the marked option (or the chosen 1st item).
    let mark = |s: &BuildStep| {
        let chosen = first.filter(|f| s.kind == "item1" && s.options.iter().any(|o| o.item_id == *f));
        chosen.or(Some(s.target).filter(|t| *t != 0)).map(|f| (f, parts_toward(names, f, &mut bag.to_vec()))).or_else(|| started(names, &s.options, bag))
    };
    // With boots first the 1st item isn't current yet, but what my parts go into decides the branch.
    if live {
        let going = path.iter().position(|s| s.kind == "item1" && s.status != "done").and_then(|i| Some((i, mark(&path[i])?.0)));
        if let Some((i, id)) = going {
            path[i].target = id;
        }
    }
    let mut open = path.iter().enumerate().filter(|(_, s)| s.status == "next" && !back_now && !start_now);
    let now = open.next().map(|(i, s)| match open.next() {
        Some((j, after)) if s.kind == "boots" => {
            let boots = mark(s).map_or(0.0, |m| m.1);
            let ahead = mark(after).is_some_and(|(id, g)| {
                let price = after.options.iter().find(|o| o.item_id == id).map_or(0.0, |o| o.gold);
                g >= boots + STARTED_GOLD && g >= STARTED_SHARE * price
            });
            if ahead { j } else { i }
        }
        _ => i,
    });
    if let Some((cur, (target, parts))) = now.and_then(|i| {
        let m = mark(&path[i])?;
        Some((&mut path[i], m))
    }) {
        cur.status = "current".into();
        cur.target = target;
        if let Some(top) = cur.options.iter().find(|o| o.item_id == target) {
            let from = names.item_from.get(&top.item_id).cloned().unwrap_or_default();
            let mut pool = bag.to_vec(); // each held component counts once
            cur.components = from
                .iter()
                .map(|&c| {
                    let have = pool.iter().position(|h| *h == c);
                    if let Some(p) = have {
                        pool.remove(p);
                    }
                    Component { item_id: c, gold: names.gold(c), owned: have.is_some(), evolves: vec![] }
                })
                .collect();
            cur.gold_left = (top.gold - parts).max(0.0);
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
    let new = |id: i32, late: &[BuildOption]| !owned.contains(&id) && !on_path.contains(&id) && !late.iter().any(|l| l.item_id == id);
    let mut late: Vec<BuildOption> = Vec::new();
    let mut comp_adds: Vec<f64> = Vec::new(); // what this enemy comp adds to each
    for slot in 4..=6 {
        for o in ranked(slot) {
            if new(o.item_id, &late) {
                let base = b.item_wpa[&(champ, role)].iter().find(|r| r.item_id == o.item_id && r.slot == slot).map(|r| r.wpa * 100.0);
                comp_adds.push(if o.vs_comp { base.map_or(0.0, |w| o.wpa - w) } else { 0.0 });
                late.push(o);
            }
        }
    }
    // What players of this 1st item finish with: an attack damage build gets no ability power list.
    let mut own: Vec<BuildOption> = Vec::new();
    for r in branch.iter().filter(|r| r.kind == "late" && r.games >= MIN_GAMES && r.share >= MIN_LATE_SHARE) {
        let Ok(id) = r.option.parse::<i32>() else { continue };
        if new(id, &own) && !blocked(id, 4) {
            let (o, comp) = match late.iter().position(|o| o.item_id == id) {
                Some(p) => (late[p].clone(), comp_adds[p]),
                None => (opt(id, 0.0, 0.0, 0, false), 0.0),
            };
            own.push(BuildOption { wpa: r.wpa * 100.0 + comp, wpa_se: r.wpa_se * 100.0, games: r.games, ..o });
        }
    }
    if own.len() >= MIN_BRANCH_OPTIONS {
        late = own;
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
        early,
        vs_parts: vec![],
        evolve: vec![],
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
    fn items_that_exclude_each_other_are_not_offered() {
        let mut b = bundle();
        b.item_groups = vec![[6655, 3089].into(), [4645, 3135].into()];
        let ids_of = |p: &BuildPath, k: &str| ids(&p.steps.iter().find(|s| s.kind == k).unwrap().options);
        let p = live_path(&b, &names(), 103, Role::Middle, &[], &[6655]).unwrap();
        assert_eq!(ids_of(&p, "item2"), vec![4645], "3089 can't be bought next to 6655");
        let p = live_path(&b, &names(), 103, Role::Middle, &[], &[6655, 4645]).unwrap();
        assert!(p.late.iter().all(|o| o.item_id != 3135 && o.item_id != 3089));
        assert_eq!(ids_of(&p, "item1")[0], 6655, "what I hold itself stays");
    }

    #[test]
    fn parts_i_hold_decide_what_is_marked() {
        let mut n = names();
        n.item_from.extend([(3089, vec![1058, 1058]), (3916, vec![1052]), (3157, vec![2420])]);
        n.item_gold.extend([(3089, 3500.0), (1058, 1200.0), (1052, 400.0), (6655, 2900.0), (3158, 900.0), (3020, 1100.0)]);
        let path = |bag: &[i32]| live_path(&bundle(), &n, 103, Role::Middle, &[], bag).unwrap();
        let cur = |p: &BuildPath| p.steps.iter().find(|s| s.status == "current").unwrap().clone();
        // Best 2nd item, nothing in the bag for another.
        let c = cur(&path(&[6655, 3158]));
        assert_eq!((c.kind.as_str(), c.target, c.gold_left), ("item2", 4645, 2900.0));
        // Two big rods go into 3089: that one, and both count.
        let c = cur(&path(&[6655, 3158, 1058, 1058]));
        assert_eq!((c.target, c.gold_left), (3089, 1100.0));
        assert!(c.components.iter().all(|x| x.owned));
        // A part of a part counts for the gold.
        assert_eq!(cur(&path(&[6655, 3158, 1052])).gold_left, 2500.0);
        // No boots yet: boots first, unless the next item is well underway.
        assert_eq!(cur(&path(&[6655])).kind, "boots");
        assert_eq!(cur(&path(&[6655, 1058, 1058])).kind, "item2");
    }

    #[test]
    fn parts_used_up_in_a_finished_item_are_gone() {
        let mut n = names();
        n.item_from.insert(6655, vec![3916]); // shares a part with 4645
        let p = live_path(&bundle(), &n, 103, Role::Middle, &[], &[6655, 3020]).unwrap();
        let cur = p.steps.iter().find(|s| s.status == "current").unwrap();
        assert_eq!((cur.target, cur.gold_left), (4645, 2900.0));
        assert!(cur.components.iter().all(|c| !c.owned));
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
    fn late_items_follow_the_first_item() {
        let (mut b, n) = branched();
        let rows = b.build_path.get_mut(&(103, Role::Middle, 6655)).unwrap();
        rows.extend([row("late", "3157", 80, 0.4, 0.01), row("late", "7777", 60, 0.3, 0.02), row("late", "3135", 40, 0.01, 0.09)]);
        let late = |b: &Bundle, bag: &[i32]| ids(&live_path(b, &n, 103, Role::Middle, &[], bag).unwrap().late);
        // 3157 is already offered as 3rd item, 3135 is too rare in this build: too few left, so the general list.
        assert_eq!(late(&b, &[6655]), vec![3135]);
        b.build_path.get_mut(&(103, Role::Middle, 6655)).unwrap().push(row("late", "8888", 50, 0.2, 0.03));
        assert_eq!(late(&b, &[6655]), vec![8888, 7777]);
        assert_eq!(late(&b, &[6655, 8888]), vec![3135], "bought: one left, back to the general list");
        assert_eq!(late(&b, &[4645]), vec![3135], "another first item has no late list of its own");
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
        // Before the first purchase the starting item is what to buy, a potion or ward aside.
        assert_eq!(current(&path(&[])), vec!["start"]);
        assert_eq!(current(&path(&[3340, 2003])), vec!["start"]);
        assert_eq!(current(&path(&[1056, 2003])), vec!["back"]);
        assert!(path(&[1056, 2003]).steps[0].options[0].owned);
        let p = path(&[1056, 1052]);
        assert_eq!(current(&p), vec!["item1"]);
        assert!(p.steps.iter().all(|s| s.kind != "back"));
        // First item bought: its own follow-ups, nothing left to choose.
        let p = path(&[1056, 6655]);
        assert!(p.branches.is_empty());
        assert_eq!(ids(&p.steps.iter().find(|s| s.kind == "item2").unwrap().options), vec![3089, 4645]);
    }

    #[test]
    fn the_tear_comes_early_for_a_tear_item() {
        let (mut b, mut n) = branched();
        b.loadout.insert((103, Role::Middle), vec![crate::bundle::LoadoutRow {
            kind: "start".into(), option: "1056+2003x2".into(), games: 900, pick_rate: 0.9, win_rate: 0.5, wpa: 0.0, wpa_se: 0.01,
        }]);
        // 3003 is made from a Tear and the best 2nd item after 6655.
        n.item_from.insert(3003, vec![3070, 1026]);
        n.item_gold.extend([(3070, 400.0), (3003, 2900.0)]);
        b.item_wpa.get_mut(&(103, Role::Middle)).unwrap().push(w(3003, 2, 0.05, 400));
        let rows = b.build_path.get_mut(&(103, Role::Middle, 6655)).unwrap();
        rows.push(row("item2", "3003", 100, 0.4, 0.05));
        rows.extend([row("back", "1026", 200, 0.4, 0.01), row("back", "3070", 90, 0.05, -0.01), row("back", "1052+3070", 60, 0.04, 0.0)]);
        let path = |bag: &[i32]| {
            let p = live_path(&b, &n, 103, Role::Middle, &[], bag).unwrap();
            match p.branches.iter().find(|x| x.item_id == 6655) {
                Some(x) => (x.steps.clone(), x.early.clone()),
                None => (p.steps, p.early),
            }
        };
        let step = |s: &[BuildStep], k: &str| s.iter().find(|x| x.kind == k).cloned();
        let (s, early) = path(&[1056]);
        let e = early.unwrap();
        assert_eq!((e.item_id, e.for_item, e.gold), (3070, 3003, 400.0));
        let back = step(&s, "back").unwrap();
        assert_eq!(back.target, 3070);
        assert_eq!(back.options.iter().map(|o| (o.item_id, o.extra_ids.clone(), o.gold)).collect::<Vec<_>>(),
            vec![(3070, vec![], 400.0), (3070, vec![1052], 800.0), (1026, vec![], 850.0)]);
        // Went back without it: the reminder stays, also after the 1st item.
        assert!(path(&[1056, 1026]).1.is_some());
        assert!(path(&[1056, 6655]).1.is_some());
        // Bought: no reminder, and its item is the one to build next, whatever ranks first.
        b.build_path.get_mut(&(103, Role::Middle, 6655)).unwrap().iter_mut().filter(|r| r.option == "3003").for_each(|r| r.wpa = 0.0);
        let p = live_path(&b, &n, 103, Role::Middle, &[], &[1056, 6655, 3020, 3070]).unwrap();
        assert!(p.early.is_none());
        let next = step(&p.steps, "item2").unwrap();
        assert_ne!(next.options[0].item_id, 3003);
        assert_eq!((next.status.as_str(), next.target, next.gold_left), ("current", 3003, 2500.0));
        // Another build has no use for one.
        let p = build_path(&b, &n, 103, Role::Middle, &[], &HashSet::new(), false).unwrap();
        let other = p.branches.iter().find(|x| x.item_id == 4645).unwrap();
        assert!(other.early.is_none() || other.early.as_ref().unwrap().for_item == 3003);
    }

    #[test]
    fn boots_and_parts_come_when_players_buy_them() {
        let (mut b, mut n) = branched();
        n.item_from.insert(3089, vec![1058, 1026]);
        n.item_gold.extend([(1058, 1250.0), (3089, 3600.0)]);
        let kinds = |b: &Bundle, bag: &[i32]| {
            let p = live_path(b, &n, 103, Role::Middle, &[], bag).unwrap();
            let x = p.branches.iter().find(|x| x.item_id == 6655).unwrap().clone();
            (x.steps.iter().map(|s| (s.kind.clone(), s.status.clone())).filter(|(k, _)| k != "back").collect::<Vec<_>>(), x.early, p)
        };
        let order = |k: &[(String, String)]| k.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(" ");
        assert_eq!(order(&kinds(&b, &[1056]).0), "item1 boots item2 item3");
        let set = |b: &mut Bundle, first: i32, option: &str, share: f64| {
            b.build_path.entry((103, Role::Middle, first)).or_default().push(row("boots_at", option, 500, share, 0.0));
        };
        // Most players of the 1st item 6655 get boots first; over all items they don't.
        set(&mut b, 0, "before1", 0.2);
        set(&mut b, 6655, "before1", 0.7);
        let (k, _, p) = kinds(&b, &[1056]);
        assert_eq!(order(&k), "boots item1 item2 item3");
        assert_eq!(p.branches.iter().find(|x| x.item_id == 4645).unwrap().steps.iter().filter(|s| s.kind != "back").next().unwrap().kind, "item1");
        // Boots bought: the 1st item is next.
        let (k, _, _) = kinds(&b, &[1056, 3020]);
        assert_eq!(k[1], ("item1".to_string(), "current".to_string()));
        // After the 2nd item, and for some never.
        let mut late = branched().0;
        set(&mut late, 0, "before2", 0.3);
        assert_eq!(order(&kinds(&late, &[1056]).0), "item1 item2 boots item3");
        set(&mut late, 0, "never", 0.95);
        assert_eq!(order(&kinds(&late, &[1056]).0), "item1 item2 item3");
        // A part this champion's players buy ahead, only for that item in that slot.
        assert!(kinds(&b, &[1056]).1.is_none());
        b.build_path.get_mut(&(103, Role::Middle, 0)).unwrap().push(row("early3", "1058>3089", 200, 0.7, 0.0));
        assert!(kinds(&b, &[1056]).1.is_none());
        b.build_path.get_mut(&(103, Role::Middle, 0)).unwrap().push(row("early2", "1058>3089", 200, 0.6, 0.0));
        let e = kinds(&b, &[1056]).1.unwrap();
        assert_eq!((e.item_id, e.for_item, e.share), (1058, 3089, Some(0.6)));
        assert!(kinds(&b, &[1056, 1058]).1.is_none());
    }

    #[test]
    fn a_rare_start_is_not_offered() {
        let (mut b, n) = branched();
        let start = |option: &str, games, pick_rate, wpa| crate::bundle::LoadoutRow {
            kind: "start".into(), option: option.into(), games, pick_rate, win_rate: 0.5, wpa, wpa_se: 0.01,
        };
        b.loadout.insert((103, Role::Middle), vec![start("1056+2055", 120, 0.01, 0.049), start("1056+2003x2", 9000, 0.9, 0.003), start("1082+2003", 800, 0.08, 0.004)]);
        let p = build_path(&b, &n, 103, Role::Middle, &[], &HashSet::new(), true).unwrap();
        assert_eq!(p.steps[0].options.iter().map(|o| (o.item_id, o.extra_ids.len())).collect::<Vec<_>>(), vec![(1082, 1), (1056, 2)]);
    }

    #[test]
    fn parses_starters() {
        assert_eq!(parse_start("1056+2003x2"), vec![1056, 2003, 2003]);
        assert_eq!(parse_start("1055"), vec![1055]);
    }
}
