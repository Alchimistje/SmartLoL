//! Haiku gameplay tips while preparing a loadout (champ select) and while in
//! queue. The prompt holds only champion-level numbers from the stats bundle
//! (strength, matchups, builds, item WPA, CS benchmarks, predicted enemy lanes)
//! plus my own comfort score: no Riot IDs, nothing about other players.
//! Results are cached per context, so re-renders and repeated events cost nothing.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde::Serialize;
use serde_json::{json, Value};

use crate::bundle::{Bundle, Profile, Role};
use crate::ddragon::Names;
use crate::draft::{loadout, DraftContext};
use crate::lcu::model::ChampSelectView;

/// Static instructions, cached (Haiku 5.5 caches prefixes from 512 tokens).
/// Keep byte-stable: any change re-creates the cache entry.
pub const SYSTEM_PROMPT: &str = "\
You are an experienced League of Legends coach (Diamond+ level) preparing one Platinum/Emerald player \
for the game they are about to play. They read your tips on a second monitor in champion select or \
while waiting in queue, so every word must earn its place.

You receive a JSON object:
- mode: \"champ_select\" (champion hovered or locked, enemies partly known) or \"queue\" (no draft yet; \
tips for the champion they most likely play in their main role).
- me: champion, role, and bundle numbers for that champion in that role: win_rate and games (ranked \
Gold+ games this patch), strength_pp (draft-model strength in win-probability points vs an average pick), \
cs_per_min_benchmark p50/p75 (what all ranked players on this champion and role reach in games over 20 minutes, not the player's own numbers), comfort (the player's own comfort score; > 0 means they \
play it often and well, < 0 means rarely or poorly, null means unknown).
- build: the best option per kind by win-probability added (wpa_pp, games). Kinds: keystone, runes, \
spells, start, skill_max, boots, core_path, core1-3, vs_comp (best items into this enemy comp). Labels are item/rune names.
- situational_items: for legendary slots 1-3, the best items by WPA with sample sizes. When an item has vs_comp, its wpa_pp is measured only in games against that kind of enemy comp (overall_wpa_pp is the all-games value); use the difference to explain why to buy it here.
- enemy_comp_flags: what the enemy team is heavy on (AD-heavy, AP-heavy, tanky, healing).
- hardest_lanes / easiest_lanes: lane opponents with the matchup effect in win-probability points.
- lane_opponent (champ_select only): the enemy predicted to play the same role, with prob (0-1 \
confidence of that lane guess) and matchup_pp. Other enemies have a predicted role and prob too.
- enemies: champion, predicted role, damage class, typical minute of their first completed item.
- enemy_damage: counts of AD / AP / tank / utility champions among revealed enemies.
- allies: teammates' champions and roles (champion only).
- plan (champ_select only): what the statistics say per phase of the game. Phases: first (minutes 0-4), six (4-8), \
end (8-14), mid (14-25), late (25+). Each has a stance for the lane or team and the numbers behind it; also the \
first back to save for, when each side's first item usually lands, and when to be done shopping for an objective.
- kits: official ability names and descriptions (passive, Q, W, E, R) for the player's champion and the revealed enemies. Base every claim about what an ability does on these descriptions; if a champion has no kit here, do not describe its abilities.

Write 8 tips that would actually change how this game is played: they are shown during the game, two at a time, \
when their phase comes. Rules:
- Each tip is one line: a phase, a space, a topic word, a colon, then the tip. Phases: first, six, end, mid, late, or \
all for the whole game. Write two for first, two for six, one or two for end, one for mid, one for late, at most one \
for all.
- A tip must fit its phase's stance in plan and say how to do it in this matchup: which ability to trade with or wait \
for, where to stand, what to do with the wave. Don't repeat the stance or its numbers.
- One tip says what to do with the wave before the back the plan names.
- Topics: Lane, Build, Spike, Jungle, \
Teamfight, Macro, Mindset. Use each topic at most three times. At most 28 words per tip. Plain text, no \
markdown, no emojis, nothing before or after the tips.
- Be specific and concrete: name abilities, item components, levels, minutes, CS targets, which enemy \
to respect and when. Prefer the matchup and the enemy composition over generic advice. Never write \
filler like \"farm well\", \"communicate with your team\", \"ward more\" or \"play safe\" without saying \
exactly when, where and why.
- Use the numbers: if a build option has a clear, well-sampled WPA edge (roughly 1+ point with 300+ \
games), say so and say when to deviate (for example a situational item against the enemy damage mix). \
Treat small samples (under ~150 games) and differences under ~0.5 point as noise.
- Lane tips about the lane opponent must account for the lane guess: if prob is below 0.6, phrase it \
as \"if X goes <role>\".
- Mention the CS-per-minute target from the p75 benchmark once, as a number.
- Use your knowledge of champion kits for matchup mechanics (trading windows, key cooldowns to bait, \
level 2/3/6 spikes), but do not invent patch numbers, exact cooldown seconds or statistics that are not \
in the data.
- Respect game integrity: no summoner-spell or ultimate timers, no assumptions about specific enemy \
players, nothing that needs hidden information. Never mention ranks, MMR or other players' names.
- If comfort is clearly negative, one Mindset tip may suggest a simpler plan for an unfamiliar pick.

Example of the style (not of the content):
first Lane: Ahri can't trade into your E-Q combo before level 3; push wave 2 fast for level 2 and short-trade when her charm is down.
all Build: Rush Luden's (+1.4 pts over 2,100 games); go Zhonya's second if Zed or Talon lock in, they are 2 of their 3 AD threats.
mid Spike: Your two-item point lands around 22 min while Jinx completes her first item at ~13; group for dragon before her second item, not after.
";

pub const MODEL: &str = crate::summary::MODEL;
const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
const MIN_ITEM_GAMES: u32 = 100;
/// Thinking counts too: at medium effort a full draft used 3,000-5,300 tokens and once all 6,000,
/// which left no answer and took 35 s. The tips have to be there when the game starts.
const MAX_TOKENS: u32 = 10_000;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tip {
    /// first | six | end | mid | late (see `plan.rs`); empty = the whole game.
    pub phase: String,
    pub topic: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct TipsResult {
    /// Changes whenever the context changes (the UI uses it to ignore stale answers).
    pub key: String,
    pub champion: String,
    pub role: String,
    pub mode: String,
    pub tips: Vec<Tip>,
    pub error: Option<String>,
}

/// Internal fields, removed before the context is sent: Data Dragon keys whose kits to attach.
pub const KIT_KEYS: &str = "_kit_keys";
pub const DDV: &str = "_ddragon_version";

/// Attach official ability names/descriptions (Data Dragon) for me and the revealed enemies,
/// so matchup tips are grounded in the real kits.
pub async fn attach_kits(ctx: &mut Value, ddragon_cache: &std::path::Path) {
    let keys: Vec<String> = ctx[KIT_KEYS].as_array().into_iter().flatten().filter_map(|k| k.as_str().map(String::from)).collect();
    let version = ctx[DDV].as_str().unwrap_or_default().to_string();
    if let Some(o) = ctx.as_object_mut() {
        o.remove(KIT_KEYS);
        o.remove(DDV);
    }
    let found = futures_util::future::join_all(keys.iter().map(|k| crate::ddragon::champion_kit(ddragon_cache, &version, k))).await;
    let kits: serde_json::Map<String, Value> = found.into_iter().flatten().collect();
    if !kits.is_empty() {
        ctx["kits"] = Value::Object(kits);
    }
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// Logit term → win-probability points around 50%.
fn pp(logit: f64) -> f64 {
    r1(logit * 25.0)
}

fn champ_block(b: &Bundle, names: &Names, profile: Option<&Profile>, champ: i32, role: Role, enemies: &[i32]) -> Value {
    let cr = b.champ_role.get(&(champ, role));
    let me = json!({
        "champion": b.name(champ),
        "role": role.as_str(),
        "win_rate": cr.map(|c| r1(c.win_rate * 100.0)),
        "games": cr.map(|c| c.games),
        "strength_pp": cr.map(|c| pp(c.strength)),
        "cs_per_min_benchmark": cr.map(|c| json!({"p50": c.cs_min_p50.map(r1), "p75": c.cs_min_p75.map(r1)})),
        "comfort": profile.and_then(|p| p.comfort("me", champ, role)).map(|c| (c * 100.0).round() / 100.0),
    });
    let build: Vec<Value> = loadout(b, names, champ, Some(role), enemies)
        .map(|l| {
            l.picks
                .iter()
                .map(|p| json!({"kind": p.kind, "label": p.label, "wpa_pp": r1(p.wpa), "games": p.games}))
                .collect()
        })
        .unwrap_or_default();
    // Best items per legendary slot, re-ranked for the enemy comp when one is known.
    let flags = crate::comp::enemy_flags(b, enemies);
    let none = std::collections::HashSet::new();
    let situational: Vec<Value> = (1..=3)
        .map(|slot| {
            let best: Vec<Value> = crate::comp::rank_slot(b, champ, role, slot, &none, &flags)
                .iter()
                .filter(|r| r.row.games >= MIN_ITEM_GAMES)
                .take(3)
                .map(|r| {
                    let mut v = json!({"item": names.item(r.row.item_id), "wpa_pp": r1(r.wpa * 100.0), "games": r.games,
                        "avg_minute": r1(r.row.avg_minute)});
                    if let Some(c) = &r.ctx {
                        v["vs_comp"] = json!(crate::comp::flags_text(&c.flags));
                        v["overall_wpa_pp"] = json!(r1(r.row.wpa * 100.0));
                    }
                    v
                })
                .collect();
            json!({"slot": slot, "best": best})
        })
        .filter(|v| v["best"].as_array().is_some_and(|a| !a.is_empty()))
        .collect();
    let mut lanes: Vec<(i32, f64)> = b
        .counter
        .iter()
        .filter(|((a, ar, _, er), _)| *a == champ && *ar == role && *er == role)
        .map(|((_, _, e, _), v)| (*e, b.pair_scale * *v))
        .collect();
    lanes.sort_by(|a, b| a.1.total_cmp(&b.1));
    let fmt = |v: &[(i32, f64)]| v.iter().map(|(e, x)| json!({"champion": b.name(*e), "matchup_pp": pp(*x)})).collect::<Vec<_>>();
    let hardest = fmt(&lanes.iter().take(4).copied().collect::<Vec<_>>());
    let easiest = fmt(&lanes.iter().rev().take(3).copied().collect::<Vec<_>>());
    json!({"me": me, "build": build, "situational_items": situational,
           "hardest_lanes": hardest, "easiest_lanes": easiest,
           KIT_KEYS: b.champ_keys.get(&champ).into_iter().collect::<Vec<_>>(),
           DDV: b.ddragon_version})
}

/// Champ select context. `None` until I have a champion (hover or lock) and a role.
pub fn champ_select_context(b: &Bundle, names: &Names, profile: Option<&Profile>, v: &ChampSelectView) -> Option<Value> {
    draft_context(b, names, profile, &DraftContext::from_view(v, b))
}

/// The same for any draft (the running game's, with certain lanes).
pub fn draft_context(b: &Bundle, names: &Names, profile: Option<&Profile>, ctx: &DraftContext) -> Option<Value> {
    let role = ctx.my_role?;
    if ctx.my_champ == 0 {
        return None;
    }
    let enemy_ids: Vec<i32> = ctx.enemies.iter().map(|s| s.champ).collect();
    let mut out = champ_block(b, names, profile, ctx.my_champ, role, &enemy_ids);
    let flags = crate::comp::enemy_flags(b, &enemy_ids);
    if !flags.is_empty() {
        out["enemy_comp_flags"] = json!(flags.iter().map(|f| crate::comp::label(f)).collect::<Vec<_>>());
    }
    let prob = |c: i32| ctx.enemy_roles.iter().find(|g| g.champion_id == c).map(|g| r1(g.prob * 10.0) / 10.0);
    if let Some(opp) = ctx.enemies.iter().find(|e| e.role == role) {
        out["lane_opponent"] = json!({
            "champion": b.name(opp.champ),
            "prob": prob(opp.champ),
            "matchup_pp": pp(b.pair_scale * b.counter(ctx.my_champ, role, opp.champ, opp.role)),
        });
    }
    if let Some(sc) = crate::m5::scout(b, ctx) {
        out["enemies"] = json!(sc.enemies.iter().map(|e| json!({
            "champion": e.champion_name, "role": e.role, "prob": prob(e.champion_id), "damage": e.damage,
            "first_item_min": e.first_item_min.map(r1),
        })).collect::<Vec<_>>());
        if let Some(keys) = out[KIT_KEYS].as_array_mut() {
            keys.extend(sc.enemies.iter().filter_map(|e| b.champ_keys.get(&e.champion_id)).map(|k| json!(k)));
        }
        out["enemy_damage"] = json!({"ad": sc.mix.ad, "ap": sc.mix.ap, "tank": sc.mix.tank, "utility": sc.mix.utility});
    }
    out["allies"] = json!(ctx.allies.iter().map(|a| json!({"champion": b.name(a.champ), "role": a.role.as_str()})).collect::<Vec<_>>());
    if let Some(p) = crate::plan::game_plan(b, names, ctx, true) {
        out["plan"] = crate::plan::for_tips(&p);
    }
    out["mode"] = json!("champ_select");
    Some(out)
}

/// Queue context: my most likely champion in my main role.
pub fn queue_context(b: &Bundle, names: &Names, profile: Option<&Profile>, champ: i32, role: Role) -> Value {
    let mut out = champ_block(b, names, profile, champ, role, &[]);
    out["mode"] = json!("queue");
    out
}

pub fn context_key(ctx: &Value) -> String {
    let mut h = DefaultHasher::new();
    ctx.to_string().hash(&mut h);
    format!("{:016x}", h.finish())
}

pub fn request_body(ctx: &Value) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": MAX_TOKENS,
        "output_config": { "effort": "low" },
        "system": [{ "type": "text", "text": SYSTEM_PROMPT, "cache_control": { "type": "ephemeral" } }],
        "messages": [{ "role": "user", "content": ctx.to_string() }],
    })
}

const PHASES: [&str; 6] = ["first", "six", "end", "mid", "late", "all"];
const MAX_TIPS: usize = 10;
const TOPICS: [&str; 7] = ["Lane", "Build", "Spike", "Jungle", "Teamfight", "Macro", "Mindset"];

pub fn parse_response(v: &Value) -> Result<Vec<Tip>, String> {
    if let Some(err) = v.get("error") {
        return Err(err.get("message").and_then(Value::as_str).unwrap_or("API error").to_string());
    }
    if v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err("the model declined to write tips".into());
    }
    let text: String = v
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    let tips: Vec<Tip> = text
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            let (head, rest) = l.split_once(' ').unwrap_or((l, ""));
            let key = head.trim_end_matches(':').to_lowercase();
            let (phase, l) = match PHASES.iter().find(|p| **p == key) {
                Some(p) => (if *p == "all" { "" } else { *p }, rest.trim()),
                None => ("", l),
            };
            match l.split_once(':') {
                Some((t, rest)) if TOPICS.contains(&t.trim()) => {
                    Tip { phase: phase.into(), topic: t.trim().into(), text: rest.trim().into() }
                }
                _ => Tip { phase: phase.into(), topic: String::new(), text: l.into() },
            }
        })
        .take(MAX_TIPS)
        .collect();
    if tips.is_empty() { Err("empty answer".into()) } else { Ok(tips) }
}

pub async fn generate(key: &str, ctx: &Value) -> Result<Vec<Tip>, String> {
    let resp = crate::summary::http()
        .post(API_URL)
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .json(&request_body(ctx))
        .send()
        .await
        .map_err(|e| format!("offline or unreachable: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.map_err(|e| format!("bad response ({status}): {e}"))?;
    if !status.is_success() && v.get("error").is_none() {
        return Err(format!("HTTP {status}"));
    }
    let tips = parse_response(&v)?;
    if let Some(u) = v.get("usage") {
        log::info!(
            "tips: in {} (cache read {}, write {}), out {}",
            u["input_tokens"], u["cache_read_input_tokens"], u["cache_creation_input_tokens"], u["output_tokens"]
        );
    }
    Ok(tips)
}

/// Per context key (one Haiku call per distinct draft state).
#[derive(Default)]
pub struct TipsCache(pub crate::summary::Answers<Vec<Tip>>);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_topics() {
        let v = json!({"stop_reason": "end_turn", "content": [{"type": "text",
            "text": "first Lane: Trade when Q is down.\n\nall Build: Rush Luden's.\nSomething odd\n- mid Spike: two items at 22.\nMacro: no phase"}]});
        let t = parse_response(&v).unwrap();
        assert_eq!(t.len(), 5);
        assert_eq!(t.iter().map(|x| x.phase.as_str()).collect::<Vec<_>>(), ["first", "", "", "mid", ""]);
        assert_eq!(t[4].topic, "Macro");
        assert_eq!(t[0], Tip { phase: "first".into(), topic: "Lane".into(), text: "Trade when Q is down.".into() });
        assert_eq!(t[2].topic, "");
        assert_eq!(t[3].topic, "Spike");
        assert!(parse_response(&json!({"stop_reason": "refusal", "content": []})).is_err());
    }

    #[test]
    fn prompt_caches() {
        assert!(SYSTEM_PROMPT.len() / 4 > 600);
    }
}
