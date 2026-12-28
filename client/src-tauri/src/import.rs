//! User-clicked import of the suggested loadout into the League client:
//! a "SmartLoL" rune page, summoner spells and a "SmartLoL" item set.
//!
//! Riot policy: importing pages/sets the player asked for is allowed (it is
//! what the client's own recommended pages do). It runs on a click, or when the
//! player locks a champion with "import on lock-in" turned on. Nothing is locked
//! in, and only pages/sets we created are replaced, except a rune page when every
//! slot is used: then the least recently changed one goes.

use reqwest::Method;
use serde::Serialize;
use serde_json::{json, Value};

use crate::lcu::client::{LcuClient, LcuError};
use crate::buildpath::{Branch, BuildOption};
use crate::stats::Loadout;

/// Prefix of the rune page and item set names we own.
pub const PREFIX: &str = "SmartLoL";
const FLASH: i64 = 4;
const SUMMONERS_RIFT: i64 = 11;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunePage {
    pub primary_style: i64,
    pub sub_style: i64,
    /// keystone, 3 primary, 2 secondary, 3 shards (offense, flex, defense).
    pub perks: Vec<i64>,
}

/// Parse the bundle's `runes` option: `8000:8010,9111,9104,8299|8400:8444,8453|5008,5008,5002`.
pub fn parse_runes(option: &str) -> Option<RunePage> {
    let mut parts = option.split('|');
    let (ps, prim) = parts.next()?.split_once(':')?;
    let (ss, sub) = parts.next()?.split_once(':')?;
    let shards = parts.next()?;
    let ids = |s: &str| s.split(',').map(|x| x.trim().parse::<i64>().ok()).collect::<Option<Vec<_>>>();
    let (prim, sub, shards) = (ids(prim)?, ids(sub)?, ids(shards)?);
    if prim.len() != 4 || sub.len() != 2 || shards.len() != 3 {
        return None;
    }
    Some(RunePage {
        primary_style: ps.parse().ok()?,
        sub_style: ss.parse().ok()?,
        perks: [prim, sub, shards].concat(),
    })
}

/// `4+12` → (spell1, spell2). Flash keeps the key it is on now
/// (`current_flash_slot` 1 = D, 2 = F); default Flash on F.
pub fn order_spells(option: &str, current: (i64, i64)) -> Option<(i64, i64)> {
    let (a, b) = option.split_once('+')?;
    let (a, b): (i64, i64) = (a.parse().ok()?, b.parse().ok()?);
    let other = |x: i64| if a == x { b } else { a };
    Some(if a == FLASH || b == FLASH {
        if current.0 == FLASH { (FLASH, other(FLASH)) } else { (other(FLASH), FLASH) }
    } else if current.0 == b || current.1 == a {
        (b, a) // keep each spell on the key it already has
    } else {
        (a, b)
    })
}

/// `1056+2003x2` → [(1056, 1), (2003, 2)]; `3118>3152` → [(3118, 1), (3152, 1)].
pub fn parse_items(option: &str) -> Vec<(i64, u32)> {
    option
        .split(['+', '>'])
        .filter_map(|p| {
            let (id, n) = p.split_once('x').unwrap_or((p, "1"));
            Some((id.trim().parse().ok()?, n.trim().parse().ok()?))
        })
        .collect()
}

fn option<'a>(l: &'a Loadout, kind: &str) -> Option<&'a str> {
    l.picks.iter().find(|p| p.kind == kind).map(|p| p.option.as_str())
}

fn role_label(r: &str) -> &str {
    match r.to_ascii_lowercase().as_str() {
        "top" => "Top",
        "jungle" => "Jungle",
        "middle" | "mid" => "Mid",
        "bottom" | "bot" => "Bot",
        "utility" | "support" => "Support",
        _ => "",
    }
}

fn title(l: &Loadout) -> String {
    format!("{PREFIX} {} {}", l.champion_name, role_label(&l.role)).trim_end().to_string()
}

/// Shop blocks for a build branch: the start to take, then per step the options, best first.
fn branch_blocks(b: &Branch) -> Vec<(String, Vec<(i64, u32)>)> {
    let step = |k: &str| b.steps.iter().find(|s| s.kind == k).map(|s| s.options.as_slice()).unwrap_or_default();
    let mains = |o: &[BuildOption]| o.iter().map(|o| (i64::from(o.item_id), 1)).collect::<Vec<_>>();
    let whole = |o: &BuildOption| {
        let mut out: Vec<(i64, u32)> = vec![(o.item_id.into(), 1)];
        for x in o.extra_ids.iter().map(|x| i64::from(*x)) {
            match out.iter_mut().find(|(id, _)| *id == x) {
                Some((_, n)) => *n += 1,
                None => out.push((x, 1)),
            }
        }
        out
    };
    let mut out: Vec<(String, Vec<(i64, u32)>)> = Vec::new();
    if let Some(o) = step("start").first() {
        out.push(("Start".into(), whole(o)));
    }
    out.extend(step("back").iter().map(|o| (format!("First back, {:.0} gold", o.gold), whole(o))));
    // In the order of the build: boots can come first, or after the 2nd item.
    for s in &b.steps {
        match s.kind.as_str() {
            "item1" => out.push(("1st item".into(), vec![(b.item_id.into(), 1)])),
            "boots" => out.push(("Boots, best first".into(), mains(&s.options))),
            "item2" => out.push(("2nd item, best first".into(), mains(&s.options))),
            "item3" => out.push(("3rd item, best first".into(), mains(&s.options))),
            _ => {}
        }
    }
    out.push(("Later".into(), mains(&b.late)));
    out.retain(|(_, items)| !items.is_empty());
    out
}

/// The item set JSON (LCU `ItemSet` shape). `None` if the loadout has no items.
/// With a build `branch` it is the build on screen, in buying order; else the loadout's best options.
pub fn item_set(l: &Loadout, branch: Option<&Branch>) -> Option<Value> {
    let block = |name: &str, items: Vec<(i64, u32)>| {
        json!({
            "type": name,
            "items": items.iter().map(|(id, n)| json!({"id": id.to_string(), "count": n})).collect::<Vec<_>>(),
        })
    };
    let mut blocks = Vec::new();
    if let Some(b) = branch {
        blocks = branch_blocks(b).into_iter().map(|(name, items)| block(&name, items)).collect();
    }
    let l = &if blocks.is_empty() { l.clone() } else { Loadout { picks: vec![], ..l.clone() } };
    if let Some(o) = option(l, "start") {
        blocks.push(block("Start", parse_items(o)));
    }
    if let Some(o) = option(l, "boots") {
        blocks.push(block("Boots", parse_items(o)));
    }
    if let Some(o) = option(l, "core_path") {
        blocks.push(block("Core (in order)", parse_items(o)));
    }
    if let Some(o) = option(l, "vs_comp") {
        blocks.push(block("Vs this enemy comp", parse_items(o)));
    }
    let singles: Vec<(i64, u32)> = ["core1", "core2", "core3"]
        .iter()
        .filter_map(|k| option(l, k))
        .flat_map(parse_items)
        .collect();
    if !singles.is_empty() {
        blocks.push(block("Best item per slot", singles));
    }
    if blocks.is_empty() {
        return None;
    }
    Some(json!({
        "title": title(l),
        "type": "custom",
        "map": "SR",
        "mode": "any",
        "priority": false,
        "sortrank": 0,
        "associatedChampions": [l.champion_id],
        "associatedMaps": [SUMMONERS_RIFT],
        "blocks": blocks,
    }))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLine {
    pub part: String,
    pub ok: bool,
    pub message: String,
}

fn line(part: &str, r: Result<String, String>) -> ImportLine {
    match r {
        Ok(m) => ImportLine { part: part.into(), ok: true, message: m },
        Err(m) => ImportLine { part: part.into(), ok: false, message: m },
    }
}

fn err(e: LcuError) -> String {
    e.to_string()
}

/// The page to give up when every slot is used: the least recently changed page the
/// client lets us delete. Returns (id, name).
pub fn page_to_replace(pages: &[Value]) -> Option<(i64, String)> {
    pages
        .iter()
        .filter(|p| p.get("isDeletable").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|p| {
            let id = p.get("id").and_then(Value::as_i64)?;
            let name = p.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let modified = p.get("lastModified").and_then(Value::as_i64).unwrap_or(0);
            Some((modified, id, name))
        })
        .min_by_key(|(m, id, _)| (*m, *id))
        .map(|(_, id, name)| (id, name))
}

fn is_full(e: &LcuError) -> bool {
    matches!(e, LcuError::Status(_, m) if m.to_lowercase().contains("max"))
}

async fn import_runes(lcu: &LcuClient, l: &Loadout) -> Result<String, String> {
    let page = option(l, "runes").and_then(parse_runes).ok_or("no rune page in the bundle for this pick")?;
    let pages: Vec<Value> = lcu.get("/lol-perks/v1/pages").await.map_err(err)?;
    let mut removed: Vec<Value> = Vec::new();
    let r = swap_page(lcu, l, &page, &pages, &mut removed).await;
    if r.is_err() {
        // The client refused the new page: put back what made room for it.
        for p in &removed {
            if let Err(e) = lcu.send(Method::POST, "/lol-perks/v1/pages", Some(&page_copy(p))).await {
                log::warn!("rune page not restored: {e}");
            }
        }
    }
    r
}

/// The part of a stored rune page that makes a new one.
fn page_copy(p: &Value) -> Value {
    let keep = ["name", "primaryStyleId", "subStyleId", "selectedPerkIds", "current"];
    Value::Object(keep.iter().filter_map(|k| Some((k.to_string(), p.get(*k)?.clone()))).collect())
}

/// Delete our earlier page (and the oldest page when no slot is free), then create and select the
/// new one. Deleted pages go into `removed`.
async fn swap_page(
    lcu: &LcuClient,
    l: &Loadout,
    page: &RunePage,
    pages: &[Value],
    removed: &mut Vec<Value>,
) -> Result<String, String> {
    for p in pages {
        let name = p.get("name").and_then(Value::as_str).unwrap_or("");
        let deletable = p.get("isDeletable").and_then(Value::as_bool).unwrap_or(false);
        if name.starts_with(PREFIX) && deletable {
            if let Some(id) = p.get("id").and_then(Value::as_i64) {
                lcu.send(Method::DELETE, &format!("/lol-perks/v1/pages/{id}"), None).await.map_err(err)?;
                removed.push(p.clone());
            }
        }
    }
    let body = json!({
        "name": title(l),
        "primaryStyleId": page.primary_style,
        "subStyleId": page.sub_style,
        "selectedPerkIds": page.perks,
        "current": true,
    });
    let mut replaced = None;
    let created = match lcu.send(Method::POST, "/lol-perks/v1/pages", Some(&body)).await {
        Ok(v) => v,
        Err(e) if is_full(&e) => {
            // No free slot: give up the least recently changed page of the user's.
            let pages: Vec<Value> = lcu.get("/lol-perks/v1/pages").await.map_err(err)?;
            let (id, name) = page_to_replace(&pages).ok_or("all rune page slots are used and none can be deleted")?;
            lcu.send(Method::DELETE, &format!("/lol-perks/v1/pages/{id}"), None).await.map_err(err)?;
            removed.extend(pages.iter().find(|p| p.get("id").and_then(Value::as_i64) == Some(id)).cloned());
            replaced = Some(name);
            lcu.send(Method::POST, "/lol-perks/v1/pages", Some(&body)).await.map_err(err)?
        }
        Err(e) => return Err(err(e)),
    };
    removed.clear(); // the new page is there: nothing to put back
    // "current": true is not always honoured: select the new page explicitly.
    if let Some(id) = created.as_ref().and_then(|v| v.get("id")).and_then(Value::as_i64) {
        lcu.send(Method::PUT, "/lol-perks/v1/currentpage", Some(&json!(id))).await.map_err(err)?;
    }
    Ok(match replaced {
        Some(n) => format!("page \"{}\" selected (no free slot: replaced \"{n}\")", title(l)),
        None => format!("page \"{}\" selected", title(l)),
    })
}

async fn import_spells(lcu: &LcuClient, l: &Loadout, current: Option<(i64, i64)>) -> Result<String, String> {
    let current = current.ok_or("spells can only be set during champ select")?;
    let o = option(l, "spells").ok_or("no spells in the bundle for this pick")?;
    let (s1, s2) = order_spells(o, current).ok_or("unreadable spells option")?;
    const SELECTION: &str = "/lol-champ-select/v1/session/my-selection";
    lcu.send(Method::PATCH, SELECTION, Some(&json!({"spell1Id": s1, "spell2Id": s2}))).await.map_err(err)?;
    // Only believe what the client shows afterwards (it takes a moment).
    let mut set = false;
    for _ in 0..4 {
        let now: Value = lcu.get(SELECTION).await.map_err(err)?;
        let id = |k: &str| now.get(k).and_then(Value::as_i64);
        set = (id("spell1Id"), id("spell2Id")) == (Some(s1), Some(s2));
        if set {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    if !set {
        return Err("the client kept other spells; set them there".into());
    }
    Ok("set (D/F kept for Flash)".into())
}

async fn import_items(lcu: &LcuClient, l: &Loadout, branch: Option<&Branch>, summoner_id: u64) -> Result<String, String> {
    if summoner_id == 0 {
        return Err("summoner not known yet".into());
    }
    let set = item_set(l, branch).ok_or("no items in the bundle for this pick")?;
    let path = format!("/lol-item-sets/v1/item-sets/{summoner_id}/sets");
    let mut doc: Value = lcu.get(&path).await.map_err(err)?;
    let sets = doc
        .get_mut("itemSets")
        .and_then(Value::as_array_mut)
        .ok_or("unexpected item-set response")?;
    // Replace our own set for this champion; keep every other set.
    sets.retain(|s| {
        let ours = s.get("title").and_then(Value::as_str).is_some_and(|t| t.starts_with(PREFIX));
        let same_champ = s
            .get("associatedChampions")
            .and_then(Value::as_array)
            .is_some_and(|a| a.iter().any(|c| c.as_i64() == Some(l.champion_id as i64)));
        !(ours && same_champ)
    });
    sets.push(set);
    lcu.send(Method::PUT, &path, Some(&doc)).await.map_err(err)?;
    Ok(format!("set \"{}\" saved (shop → item sets)", title(l)))
}

/// Run the requested parts in order. `current_spells` is Some only in champ select.
pub async fn run(
    lcu: &LcuClient,
    l: &Loadout,
    branch: Option<&Branch>,
    parts: &[String],
    summoner_id: u64,
    current_spells: Option<(i64, i64)>,
) -> Vec<ImportLine> {
    let mut out = Vec::new();
    for p in parts {
        let r = match p.as_str() {
            "runes" => import_runes(lcu, l).await,
            "spells" => import_spells(lcu, l, current_spells).await,
            "items" => import_items(lcu, l, branch, summoner_id).await,
            other => Err(format!("unknown part {other}")),
        };
        out.push(line(p, r));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::LoadoutPick;

    fn pick(kind: &str, option: &str) -> LoadoutPick {
        LoadoutPick { kind: kind.into(), label: String::new(), option: option.into(), wpa: 0.0, win_rate: 0.5, games: 100, share: 0.0, vs: None }
    }

    #[test]
    fn runes() {
        let p = parse_runes("8000:8010,9111,9104,8299|8400:8444,8453|5008,5008,5002").unwrap();
        assert_eq!(p.primary_style, 8000);
        assert_eq!(p.sub_style, 8400);
        assert_eq!(p.perks, vec![8010, 9111, 9104, 8299, 8444, 8453, 5008, 5008, 5002]);
        assert!(parse_runes("8000:8010|8400:8444|5008").is_none());
        assert!(parse_runes("garbage").is_none());
    }

    #[test]
    fn spells_keep_flash_key() {
        assert_eq!(order_spells("4+12", (4, 14)), Some((4, 12)));
        assert_eq!(order_spells("4+12", (14, 4)), Some((12, 4)));
        assert_eq!(order_spells("4+11", (0, 0)), Some((11, 4)));
        assert_eq!(order_spells("6+14", (14, 4)), Some((14, 6)));
        assert_eq!(order_spells("x", (0, 0)), None);
    }

    #[test]
    fn items() {
        assert_eq!(parse_items("1056+2003x2"), vec![(1056, 1), (2003, 2)]);
        assert_eq!(parse_items("3118>3152>4645"), vec![(3118, 1), (3152, 1), (4645, 1)]);
        let l = Loadout {
            champion_id: 103,
            champion_name: "Ahri".into(),
            role: "middle".into(),
            sample_size: 1000,
            picks: vec![pick("start", "1056+2003x2"), pick("boots", "3020"), pick("core_path", "3118>3152")],
            rune_options: vec![],
            spell_options: vec![],
        };
        let s = item_set(&l, None).unwrap();
        assert_eq!(s["title"], "SmartLoL Ahri Mid");
        assert_eq!(s["associatedChampions"][0], 103);
        let blocks = s["blocks"].as_array().unwrap();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["items"][1]["count"], 2);
        assert_eq!(blocks[2]["items"][1]["id"], "3152");
        let empty = Loadout { picks: vec![], ..l };
        assert!(item_set(&empty, None).is_none());
    }

    #[test]
    fn item_set_follows_the_build_branch() {
        let o = |id, extra: &[i32], gold| BuildOption {
            item_id: id, extra_ids: extra.to_vec(), item_name: String::new(), gold, wpa: 0.0, wpa_se: 0.0, games: 100, owned: false,
            vs_comp: false, avg_p: None, win_more: false, behind: None, even: None, ahead: None, vs: None, evolves: vec![],
        };
        let s = |kind: &str, options| crate::buildpath::BuildStep { kind: kind.into(), status: "next".into(), options, components: vec![], gold_left: 0.0, target: 0 };
        let b = Branch {
            early: None,
            item_id: 6655,
            steps: vec![
                s("start", vec![o(1056, &[2003, 2003], 500.0), o(1082, &[], 350.0)]),
                s("back", vec![o(1082, &[], 350.0), o(1052, &[1052], 800.0)]),
                s("item1", vec![o(4645, &[], 3000.0), o(6655, &[], 2900.0)]),
                s("item2", vec![o(3089, &[], 3500.0), o(3157, &[], 3250.0)]),
            ],
            late: vec![],
            keystones: vec![],
        };
        let l = Loadout {
            champion_id: 103, champion_name: "Ahri".into(), role: "MIDDLE".into(), sample_size: 0,
            picks: vec![pick("core_path", "1>2>3")], rune_options: vec![], spell_options: vec![],
        };
        let set = item_set(&l, Some(&b)).unwrap();
        let got: Vec<(String, String)> = set["blocks"].as_array().unwrap().iter().map(|x| {
            let items = x["items"].as_array().unwrap().iter().map(|i| format!("{}x{}", i["id"].as_str().unwrap(), i["count"])).collect::<Vec<_>>().join(" ");
            (x["type"].as_str().unwrap().to_string(), items)
        }).collect();
        let want = [("Start", "1056x1 2003x2"), ("First back, 350 gold", "1082x1"), ("First back, 800 gold", "1052x2"),
            ("1st item", "6655x1"), ("2nd item, best first", "3089x1 3157x1")];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
    }

    #[test]
    fn replaces_the_oldest_deletable_page() {
        let pages = vec![
            json!({"id": 1, "name": "Default", "isDeletable": false, "lastModified": 0}),
            json!({"id": 7, "name": "Ahri", "isDeletable": true, "lastModified": 300}),
            json!({"id": 8, "name": "Old Jax", "isDeletable": true, "lastModified": 100}),
        ];
        assert_eq!(page_to_replace(&pages), Some((8, "Old Jax".into())));
        assert_eq!(page_to_replace(&pages[..1]), None, "built-in pages are never deleted");
    }
}
