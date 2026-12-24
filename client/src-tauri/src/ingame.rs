//! M3 in-game win model: LightGBM tree JSON from the bundle (`ingame_model`),
//! evaluated directly (no ONNX runtime), and the feature vector built from the
//! Live Client Data API.
//!
//! Policy: objective events (towers, dragons, baron, ...) are model *inputs*
//! only. Nothing here produces or exposes a timer or countdown.

use std::collections::HashMap;

use serde_json::Value;

use crate::bundle::{Bundle, Role};
use crate::ddragon::Names;
use crate::draft::{assign_roles, team_logit, Slot};
use crate::lcu::model::{AllGameData, LivePlayer};

pub const BARON_BUFF_S: f64 = 180.0;
pub const ELDER_BUFF_S: f64 = 150.0;
pub const INHIB_RESPAWN_S: f64 = 300.0;

#[derive(Debug, Clone)]
enum Node {
    Leaf(f64),
    Split { f: usize, t: f64, default_left: bool, l: usize, r: usize },
}

/// A LightGBM ensemble: `p_blue = sigmoid(Σ leaf values)`.
#[derive(Debug, Clone, Default)]
pub struct TreeModel {
    pub features: Vec<String>,
    nodes: Vec<Node>,
    roots: Vec<usize>,
}

impl TreeModel {
    /// Parse `{"features":[...], "trees":[node]}`; a node is `{"v": leaf}` or
    /// `{"f": idx, "t": thr, "d": "<=", "m": default_left, "l": node, "r": node}`.
    pub fn from_json(text: &str) -> Result<TreeModel, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let features: Vec<String> = v
            .get("features")
            .and_then(|f| f.as_array())
            .ok_or("model has no features")?
            .iter()
            .map(|f| f.as_str().unwrap_or_default().to_string())
            .collect();
        let trees = v.get("trees").and_then(|t| t.as_array()).ok_or("model has no trees")?;
        let mut m = TreeModel { features, ..Default::default() };
        for t in trees {
            let root = m.push(t)?;
            m.roots.push(root);
        }
        Ok(m)
    }

    fn push(&mut self, n: &Value) -> Result<usize, String> {
        if let Some(leaf) = n.get("v") {
            let v = leaf.as_f64().ok_or("leaf value is not a number")?;
            self.nodes.push(Node::Leaf(v));
            return Ok(self.nodes.len() - 1);
        }
        let d = n.get("d").and_then(|d| d.as_str()).unwrap_or("<=");
        if d != "<=" {
            return Err(format!("unsupported decision type {d}"));
        }
        let f = n.get("f").and_then(|f| f.as_u64()).ok_or("split without feature")? as usize;
        if f >= self.features.len() {
            return Err(format!("split on feature {f} out of range"));
        }
        let t = n.get("t").and_then(|t| t.as_f64()).ok_or("split without threshold")?;
        let default_left = n.get("m").and_then(|m| m.as_bool()).unwrap_or(true);
        let idx = self.nodes.len();
        self.nodes.push(Node::Leaf(0.0)); // placeholder, filled below
        let l = self.push(n.get("l").ok_or("split without left child")?)?;
        let r = self.push(n.get("r").ok_or("split without right child")?)?;
        self.nodes[idx] = Node::Split { f, t, default_left, l, r };
        Ok(idx)
    }

    pub fn trees(&self) -> usize {
        self.roots.len()
    }

    /// Sum of leaf values (log-odds for blue).
    pub fn raw(&self, x: &[f64]) -> f64 {
        let mut z = 0.0;
        for &root in &self.roots {
            let mut i = root;
            loop {
                match &self.nodes[i] {
                    Node::Leaf(v) => {
                        z += v;
                        break;
                    }
                    Node::Split { f, t, default_left, l, r } => {
                        let val = x.get(*f).copied().unwrap_or(f64::NAN);
                        let left = if val.is_nan() { *default_left } else { val <= *t };
                        i = if left { *l } else { *r };
                    }
                }
            }
        }
        z
    }

    /// P(blue wins).
    pub fn predict(&self, x: &[f64]) -> f64 {
        1.0 / (1.0 + (-self.raw(x)).exp())
    }

    /// Order a name → value map into this model's feature order (missing → NaN).
    pub fn vector(&self, values: &HashMap<&'static str, f64>) -> Vec<f64> {
        self.features
            .iter()
            .map(|f| values.get(f.as_str()).copied().unwrap_or(f64::NAN))
            .collect()
    }
}

fn is_blue(p: &LivePlayer) -> bool {
    p.team.eq_ignore_ascii_case("ORDER")
}

fn sign(p: &LivePlayer) -> f64 {
    if is_blue(p) { 1.0 } else { -1.0 }
}

/// Draft log-odds for blue from the champions actually in the game (M1 formula).
pub fn draft_z(b: &Bundle, d: &AllGameData) -> f64 {
    let team = |blue: bool| -> Vec<Slot> {
        let mut taken = std::collections::HashSet::new();
        let mut slots = Vec::new();
        let mut unknown = Vec::new();
        for p in d.all_players.iter().filter(|p| is_blue(p) == blue) {
            let Some(champ) = champion_id(b, &p.champion_name) else { continue };
            match Role::parse(&p.position) {
                Some(r) if !taken.contains(&r) => {
                    taken.insert(r);
                    slots.push(Slot { champ, role: r });
                }
                _ => unknown.push(champ),
            }
        }
        slots.extend(assign_roles(b, &unknown, &mut taken));
        slots
    };
    team_logit(b, true, &team(true), &team(false))
}

pub fn champion_id(b: &Bundle, name: &str) -> Option<i32> {
    let norm = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let n = norm(name);
    b.champions.iter().find(|(_, v)| norm(v) == n).map(|(k, _)| *k)
}

/// Team (+1 blue / −1 red) whose structure fell, from `Turret_T1_…` / `Barracks_T2_…`, or the
/// `Turret_TOrder_…` / `Turret_TChaos_…` names.
/// The plant counts buildings for the team that LOST them, as +1 when red lost one.
fn building_sign(name: &str) -> f64 {
    if name.contains("_T1_") || name.contains("_TOrder_") {
        -1.0 // blue's structure fell
    } else if name.contains("_T2_") || name.contains("_TChaos_") {
        1.0 // red's structure fell
    } else {
        static LOGGED: std::sync::Once = std::sync::Once::new();
        LOGGED.call_once(|| log::warn!("game: unknown structure name {name:?}; towers don't count for the win chance"));
        0.0
    }
}

/// Model features, blue minus red unless noted (docs/M3_PLAN.md).
pub fn features(b: &Bundle, names: &Names, d: &AllGameData) -> HashMap<&'static str, f64> {
    let now = d.game_data.game_time;
    let mut f: HashMap<&'static str, f64> = HashMap::new();
    let (mut kills, mut spent, mut levels, mut cs) = (0.0, 0.0, 0.0, 0.0);
    for p in &d.all_players {
        let s = sign(p);
        kills += s * p.scores.kills as f64;
        levels += s * p.level as f64;
        cs += s * p.scores.creep_score as f64;
        spent += s * p.items.iter().map(|i| names.gold(i.item_id) * i.count.max(1) as f64).sum::<f64>();
    }
    let killer_sign = |name: &str| d.all_players.iter().find(|p| p.is_named(name)).map(sign).unwrap_or(0.0);

    let (mut towers, mut inhibs, mut inhibs_down) = (0.0, 0.0, 0.0);
    let (mut dragons, mut elder, mut barons, mut heralds, mut grubs) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut baron_active, mut elder_active) = (0.0, 0.0);
    let (mut blue_dragons, mut red_dragons) = (0.0, 0.0);
    for e in d.events.events.iter().filter(|e| e.event_time <= now) {
        let age = now - e.event_time;
        match e.event_name.as_str() {
            "TurretKilled" => towers += building_sign(&e.turret_killed),
            "InhibKilled" => {
                let s = building_sign(&e.inhib_killed);
                inhibs += s;
                if age < INHIB_RESPAWN_S {
                    inhibs_down += s;
                }
            }
            "DragonKill" => {
                let s = killer_sign(&e.killer_name);
                if e.dragon_type.eq_ignore_ascii_case("Elder") {
                    elder += s;
                    if age < ELDER_BUFF_S {
                        elder_active += s;
                    }
                } else {
                    dragons += s;
                    if s > 0.0 {
                        blue_dragons += 1.0;
                    } else if s < 0.0 {
                        red_dragons += 1.0;
                    }
                }
            }
            "BaronKill" => {
                let s = killer_sign(&e.killer_name);
                barons += s;
                if age < BARON_BUFF_S {
                    baron_active += s;
                }
            }
            "HeraldKill" => heralds += killer_sign(&e.killer_name),
            "HordeKill" => grubs += killer_sign(&e.killer_name),
            _ => {}
        }
    }
    f.insert("minute", now / 60.0);
    f.insert("draft_z", draft_z(b, d));
    f.insert("kills", kills);
    f.insert("spent_gold", spent);
    f.insert("levels", levels);
    f.insert("cs", cs);
    f.insert("towers", towers);
    f.insert("inhibs", inhibs);
    f.insert("inhibs_down", inhibs_down);
    f.insert("dragons", dragons);
    f.insert("elder", elder);
    f.insert("barons", barons);
    f.insert("heralds", heralds);
    f.insert("grubs", grubs);
    f.insert("baron_active", baron_active);
    f.insert("elder_active", elder_active);
    f.insert("blue_dragons", blue_dragons);
    f.insert("red_dragons", red_dragons);
    f
}

/// My team's win probability (0–1), or None without a model / own player.
pub fn my_win_prob(b: &Bundle, names: &Names, d: &AllGameData) -> Option<f64> {
    let model = b.ingame.as_ref()?;
    let me = d.me()?;
    let p_blue = model.predict(&model.vector(&features(b, names, d)));
    Some(if is_blue(me) { p_blue } else { 1.0 - p_blue })
}

/// Earliest minute for the CS/min prompt, and how far under the median counts.
pub const CS_PROMPT_FROM_MIN: f64 = 10.0;
pub const CS_PROMPT_RATIO: f64 = 0.85;
/// The Live Client API updates the CS count per this many minions.
const CS_STEP: f64 = 10.0;
/// Deaths this close together (seconds) get a reset prompt, for this long.
const CLOSE_DEATHS_S: f64 = 180.0;

/// Neutral CS/min prompt: from minute 10, not for supports, only when clearly
/// under the bundle's median for my champion and role (v3 benchmark).
pub fn cs_prompt(b: &Bundle, d: &AllGameData) -> Option<String> {
    let minutes = d.game_data.game_time / 60.0;
    if minutes < CS_PROMPT_FROM_MIN {
        return None;
    }
    let me = d.me()?;
    let champ = champion_id(b, &me.champion_name)?;
    let role = Role::parse(&me.position).or_else(|| b.main_role(champ))?;
    if role == Role::Utility {
        return None;
    }
    let p50 = b.champ_role.get(&(champ, role))?.cs_min_p50.filter(|p| *p > 0.0)?;
    // The game reports CS in steps of 10: count half a step on top, so 79 CS doesn't read as 70.
    let mine = (me.scores.creep_score as f64 + CS_STEP / 2.0) / minutes;
    (mine < CS_PROMPT_RATIO * p50).then(|| {
        format!("CS is {mine:.1}/min; {} {} usually has about {p50:.1}. Worth a look at waves between fights.", me.champion_name, role.as_str().to_lowercase())
    })
}

/// Neutral focus prompts (GOALS goal 4): death streaks and deaths close
/// together. Never a play call, never a timer.
pub fn focus_prompts(d: &AllGameData) -> Vec<String> {
    let mut out = Vec::new();
    let Some(me) = d.me() else { return out };
    let mut deaths: Vec<f64> = Vec::new();
    let mut streak = 0u32;
    for e in d.events.events.iter().filter(|e| e.event_name == "ChampionKill") {
        if me.is_named(&e.victim_name) {
            deaths.push(e.event_time);
            streak += 1;
        } else if me.is_named(&e.killer_name) || e.assisters.iter().any(|a| me.is_named(a)) {
            streak = 0;
        }
    }
    if streak >= 3 {
        out.push(format!("{streak} deaths without a takedown. Behind isn't out: what is one thing you control next?"));
    } else if streak >= 2
        // Gone again after a takedown, or once the moment has passed.
        && deaths.last_chunk::<2>().is_some_and(|[before, last]| {
            last - before <= CLOSE_DEATHS_S && d.game_data.game_time - last <= CLOSE_DEATHS_S
        })
    {
        out.push("Two deaths close together. Breathe out. What's next, one thing you control?".into());
    }
    if me.is_dead {
        out.push("Dead: a calm moment to check your next item.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY: &str = r#"{"features":["a","b"],"trees":[
        {"f":0,"t":1.5,"d":"<=","m":true,"l":{"v":-0.5},"r":{"f":1,"t":0.0,"d":"<=","m":false,"l":{"v":0.25},"r":{"v":1.0}}},
        {"v":0.1}]}"#;

    #[test]
    fn walks_trees_like_reference() {
        let m = TreeModel::from_json(TINY).unwrap();
        assert_eq!(m.trees(), 2);
        assert!((m.raw(&[1.0, 9.0]) - (-0.4)).abs() < 1e-15); // left leaf
        assert!((m.raw(&[1.5, 9.0]) - (-0.4)).abs() < 1e-15); // <= goes left
        assert!((m.raw(&[2.0, 0.0]) - 0.35).abs() < 1e-15);
        assert!((m.raw(&[2.0, 0.1]) - 1.1).abs() < 1e-15);
        assert!((m.raw(&[f64::NAN, 5.0]) - (-0.4)).abs() < 1e-15); // NaN → default left
        assert!((m.raw(&[2.0, f64::NAN]) - 1.1).abs() < 1e-15); // NaN → default right
        assert!((m.predict(&[2.0, 0.1]) - 1.0 / (1.0 + (-1.1f64).exp())).abs() < 1e-15);
    }

    #[test]
    fn vector_orders_by_model_features() {
        let m = TreeModel::from_json(TINY).unwrap();
        let mut v = HashMap::new();
        v.insert("b", 2.0);
        let x = m.vector(&v);
        assert!(x[0].is_nan());
        assert_eq!(x[1], 2.0);
    }

    #[test]
    fn rejects_bad_models() {
        assert!(TreeModel::from_json(r#"{"features":["a"],"trees":[{"f":3,"t":1,"l":{"v":0},"r":{"v":0}}]}"#).is_err());
        assert!(TreeModel::from_json(r#"{"features":["a"],"trees":[{"f":0,"t":1,"d":"==","l":{"v":0},"r":{"v":0}}]}"#).is_err());
        assert!(TreeModel::from_json("[]").is_err());
    }

    #[test]
    fn close_deaths_prompt_passes() {
        use crate::lcu::model::LiveEvent;
        let base: AllGameData = serde_json::from_str(include_str!("../tests/fixtures/allgamedata.json")).unwrap();
        let me = base.me().unwrap().riot_id_game_name.clone();
        let me = if me.is_empty() { base.me().unwrap().riot_id.split('#').next().unwrap().to_string() } else { me };
        let prompts = |events: &[(&str, &str, f64)], now: f64| {
            let mut d = base.clone();
            d.game_data.game_time = now;
            d.events.events = events
                .iter()
                .map(|(k, v, t)| LiveEvent {
                    event_name: "ChampionKill".into(),
                    killer_name: k.to_string(),
                    victim_name: v.to_string(),
                    event_time: *t,
                    ..Default::default()
                })
                .collect();
            focus_prompts(&d).iter().any(|p| p.starts_with("Two deaths"))
        };
        let two = [("x", me.as_str(), 600.0), ("x", me.as_str(), 700.0)];
        assert!(prompts(&two, 720.0));
        assert!(!prompts(&two, 900.0), "the moment has passed");
        assert!(!prompts(&[two[0], two[1], (me.as_str(), "x", 710.0)], 720.0), "a kill since then");
    }

    #[test]
    fn building_signs() {
        assert_eq!(building_sign("Turret_T2_R_03_A"), 1.0);
        assert_eq!(building_sign("Turret_T1_C_05_A"), -1.0);
        assert_eq!(building_sign("Barracks_T2_L1"), 1.0);
        assert_eq!(building_sign("Turret_TOrder_L1_P3_0123"), -1.0);
        assert_eq!(building_sign("Turret_TChaos_L0_P1_0123"), 1.0);
        assert_eq!(building_sign("x"), 0.0);
    }
}
