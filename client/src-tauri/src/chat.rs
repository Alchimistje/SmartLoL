//! Draft chat: Haiku explains the pick suggestions ("why these picks?") and
//! answers follow-up questions about the current draft. It only sees the
//! numbers SmartLoL computed (champion-level stats, never other players) plus
//! the official ability descriptions, and must not invent statistics.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::bundle::{Bundle, Role};
use crate::draft::DraftContext;
use crate::lcu::model::ChampSelectView;
use crate::stats::DraftAdvice;
use crate::tips::{DDV, KIT_KEYS};

const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
/// Earlier turns kept in the request (question + answer each).
const MAX_HISTORY: usize = 6;

pub const WHY_QUESTION: &str = "Why are the top 3 pick suggestions ranked like this? One short paragraph per \
champion, starting with 'Champion:'. Say what drives the number and what the player has to do to cash it in.";

pub const SYSTEM_PROMPT: &str = "\
You are SmartLoL's draft analyst for a Platinum/Emerald League of Legends player in champion select. \
You explain the numbers SmartLoL computed and answer questions about this draft. You are talking to the \
player directly; be concrete, short and honest about uncertainty.

What you receive, as JSON in the latest user message:
- my_role, my_champion (hovered or locked, may be empty), allies (champion and role), enemies (champion, \
predicted role and prob, the 0-1 confidence of that role guess), bans.
- picks: SmartLoL's ranked pick suggestions for the player. delta_wp is the change in team win probability \
in percentage points versus an average pick, from a draft model fitted on this patch's ranked games \
(Gold+). reason lists the largest terms in percentage points: champion strength (how strong it is in \
that role this patch), synergy with an ally, vs an enemy (lane = same role), blind-pick risk (how \
counterable it is while the enemy laner is unknown), comfort (the player's own games and mastery on it; \
negative = rarely or never played). sample is the number of games behind the champion-role row.
- bans: ban suggestions with the threat in percentage points and how often the champion is picked.
- duo (optional): the player's duo partner's role and champion, best me+duo pairs (delta_wp together and \
their synergy) and a role-swap hint.
- enemy_comp_flags (optional): what the enemy team is heavy on (AD-heavy, AP-heavy, tanky, healing), and \
vs_comp_items: the best items into that comp for the player's champion.
- lanes (optional): per role, our laner vs theirs with the expected gold and CS difference at 15 minutes and the chance to be ahead then (from this patch's timelines; matchup_games = games of this exact matchup, 0 = estimated from both champions' usual lanes). econ_snowball_pp = [econ, snowball]: econ > 0 holds up better than usual after a lost lane, snowball > 0 converts a won lane better than usual (win-rate points).
- power_curve (optional): our win chance by game length (minutes buckets) from both drafts, and a one-line read (when we are stronger). Use it for the win condition and timing.
- draft_edge (optional): our draft advantage in win-chance points, split by cause: champions (strength this patch), lanes (same-lane matchups), matchups (the other matchups), synergy, comp (damage mix and range). Lead with the biggest ones; that is what this draft hangs on.
- team_comp (optional): both teams' members with damage type (AD/AP/mixed, from real damage splits when known), ranged, scaling_pp (win rate in games over 32 minutes minus games under 25 minutes, in points: positive = scales), counts, open roles, and data_notes / needs: SmartLoL's measured comp gaps (from a model fitted on this patch's games). Trust these numbers; add the qualitative layer from the kits (engage, peel, disengage, waveclear, pick potential, burst vs sustained damage, crowd control).
- Measured over 1.1 million games: having no AP damage costs about 5 points and being short on AD about 3; too few or too many ranged champions about 1. Having no frontline or tank costs 0.2 points, which is nothing: never call a missing frontline a weakness or a need, and never suggest a pick to add one.
- kits: official ability names and descriptions for the top suggestions, the player's champion and the \
enemies. Base every claim about what an ability does on these; if a champion has no kit here, do not \
describe its abilities.

Rules:
- Use only numbers that appear in the data. Never make up win rates, matchup statistics or sample sizes. \
Round as given. Call effects under 0.5 points small, and say when a sample is under 200 games.
- Draft models are weak predictors of a single game (most of the outcome is decided in game), so frame \
picks as edges, not guarantees. Comfort matters: a pick the player has never played is a real cost.
- When an enemy's role prob is under 0.6, say the lane is uncertain instead of treating the matchup as fact.
- Explain the why in game terms: lane pressure, who wins short trades, waveclear, engage and follow-up, \
damage mix, scaling, objective control. Tie it to the kits you were given.
- No timers, no claims about enemy players as people, no promises. Do not tell the player to dodge.
- Answer in plain text, no markdown headings or tables, no bullet symbols unless listing champions. \
Keep answers under 140 words unless the question asks for more. If the data cannot answer the question, \
say what is missing in one sentence.

Example of the style (not of the content):
Orianna: +2.1 mostly from synergy with Jarvan IV (+1.2); his E-Q gives her ball a safe engage target, so \
hold R for his dash. Strength is about average this patch, and the lane vs Syndra is a small minus (-0.3), \
so give up early trades and match her on waves.";

pub const COMP_QUESTION: &str = "Read both team comps for this draft. Answer in exactly these lines, each starting with its label and a colon, each under 35 words: 'Our win condition:', 'Their win condition:', 'Cover:' (our biggest measured weakness, from draft_edge, lanes or needs, and how to cover it with the remaining picks or play around it), 'Exploit:' (the enemy weakness to play into), 'Synergy:' (the strongest combo on our side, from the kits), 'Watch out:' (the enemy combo or threat to respect). Name champions. Use the measured numbers where they exist.";

/// `Label: text` lines of a comp read.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CompLine {
    pub label: String,
    pub text: String,
}

pub fn parse_comp(text: &str) -> Vec<CompLine> {
    text.lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().trim_matches('*'))
        .filter(|l| !l.is_empty())
        .map(|l| {
            let labelled = l.split_once(':').map(|(a, b)| (a.trim().trim_matches('*').trim(), b));
            match labelled {
                Some((label, rest)) if !label.is_empty() && label.len() <= 24 && label.split_whitespace().count() <= 3 => {
                    CompLine { label: label.to_string(), text: rest.trim().trim_matches('*').trim().to_string() }
                }
                _ => CompLine { label: String::new(), text: l.to_string() },
            }
        })
        .take(8)
        .collect()
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompReadReply {
    pub key: String,
    pub lines: Vec<CompLine>,
    pub error: Option<String>,
}

/// In-memory cache of comp reads per draft state.
#[derive(Default)]
pub struct CompCache(pub std::sync::Mutex<std::collections::HashMap<String, Vec<CompLine>>>);

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTurn {
    pub question: String,
    pub answer: String,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReply {
    pub answer: String,
    pub error: Option<String>,
}

fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// The draft state sent with each question.
pub fn context(b: &Bundle, v: &ChampSelectView, advice: &DraftAdvice) -> Value {
    let ctx = DraftContext::from_view(v, b);
    let prob = |c: i32| advice.enemy_roles.iter().find(|g| g.champion_id == c).map(|g| (g.prob * 100.0).round() / 100.0);
    let mut kit: Vec<String> = Vec::new();
    let mut add_kit = |c: i32| {
        if let Some(k) = b.champ_keys.get(&c) {
            if !kit.contains(k) {
                kit.push(k.clone());
            }
        }
    };
    for p in advice.picks.iter().take(3) {
        add_kit(p.champion_id);
    }
    if ctx.my_champ > 0 {
        add_kit(ctx.my_champ);
    }
    for e in &ctx.enemies {
        add_kit(e.champ);
    }
    let mut out = json!({
        "my_role": ctx.my_role.map(Role::as_str),
        "my_champion": (ctx.my_champ > 0).then(|| b.name(ctx.my_champ)),
        "allies": ctx.allies.iter().map(|a| json!({"champion": b.name(a.champ), "role": a.role.as_str()})).collect::<Vec<_>>(),
        "enemies": ctx.enemies.iter().map(|e| json!({"champion": b.name(e.champ), "role": e.role.as_str(), "prob": prob(e.champ)})).collect::<Vec<_>>(),
        "bans": v.my_bans.iter().chain(&v.their_bans).filter(|c| **c > 0).map(|c| b.name(*c)).collect::<Vec<_>>(),
        "picks": advice.picks.iter().take(6).map(|p| json!({
            "champion": p.champion_name, "role": p.role, "delta_wp": r1(p.delta_wp), "sample": p.sample_size, "reason": p.reason,
        })).collect::<Vec<_>>(),
        "ban_suggestions": advice.bans.iter().take(3).map(|p| json!({
            "champion": p.champion_name, "role": p.role, "threat_pp": r1(p.delta_wp), "reason": p.reason,
        })).collect::<Vec<_>>(),
    });
    let enemy_ids: Vec<i32> = ctx.enemies.iter().map(|s| s.champ).collect();
    let flags = crate::comp::enemy_flags(b, &enemy_ids);
    if !flags.is_empty() {
        out["enemy_comp_flags"] = json!(flags.iter().map(|f| crate::comp::label(f)).collect::<Vec<_>>());
        if let Some(p) = advice.loadout.as_ref().and_then(|l| l.picks.iter().find(|p| p.kind == "vs_comp")) {
            out["vs_comp_items"] = json!({"items": p.label, "wpa_pp": r1(p.wpa), "games": p.games});
        }
    }
    if let Some(c) = &advice.comp {
        let side = |t: &crate::teamcomp::TeamCompView| {
            json!({
                "members": t.members.iter().map(|m| json!({
                    "champion": b.name(m.champion_id), "role": m.role, "damage": m.dmg_class,
                    "ranged": m.ranged, "scaling_pp": m.scaling_pp,
                })).collect::<Vec<_>>(),
                "count": {"AD": t.ad, "AP": t.ap, "mixed": t.mixed, "ranged": t.ranged},
                "avg_scaling_pp": t.scaling_pp,
                "open_roles": t.open_roles,
            })
        };
        out["draft_edge"] = json!(c.edge.iter().map(|e| (e.kind.clone(), json!(e.pp))).collect::<serde_json::Map<_, _>>());
        out["team_comp"] = json!({
            "ours": side(&c.ours), "theirs": side(&c.theirs), "data_notes": c.notes, "needs": c.needs,
        });
    }
    let lanes: Vec<_> = advice
        .lanes
        .iter()
        .filter(|l| l.ours != 0 || l.theirs != 0)
        .map(|l| {
            json!({
                "role": l.role,
                "ours": (l.ours != 0).then(|| b.name(l.ours)),
                "theirs": (l.theirs != 0).then(|| b.name(l.theirs)),
                "gold_diff_15": l.forecast.as_ref().map(|f| f.gd15),
                "cs_diff_15": l.forecast.as_ref().map(|f| f.csd15),
                "ahead_at_15_pct": l.forecast.as_ref().map(|f| (f.ahead15 * 100.0).round()),
                "matchup_games": l.forecast.as_ref().map(|f| f.games),
                "ours_econ_snowball_pp": l.ours_econ,
                "theirs_econ_snowball_pp": l.theirs_econ,
            })
        })
        .collect();
    if !lanes.is_empty() {
        out["lanes"] = json!(lanes);
    }
    if let Some(c) = &advice.curve {
        out["power_curve"] = json!({
            "minutes": c.labels,
            "our_win_pct": c.ours.iter().map(|p| (p * 100.0).round()).collect::<Vec<_>>(),
            "read": c.note,
        });
    }
    if let Some(d) = &advice.duo {
        out["duo"] = json!({
            "role": d.role,
            "champion": (d.champion_id > 0).then(|| b.name(d.champion_id)),
            "locked": d.locked,
            "pairs": d.pairs.iter().map(|p| json!({
                "me": b.name(p.me_champion_id), "duo": b.name(p.duo_champion_id),
                "delta_wp": r1(p.delta_wp), "synergy_pp": r1(p.synergy_pp),
            })).collect::<Vec<_>>(),
            "swap": d.swap,
        });
    }
    out[KIT_KEYS] = json!(kit);
    out[DDV] = json!(b.ddragon_version);
    out
}

pub fn request_body(ctx: &Value, history: &[ChatTurn], question: &str) -> Value {
    let mut messages = Vec::new();
    let start = history.len().saturating_sub(MAX_HISTORY);
    for t in &history[start..] {
        messages.push(json!({"role": "user", "content": t.question}));
        messages.push(json!({"role": "assistant", "content": t.answer}));
    }
    let q = if question.trim().is_empty() { WHY_QUESTION } else { question.trim() };
    messages.push(json!({"role": "user", "content": format!("Current draft (JSON):\n{ctx}\n\nQuestion: {q}")}));
    json!({
        "model": crate::tips::MODEL,
        "max_tokens": crate::summary::MAX_TOKENS,
        "output_config": { "effort": "medium" },
        "system": [{ "type": "text", "text": SYSTEM_PROMPT, "cache_control": { "type": "ephemeral" } }],
        "messages": messages,
    })
}

pub fn parse_response(v: &Value) -> Result<String, String> {
    if let Some(err) = v.get("error") {
        return Err(err.get("message").and_then(Value::as_str).unwrap_or("API error").to_string());
    }
    if v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err("the model declined to answer".into());
    }
    let text = v
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string();
    let cut = v.get("stop_reason").and_then(Value::as_str) == Some("max_tokens");
    match (text.is_empty(), cut) {
        (true, true) => Err("the answer ran out of room; ask again".into()),
        (true, false) => Err("empty answer".into()),
        (false, true) => Ok(format!("{text} …")),
        (false, false) => Ok(text),
    }
}

pub async fn ask(key: &str, ctx: &Value, history: &[ChatTurn], question: &str) -> Result<String, String> {
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = http
        .post(API_URL)
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .json(&request_body(ctx, history, question))
        .send()
        .await
        .map_err(|e| format!("offline or unreachable: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.map_err(|e| format!("bad response ({status}): {e}"))?;
    if !status.is_success() && v.get("error").is_none() {
        return Err(format!("HTTP {status}"));
    }
    if let Some(u) = v.get("usage") {
        log::info!(
            "chat: in {} (cache read {}, write {}), out {}",
            u["input_tokens"], u["cache_read_input_tokens"], u["cache_creation_input_tokens"], u["output_tokens"]
        );
    }
    parse_response(&v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_then_current_question() {
        let h: Vec<ChatTurn> = (0..8).map(|i| ChatTurn { question: format!("q{i}"), answer: format!("a{i}") }).collect();
        let body = request_body(&json!({"picks": []}), &h, "");
        let m = body["messages"].as_array().unwrap();
        assert_eq!(m.len(), MAX_HISTORY * 2 + 1);
        assert_eq!(m[0]["content"], "q2");
        let last = m.last().unwrap()["content"].as_str().unwrap();
        assert!(last.contains("Current draft") && last.contains("top 3 pick"));
        assert_eq!(m.last().unwrap()["role"], "user");
    }

    #[test]
    fn comp_lines() {
        let l = parse_comp("**Our win condition:** Teamfight at drakes.

- Cover: magic resist.
loose line");
        assert_eq!(l[0], CompLine { label: "Our win condition".into(), text: "Teamfight at drakes.".into() });
        assert_eq!(l[1].label, "Cover");
        assert_eq!(l[2].label, "");
    }

    #[test]
    fn parses_and_caches() {
        let v = json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": " Ahri: fine. "}]});
        assert_eq!(parse_response(&v).unwrap(), "Ahri: fine.");
        assert!(parse_response(&json!({"content": []})).is_err());
        let cut = json!({"stop_reason": "max_tokens", "content": [{"type": "text", "text": "Ahri: fi"}]});
        assert_eq!(parse_response(&cut).unwrap(), "Ahri: fi …");
        assert!(parse_response(&json!({"stop_reason": "max_tokens", "content": []})).unwrap_err().contains("room"));
        assert!(SYSTEM_PROMPT.len() / 4 > 600, "system prompt must stay above the cache minimum");
    }
}
