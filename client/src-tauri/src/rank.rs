//! My own ranked standing, read from the League client
//! (`/lol-ranked/v1/current-ranked-stats`, official LCU API, logged-in account only).

use serde::{Deserialize, Serialize};

pub const PATH: &str = "/lol-ranked/v1/current-ranked-stats";

/// Ranked stats for another account by PUUID (used only for my duo).
pub fn path_for(puuid: &str) -> String {
    format!("/lol-ranked/v1/ranked-stats/{puuid}")
}

/// Solo/Duo standing of me or my duo.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OwnerRank {
    /// "me" or "duo".
    pub owner: String,
    pub riot_id: String,
    /// `None` when unranked in Solo/Duo.
    pub solo: Option<QueueRank>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct QueueRank {
    /// "solo" or "flex".
    pub queue: String,
    /// "EMERALD", or "" when unranked.
    pub tier: String,
    /// "II"; "NA" or "" for Master and up / unranked.
    pub division: String,
    pub lp: i32,
    pub wins: u32,
    pub losses: u32,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Entry {
    queue_type: String,
    tier: String,
    division: String,
    league_points: i32,
    wins: u32,
    losses: u32,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Stats {
    queues: Vec<Entry>,
}

/// Solo then flex; queues without a tier and without games are left out.
pub fn parse(v: serde_json::Value) -> Vec<QueueRank> {
    let s: Stats = serde_json::from_value(v).unwrap_or_default();
    let mut out = Vec::new();
    for (qt, name) in [("RANKED_SOLO_5x5", "solo"), ("RANKED_FLEX_SR", "flex")] {
        let Some(e) = s.queues.iter().find(|e| e.queue_type == qt) else { continue };
        let tier = if e.tier == "NONE" { String::new() } else { e.tier.clone() };
        if tier.is_empty() && e.wins + e.losses == 0 {
            continue;
        }
        let division = if e.division == "NA" { String::new() } else { e.division.clone() };
        out.push(QueueRank {
            queue: name.into(),
            tier,
            division,
            lp: e.league_points,
            wins: e.wins,
            losses: e.losses,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_solo_and_flex() {
        let v = serde_json::json!({"queues": [
            {"queueType": "RANKED_FLEX_SR", "tier": "PLATINUM", "division": "I", "leaguePoints": 50, "wins": 3, "losses": 2},
            {"queueType": "RANKED_SOLO_5x5", "tier": "EMERALD", "division": "II", "leaguePoints": 24, "wins": 85, "losses": 86},
            {"queueType": "RANKED_TFT", "tier": "GOLD", "division": "IV", "leaguePoints": 0, "wins": 1, "losses": 0},
            {"queueType": "CHERRY", "tier": "NONE", "division": "NA", "leaguePoints": 0, "wins": 0, "losses": 0}
        ]});
        let r = parse(v);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].queue, "solo");
        assert_eq!((r[0].tier.as_str(), r[0].division.as_str(), r[0].lp), ("EMERALD", "II", 24));
        assert_eq!(r[1].queue, "flex");
        assert!(parse(serde_json::json!({})).is_empty());
    }
}
