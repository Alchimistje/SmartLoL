//! Optional Haiku summary for the post-game review (M4). Sends only numbers
//! plus champion and item names: no Riot IDs, no match id, nothing about
//! other players. Results are cached per match on disk, so each game costs at
//! most one call. Without a key or network the review shows numbers only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::review::ReviewGame;

pub const MODEL: &str = "claude-haiku-5-5";
/// Output limit per request. Thinking counts towards it, so it is far above the length of an answer.
pub const MAX_TOKENS: u32 = 6000;
const API_URL: &str = "https://api.anthropic.com/v1/messages";
const API_VERSION: &str = "2026-10-21";
pub const KEY_FILE: &str = "anthropic_api_key.txt";

/// Static instructions, cached (Haiku 5.5 caches prefixes from 512 tokens).
/// Keep this byte-stable: any change re-creates the cache entry.
pub const SYSTEM_PROMPT: &str = "\
You are a calm, practical League of Legends coach writing a very short post-game note for one player \
(\"me\") who sometimes plays with a duo partner (\"duo\"). The player reads it on a second monitor after \
the game, so it must be short, specific and kind.

You receive a JSON object with only aggregate numbers from one ranked game:
- result: \"win\" or \"loss\" for the player's team, and duration_min.
- draft: p_pre is the draft model's win probability for the player's team before the game (0-1). \
p_end is the in-game model's last value. Treat p_pre as context, never as an excuse.
- players: the champion, role, kills/deaths/assists and creep score for \"me\" and, if present, \"duo\".
- wp: the team's win probability per minute (0-1), from the in-game model.
- first_drop_min: the first minute the game clearly turned against the player's team, or null.
- swings: the minutes where that probability moved most, plus that first drop. delta_pp is the change in percentage points \
for the player's team (negative = it got worse). kills_us/kills_them are kills in that minute. objectives lists \
what each team took in that minute (towers, dragons, grubs, heralds, barons, inhibs, elder), from the player's side.
- items: for each completed item slot (0 = boots, 1-6 = nth legendary), the item the player bought, the minute, \
its win-probability added (wpa_pp, with games = sample size), and the best option for that slot by the same \
measure (best_item, best_wpa_pp, best_games). wpa is null when the sample was too small. Small samples \
(under ~100 games) and differences under ~1 percentage point are noise: do not build advice on them.

Write 1 to 3 focus points for the player's next games. Rules:
- Each point is one line starting with \"- \", at most 25 words, plain text, no markdown headers, no emojis.
- Base every point on the numbers given. Mention the minute or item when it helps. Do not invent events, \
timers, lane matchups, cooldowns or anything not in the data.
- When first_drop_min is set, look there first: what happened before a game went wrong teaches more than \
the last lost fight. Phrase it as something to check (\"could you have been there, or played it differently?\").
- Creep score alone is never a point.
- Focus on what the player (or the duo pair together) can control: deaths before objectives, item choices \
with a clear and well-sampled gap, converting a lead, playing for the next objective after a swing.
- Never blame teammates, never mention other players, and never judge the player as a person.
- If the game went well, one point may reinforce what worked.
- If the numbers show nothing actionable, write a single point saying so.
- Output only the focus point lines, nothing before or after them.

Example of the style (not of the content):
- The game turned at 14 min (0-3 in kills, dragon lost); check whether you could have been there or left earlier.
- Your second item matched the best option (+1.8 pp over 640 games); keep that build.
";

/// API key from `ANTHROPIC_API_KEY`, else the first line of `<config>/anthropic_api_key.txt`.
pub fn api_key(config_dir: &Path) -> Option<String> {
    std::env::var("ANTHROPIC_API_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string(config_dir.join(KEY_FILE)).ok())
        .map(|k| k.lines().next().unwrap_or_default().trim().to_string())
        .filter(|k| !k.is_empty())
}

/// One client for all Haiku calls, so the connection stays open between them.
pub fn http() -> &'static reqwest::Client {
    static HTTP: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    HTTP.get_or_init(|| reqwest::Client::builder().timeout(std::time::Duration::from_secs(60)).build().unwrap_or_default())
}

/// Answers per context, for a panel that shows only the newest one. The same context is asked
/// once, also while the answer is still on its way; a newer context drops the call before it.
pub struct Answers<T> {
    cells: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<tokio::sync::OnceCell<T>>>>,
    wanted: tokio::sync::watch::Sender<String>,
}

impl<T> Default for Answers<T> {
    fn default() -> Self {
        Self { cells: Default::default(), wanted: tokio::sync::watch::Sender::new(String::new()) }
    }
}

impl<T: Clone> Answers<T> {
    pub async fn get<F>(&self, key: &str, ask: impl FnOnce() -> F) -> Result<T, String>
    where
        F: std::future::Future<Output = Result<T, String>>,
    {
        self.wanted.send_replace(key.to_string());
        let mut wanted = self.wanted.subscribe();
        let cell = self.cells.lock().unwrap().entry(key.to_string()).or_default().clone();
        tokio::select! {
            biased;
            r = cell.get_or_try_init(ask) => r.cloned(),
            _ = wanted.wait_for(|k| k != key) => Err("the draft changed".into()),
        }
    }
}

/// The numbers sent to the model (also used as the cache key input).
pub fn payload(g: &ReviewGame) -> Value {
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    json!({
        "result": if g.game.win { "win" } else { "loss" },
        "duration_min": (g.game.duration_s as f64 / 60.0).round(),
        "draft": { "p_pre": g.game.p_pre.map(r2), "p_end": g.p_end.map(r2) },
        "players": g.game.players.iter().map(|p| json!({
            "who": p.owner, "champion": p.champion_name, "role": p.role,
            "kda": format!("{}/{}/{}", p.kills, p.deaths, p.assists), "cs": p.cs,
        })).collect::<Vec<_>>(),
        "wp": g.wp.iter().map(|p| r2(p[1])).collect::<Vec<_>>(),
        "first_drop_min": g.turn,
        "swings": g.swings.iter().map(|s| json!({
            "minute": s.minute, "delta_pp": r1(s.delta), "kills_us": s.kills_us, "kills_them": s.kills_them,
            "objectives": s.objectives.iter().map(|o| format!("{} {} x{}", if o.ours { "us" } else { "them" }, o.kind, o.count)).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "items": g.items.iter().map(|i| json!({
            "who": i.owner, "slot": i.slot, "item": i.item_name, "minute": r1(i.minute),
            "wpa_pp": i.wpa.map(r1), "games": i.games,
            "best_item": i.best_item_name, "best_wpa_pp": i.best_wpa.map(r1), "best_games": i.best_games,
        })).collect::<Vec<_>>(),
    })
}

pub fn request_body(g: &ReviewGame) -> Value {
    json!({
        "model": MODEL,
        "max_tokens": MAX_TOKENS,
        "output_config": { "effort": "low" },
        "system": [{ "type": "text", "text": SYSTEM_PROMPT, "cache_control": { "type": "ephemeral" } }],
        "messages": [{ "role": "user", "content": payload(g).to_string() }],
    })
}

/// Focus-point lines from the response, or an error to show (numbers stay visible either way).
pub fn parse_response(v: &Value) -> Result<Vec<String>, String> {
    if let Some(err) = v.get("error") {
        return Err(err.get("message").and_then(Value::as_str).unwrap_or("API error").to_string());
    }
    if v.get("stop_reason").and_then(Value::as_str) == Some("refusal") {
        return Err("the model declined to summarize this game".into());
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
    let lines: Vec<String> = text
        .lines()
        .map(|l| l.trim().trim_start_matches(['-', '*', '•']).trim().to_string())
        .filter(|l| !l.is_empty())
        .take(3)
        .collect();
    if lines.is_empty() { Err("empty summary".into()) } else { Ok(lines) }
}

pub struct SummaryCache {
    path: PathBuf,
}

impl SummaryCache {
    pub fn new(data_dir: &Path) -> Self {
        Self { path: data_dir.join("review_summaries.json") }
    }

    fn load(&self) -> HashMap<String, Vec<String>> {
        std::fs::read_to_string(&self.path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn get(&self, match_id: &str) -> Option<Vec<String>> {
        self.load().remove(match_id)
    }

    pub fn put(&self, match_id: &str, lines: &[String]) {
        let mut all = self.load();
        all.insert(match_id.to_string(), lines.to_vec());
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&self.path, serde_json::to_string(&all).unwrap_or_default());
    }
}

/// Call the Messages API once for this game.
pub async fn summarize(key: &str, g: &ReviewGame) -> Result<Vec<String>, String> {
    let resp = http()
        .post(API_URL)
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .json(&request_body(g))
        .send()
        .await
        .map_err(|e| format!("offline or unreachable: {e}"))?;
    let status = resp.status();
    let v: Value = resp.json().await.map_err(|e| format!("bad response ({status}): {e}"))?;
    if !status.is_success() && v.get("error").is_none() {
        return Err(format!("HTTP {status}"));
    }
    let lines = parse_response(&v)?;
    if let Some(u) = v.get("usage") {
        log::info!(
            "review summary: in {} (cache read {}, write {}), out {}",
            u["input_tokens"], u["cache_read_input_tokens"], u["cache_creation_input_tokens"], u["output_tokens"]
        );
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_text_and_refusal() {
        let ok = json!({"stop_reason": "end_turn", "content": [
            {"type": "thinking", "thinking": ""},
            {"type": "text", "text": "- First point.\n\n- Second point.\n- Third.\n- Fourth."}]});
        assert_eq!(parse_response(&ok).unwrap(), vec!["First point.", "Second point.", "Third."]);
        assert!(parse_response(&json!({"stop_reason": "refusal", "content": []})).is_err());
        assert!(parse_response(&json!({"type": "error", "error": {"message": "invalid x-api-key"}})).is_err());
    }

    #[tokio::test]
    async fn answers_are_asked_once_and_dropped_when_outdated() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let (a, asked, done) = (Answers::<u32>::default(), AtomicU32::new(0), AtomicU32::new(0));
        let ask = |ms: u64, v: u32| {
            let (asked, done) = (&asked, &done);
            move || async move {
                asked.fetch_add(1, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                done.fetch_add(1, Ordering::SeqCst);
                Ok::<u32, String>(v)
            }
        };
        let (x, y) = tokio::join!(a.get("one", ask(20, 1)), a.get("one", ask(20, 1)));
        assert_eq!((x, y), (Ok(1), Ok(1)));
        assert_eq!(asked.load(Ordering::SeqCst), 1, "same context: one call");
        let (old, new) = tokio::join!(a.get("two", ask(60_000, 2)), a.get("three", ask(5, 3)));
        assert!(old.is_err() && new == Ok(3), "a newer context drops the call before it");
        assert_eq!(done.load(Ordering::SeqCst), 2);
        assert_eq!(a.get("one", ask(5, 9)).await, Ok(1), "kept");
        assert!(a.get("four", || async { Err::<u32, _>("offline".to_string()) }).await.is_err());
        assert_eq!(a.get("four", ask(1, 4)).await, Ok(4), "a failure is not kept");
    }

    #[test]
    fn system_prompt_is_long_enough_to_cache() {
        // ~4 chars per token; Haiku 5.5's minimum cacheable prefix is 512 tokens.
        assert!(SYSTEM_PROMPT.len() / 4 > 600, "{}", SYSTEM_PROMPT.len());
    }
}
