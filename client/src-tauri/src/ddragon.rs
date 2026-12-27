//! Data Dragon names for items, summoner spells and runes, cached per version
//! in the app data dir (fetched once per patch from Riot's public static CDN).
//! Also turns bundle loadout options into readable labels.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

#[derive(Debug, Default, Clone)]
pub struct Names {
    pub items: HashMap<i32, String>,
    pub spells: HashMap<i32, String>,
    /// Runes and rune styles (trees) by id.
    pub runes: HashMap<i32, String>,
    /// Rune and style icon paths (`perk-images/...png`, under `cdn/img/`).
    pub rune_icons: HashMap<i32, String>,
    /// Item total cost (`gold.total`), for the in-game `spent_gold` feature.
    pub item_gold: HashMap<i32, f64>,
    /// Attack damage, ability power and attack speed (%) an item gives.
    pub item_stats: HashMap<i32, [f64; 3]>,
    /// Item recipe (`from`): what each item is built or upgraded from.
    pub item_from: HashMap<i32, Vec<i32>>,
    /// Rune trees in Data Dragon order, with their rows (keystones first).
    pub rune_trees: Vec<RuneTree>,
}

/// One rune tree as the client lays it out: rows of rune ids, keystone row first.
#[derive(Debug, Default, Clone, serde::Serialize, PartialEq)]
pub struct RuneTree {
    pub id: i32,
    pub slots: Vec<Vec<i32>>,
}

const FILES: [&str; 3] = ["item.json", "summoner.json", "runesReforged.json"];

fn valid_version(v: &str) -> bool {
    !v.is_empty() && v.len() < 32 && v.chars().all(|c| c.is_ascii_digit() || c == '.')
}

/// One client for all Data Dragon files, so connections are reused.
fn http() -> &'static reqwest::Client {
    static HTTP: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    HTTP.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().unwrap_or_default())
}

/// A Data Dragon file from the cache, else from the CDN (and then cached).
async fn doc(path: &Path, url: &str) -> Option<Value> {
    if let Some(v) = std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        return Some(v);
    }
    let text = http().get(url).send().await.ok()?.error_for_status().ok()?.text().await.ok()?;
    let v = serde_json::from_str(&text).ok()?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, &text);
    Some(v)
}

/// Load names for `version`, from `cache_dir/<version>/` or the CDN, and whether all of
/// them are there. Missing pieces are left empty (labels then fall back to ids).
pub async fn load(cache_dir: &Path, version: &str) -> (Names, bool) {
    if !valid_version(version) {
        return (Names::default(), true); // nothing to wait for
    }
    let dir = cache_dir.join(version);
    let docs = futures_util::future::join_all(FILES.map(|f| {
        let path = dir.join(f);
        async move { doc(&path, &format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/{f}")).await }
    }))
    .await;
    (Names::from_docs(docs[0].as_ref(), docs[1].as_ref(), docs[2].as_ref()), docs.iter().all(Option::is_some))
}

impl Names {
    pub fn from_docs(item: Option<&Value>, summoner: Option<&Value>, runes: Option<&Value>) -> Names {
        let mut n = Names::default();
        if let Some(data) = item.and_then(|v| v.get("data")).and_then(|v| v.as_object()) {
            for (id, it) in data {
                if let (Ok(id), Some(name)) = (id.parse::<i32>(), it.get("name").and_then(|x| x.as_str())) {
                    n.items.insert(id, name.to_string());
                }
                if let (Ok(id), Some(g)) = (id.parse::<i32>(), it.pointer("/gold/total").and_then(|x| x.as_f64())) {
                    n.item_gold.insert(id, g);
                }
                if let (Ok(id), Some(st)) = (id.parse::<i32>(), it.get("stats")) {
                    let v = |k: &str| st.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
                    n.item_stats.insert(id, [v("FlatPhysicalDamageMod"), v("FlatMagicDamageMod"), 100.0 * v("PercentAttackSpeedMod")]);
                }
                if let Ok(id) = id.parse::<i32>() {
                    let mut from: Vec<i32> = it
                        .get("from")
                        .and_then(|x| x.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str()?.parse().ok())
                        .collect();
                    // Items that transform by themselves (Manamune → Muramana, World Atlas → Runic
                    // Compass) have no recipe, only the item they grew from.
                    if from.is_empty() {
                        from.extend(it.get("specialRecipe").and_then(|x| x.as_i64()).filter(|x| *x > 0).map(|x| x as i32));
                    }
                    if !from.is_empty() {
                        n.item_from.insert(id, from);
                    }
                }
            }
        }
        if let Some(data) = summoner.and_then(|v| v.get("data")).and_then(|v| v.as_object()) {
            for sp in data.values() {
                let key = sp.get("key").and_then(|x| x.as_str()).and_then(|k| k.parse::<i32>().ok());
                if let (Some(key), Some(name)) = (key, sp.get("name").and_then(|x| x.as_str())) {
                    n.spells.insert(key, name.to_string());
                }
            }
        }
        if let Some(styles) = runes.and_then(|v| v.as_array()) {
            for st in styles {
                insert_named(&mut n.runes, st);
                insert_icon(&mut n.rune_icons, st);
                let mut tree = RuneTree { id: st.get("id").and_then(|x| x.as_i64()).unwrap_or(0) as i32, slots: vec![] };
                for slot in st.get("slots").and_then(|s| s.as_array()).into_iter().flatten() {
                    let mut row = Vec::new();
                    for r in slot.get("runes").and_then(|s| s.as_array()).into_iter().flatten() {
                        insert_named(&mut n.runes, r);
                        insert_icon(&mut n.rune_icons, r);
                        if let Some(id) = r.get("id").and_then(|x| x.as_i64()) {
                            row.push(id as i32);
                        }
                    }
                    tree.slots.push(row);
                }
                if tree.id > 0 {
                    n.rune_trees.push(tree);
                }
            }
        }
        n
    }

    /// Owned items plus everything they were built or upgraded from, so an
    /// upgraded item (quest boots: Spellslinger's Shoes from Sorcerer's Shoes)
    /// counts as owning its base item.
    pub fn with_components(&self, owned: &std::collections::HashSet<i32>) -> std::collections::HashSet<i32> {
        let mut out = owned.clone();
        let mut stack: Vec<i32> = owned.iter().copied().collect();
        while let Some(id) = stack.pop() {
            for &c in self.item_from.get(&id).into_iter().flatten() {
                if out.insert(c) {
                    stack.push(c);
                }
            }
        }
        out
    }

    /// The completed item `id` counts as: itself when it is in `completed`, or the one it
    /// transformed from (Muramana → Manamune).
    pub fn completed_base(&self, id: i32, completed: &std::collections::HashSet<i32>) -> Option<i32> {
        if completed.contains(&id) {
            return Some(id);
        }
        match self.item_from.get(&id)?.as_slice() {
            [one] if completed.contains(one) => Some(*one),
            _ => None,
        }
    }

    /// True when `id` is, or is upgraded from, one of `bases` (e.g. boots).
    pub fn derives_from(&self, id: i32, bases: &std::collections::HashSet<i32>) -> bool {
        let one: std::collections::HashSet<i32> = [id].into();
        self.with_components(&one).iter().any(|i| bases.contains(i))
    }

    pub fn item(&self, id: i32) -> String {
        self.items.get(&id).cloned().unwrap_or_else(|| format!("Item {id}"))
    }

    /// Total gold value of an item (0 when unknown).
    pub fn gold(&self, id: i32) -> f64 {
        self.item_gold.get(&id).copied().unwrap_or(0.0)
    }

    pub fn spell(&self, id: i32) -> String {
        self.spells.get(&id).cloned().unwrap_or_else(|| format!("Spell {id}"))
    }

    pub fn rune(&self, id: i32) -> String {
        self.runes
            .get(&id)
            .cloned()
            .or_else(|| shard_name(id).map(str::to_string))
            .unwrap_or_else(|| format!("Rune {id}"))
    }

    /// Human label for a bundle loadout option of `kind`.
    pub fn label(&self, kind: &str, option: &str) -> String {
        match kind {
            "keystone" => option.parse().map(|id| self.rune(id)).unwrap_or_else(|_| option.into()),
            "runes" => self.runes_label(option),
            "spells" => self.list(option, |id| self.spell(id), " + "),
            "start" => self.list(option, |id| self.item(id), " + "),
            "core_path" | "vs_comp" => self.list(option, |id| self.item(id), " → "),
            "boots" | "core1" | "core2" | "core3" => self.list(option, |id| self.item(id), " + "),
            "skill_max" => option.chars().map(String::from).collect::<Vec<_>>().join(" > "),
            _ => option.into(),
        }
    }

    /// `1056+2003x2+3340`, `4,14`, `6672>3124>3302` → names (with ×N counts).
    fn list(&self, option: &str, name: impl Fn(i32) -> String, sep: &str) -> String {
        option
            .split(['+', ',', '>'])
            .filter(|t| !t.is_empty())
            .map(|tok| {
                let (id, count) = match tok.split_once('x') {
                    Some((id, n)) => (id, n.parse::<u32>().unwrap_or(1)),
                    None => (tok, 1),
                };
                let label = id.trim().parse::<i32>().map(&name).unwrap_or_else(|_| tok.to_string());
                if count > 1 { format!("{label} ×{count}") } else { label }
            })
            .collect::<Vec<_>>()
            .join(sep)
    }

    /// `style:keystone,p1,p2,p3|sub:s1,s2|shards`.
    fn runes_label(&self, option: &str) -> String {
        let ids = |s: &str| s.split(',').filter_map(|x| x.trim().parse::<i32>().ok()).collect::<Vec<_>>();
        let mut parts = option.split('|');
        let primary = parts.next().unwrap_or_default();
        let secondary = parts.next().unwrap_or_default();
        let shards = parts.next().unwrap_or_default();
        let mut out = String::new();
        if let Some((_style, runes)) = primary.split_once(':') {
            let r = ids(runes);
            if let Some((k, rest)) = r.split_first() {
                out.push_str(&self.rune(*k));
                if !rest.is_empty() {
                    out.push_str(&format!(" ({})", rest.iter().map(|i| self.rune(*i)).collect::<Vec<_>>().join(", ")));
                }
            }
        }
        if let Some((style, runes)) = secondary.split_once(':') {
            let style = style.parse().map(|i| self.rune(i)).unwrap_or_default();
            let r: Vec<String> = ids(runes).into_iter().map(|i| self.rune(i)).collect();
            out.push_str(&format!(" + {style}: {}", r.join(", ")));
        }
        let sh: Vec<String> = ids(shards).into_iter().map(|i| self.rune(i)).collect();
        if !sh.is_empty() {
            out.push_str(&format!(" · {}", sh.join(", ")));
        }
        if out.is_empty() { option.into() } else { out }
    }
}

fn insert_icon(map: &mut HashMap<i32, String>, v: &Value) {
    let id = v.get("id").and_then(|x| x.as_i64());
    let icon = v.get("icon").and_then(|x| x.as_str()).filter(|p| p.starts_with("perk-images/") && !p.contains(".."));
    if let (Some(id), Some(icon)) = (id, icon) {
        map.insert(id as i32, icon.to_string());
    }
}

fn insert_named(map: &mut HashMap<i32, String>, v: &Value) {
    if let (Some(id), Some(name)) = (v.get("id").and_then(|x| x.as_i64()), v.get("name").and_then(|x| x.as_str())) {
        map.insert(id as i32, name.to_string());
    }
}

/// Stat shards are not in runesReforged.json.
fn shard_name(id: i32) -> Option<&'static str> {
    Some(match id {
        5001 => "Health scaling",
        5002 => "Armor",
        5003 => "Magic resist",
        5005 => "Attack speed",
        5007 => "Ability haste",
        5008 => "Adaptive force",
        5010 => "Move speed",
        5011 => "Health",
        5013 => "Tenacity",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn names() -> Names {
        Names::from_docs(
            Some(&json!({"data": {"1056": {"name": "Doran's Ring", "gold": {"total": 400}}, "2003": {"name": "Health Potion"}, "6672": {"name": "Kraken Slayer"}}})),
            Some(&json!({"data": {"SummonerFlash": {"key": "4", "name": "Flash"}, "SummonerDot": {"key": "14", "name": "Ignite"}}})),
            Some(&json!([{"id": 8100, "name": "Domination", "slots": [{"runes": [{"id": 8112, "name": "Electrocute"}]}, {"runes": [{"id": 8126, "name": "Cheap Shot"}]}]},
                         {"id": 8200, "name": "Sorcery", "slots": [{"runes": [{"id": 8224, "name": "Axiom Arcanist"}]}]}])),
        )
    }

    #[test]
    fn labels() {
        let n = names();
        assert_eq!(n.label("spells", "4+14"), "Flash + Ignite");
        assert_eq!(n.label("spells", "4,14"), "Flash + Ignite");
        assert_eq!(n.label("start", "1056+2003x2+3340"), "Doran's Ring + Health Potion ×2 + Item 3340");
        assert_eq!(n.label("core_path", "6672>1056"), "Kraken Slayer → Doran's Ring");
        assert_eq!(n.label("skill_max", "QEW"), "Q > E > W");
        assert_eq!(n.label("keystone", "8112"), "Electrocute");
        assert_eq!(
            n.label("runes", "8100:8112,8126|8200:8224|5008,5008,5001"),
            "Electrocute (Cheap Shot) + Sorcery: Axiom Arcanist · Adaptive force, Adaptive force, Health scaling"
        );
        assert_eq!(n.label("unknown", "x"), "x");
        assert_eq!(n.gold(1056), 400.0);
        assert_eq!(n.gold(2003), 0.0);
        assert_eq!(n.rune_trees.len(), 2);
        assert_eq!(n.rune_trees[0], RuneTree { id: 8100, slots: vec![vec![8112], vec![8126]] });
    }

    #[test]
    fn transformed_items_count_as_what_they_were() {
        let item = serde_json::json!({"data": {
            "3004": {"name": "Manamune", "gold": {"total": 2900}, "from": ["3070", "1037"]},
            "3042": {"name": "Muramana", "gold": {"total": 2900}, "specialRecipe": 3004},
        }});
        let n = Names::from_docs(Some(&item), None, None);
        let done: std::collections::HashSet<i32> = [3004].into();
        assert_eq!(n.completed_base(3042, &done), Some(3004));
        assert_eq!(n.completed_base(3004, &done), Some(3004));
        assert_eq!(n.completed_base(3070, &done), None);
        assert!(n.with_components(&[3042].into()).contains(&3004), "owned: not offered again");
    }

    #[test]
    fn version_validation() {
        assert!(valid_version("16.23.1"));
        assert!(!valid_version("../x"));
        assert!(!valid_version(""));
    }
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for ch in s.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push(' ');
            }
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Official ability names and descriptions for one champion (`key` = Data Dragon key, e.g.
/// `MonkeyKing`), cached per patch. Returns (display name, {passive, Q, W, E, R}).
pub async fn champion_kit(cache_dir: &Path, version: &str, key: &str) -> Option<(String, Value)> {
    if !valid_version(version) || key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let path = cache_dir.join(version).join("champion").join(format!("{key}.json"));
    let url = format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/champion/{key}.json");
    let c = doc(&path, &url).await?.get("data")?.get(key)?.clone();
    let ability = |a: &Value| {
        serde_json::json!({
            "name": a.get("name").and_then(Value::as_str).unwrap_or_default(),
            "description": strip_html(a.get("description").and_then(Value::as_str).unwrap_or_default()),
        })
    };
    let mut kit = serde_json::Map::new();
    if let Some(p) = c.get("passive") {
        kit.insert("passive".into(), ability(p));
    }
    for (slot, s) in ["Q", "W", "E", "R"].iter().zip(c.get("spells").and_then(Value::as_array).into_iter().flatten()) {
        kit.insert((*slot).into(), ability(s));
    }
    let name = c.get("name").and_then(Value::as_str).unwrap_or(key).to_string();
    Some((name, Value::Object(kit)))
}

#[cfg(test)]
mod kit_tests {
    #[test]
    fn strips_tags() {
        assert_eq!(super::strip_html("Deals <magicDamage>80</magicDamage> damage.<br><br>Slows"), "Deals 80 damage. Slows");
    }
}
