//! Stats bundle boundary.
//!
//! M1 produces a per-patch SQLite "stats bundle" (plus ONNX models) on the NAS
//! share. The client will load it through [`StatsProvider`]. Until M1 fixes the
//! schema, [`MockStats`] returns fixed placeholder numbers so the UI can be
//! built. Every number carries its sample size (GOALS: "every number on screen
//! shows its sample size").

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::lcu::model::{ChampSelectView, LiveGameView};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BundleInfo {
    pub source: String,
    pub patch: String,
    pub is_mock: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChampSuggestion {
    pub champion_id: i32,
    pub champion_name: String,
    /// Change in predicted win probability, in percentage points.
    pub delta_wp: f64,
    pub sample_size: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Loadout {
    pub champion_id: i32,
    pub keystone: String,
    pub secondary_tree: String,
    pub summoners: [String; 2],
    pub starting_items: Vec<String>,
    pub core_items: Vec<String>,
    pub skill_order: String,
    pub wpa: f64,
    pub sample_size: u32,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemSuggestion {
    pub item_id: i32,
    pub item_name: String,
    pub wpa: f64,
    pub sample_size: u32,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DraftAdvice {
    pub picks: Vec<ChampSuggestion>,
    pub bans: Vec<ChampSuggestion>,
    pub loadout: Option<Loadout>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveAdvice {
    pub next_items: Vec<ItemSuggestion>,
    /// Short, neutral focus prompts (never play calls).
    pub focus: Vec<String>,
}

/// What the client needs from a stats bundle. Implementations must be cheap:
/// called on every champ-select event (target < 300 ms end to end).
pub trait StatsProvider: Send + Sync {
    fn info(&self) -> BundleInfo;
    fn draft_advice(&self, cs: &ChampSelectView) -> DraftAdvice;
    fn live_advice(&self, game: &LiveGameView) -> LiveAdvice;
}

/// Find the newest bundle file in `dir` (`*.sqlite`), if any. The reader itself
/// arrives with M1; for now this only reports what would be loaded.
pub fn find_bundle(dir: &Path) -> Option<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "sqlite"))
        .collect();
    files.sort();
    files.pop()
}

pub struct MockStats {
    pub bundle_dir: String,
}

const MOCK_POOL: &[(i32, &str)] = &[
    (86, "Garen"),
    (99, "Lux"),
    (222, "Jinx"),
    (64, "Lee Sin"),
    (412, "Thresh"),
    (157, "Yasuo"),
    (238, "Zed"),
    (51, "Caitlyn"),
    (25, "Morgana"),
    (122, "Darius"),
];

impl StatsProvider for MockStats {
    fn info(&self) -> BundleInfo {
        BundleInfo {
            source: format!("mock (bundle dir: {})", self.bundle_dir),
            patch: "-".into(),
            is_mock: true,
        }
    }

    fn draft_advice(&self, cs: &ChampSelectView) -> DraftAdvice {
        let taken: Vec<i32> = cs
            .my_team
            .iter()
            .chain(cs.their_team.iter())
            .map(|s| s.champion_id)
            .chain(cs.my_bans.iter().copied())
            .chain(cs.their_bans.iter().copied())
            .collect();
        let free = MOCK_POOL.iter().filter(|(id, _)| !taken.contains(id));
        let picks: Vec<_> = free
            .clone()
            .take(3)
            .enumerate()
            .map(|(i, (id, name))| ChampSuggestion {
                champion_id: *id,
                champion_name: name.to_string(),
                delta_wp: 2.4 - i as f64 * 0.7,
                sample_size: 4200 - i as u32 * 900,
                reason: "placeholder (mock data)".into(),
            })
            .collect();
        let bans = free
            .skip(3)
            .take(3)
            .enumerate()
            .map(|(i, (id, name))| ChampSuggestion {
                champion_id: *id,
                champion_name: name.to_string(),
                delta_wp: 1.8 - i as f64 * 0.4,
                sample_size: 9000 - i as u32 * 1500,
                reason: "placeholder (mock data)".into(),
            })
            .collect();
        let me = cs.my_team.iter().find(|s| s.is_me);
        let loadout = me.and_then(|s| {
            let champ = if s.champion_id > 0 { s.champion_id } else { s.hover_champion_id };
            (champ > 0).then(|| Loadout {
                champion_id: champ,
                keystone: "Conqueror".into(),
                secondary_tree: "Resolve".into(),
                summoners: ["Flash".into(), "Teleport".into()],
                starting_items: vec!["Doran's Blade".into(), "Health Potion".into()],
                core_items: vec!["Item A".into(), "Item B".into(), "Item C".into()],
                skill_order: "Q > E > W".into(),
                wpa: 1.2,
                sample_size: 1830,
            })
        });
        DraftAdvice { picks, bans, loadout }
    }

    fn live_advice(&self, game: &LiveGameView) -> LiveAdvice {
        let mut focus = Vec::new();
        if let Some(me) = game.allies.iter().find(|p| p.is_me) {
            if me.deaths >= 3 {
                focus.push("Deaths are stacking. Breathe, reset, play the next wave safe.".into());
            }
        }
        if game.i_am_dead {
            focus.push("Dead: good moment to check the next item.".into());
        }
        LiveAdvice {
            next_items: vec![
                ItemSuggestion {
                    item_id: 0,
                    item_name: "Next item (mock)".into(),
                    wpa: 0.9,
                    sample_size: 2400,
                    reason: "placeholder (mock data)".into(),
                },
                ItemSuggestion {
                    item_id: 0,
                    item_name: "Alternative (mock)".into(),
                    wpa: 0.4,
                    sample_size: 1100,
                    reason: "placeholder (mock data)".into(),
                },
            ],
            focus,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::model::SlotView;

    #[test]
    fn mock_excludes_taken_champions() {
        let cs = ChampSelectView {
            my_team: vec![SlotView { cell_id: 0, champion_id: 86, is_me: true, ..Default::default() }],
            their_bans: vec![99],
            ..Default::default()
        };
        let a = MockStats { bundle_dir: String::new() }.draft_advice(&cs);
        assert_eq!(a.picks.len(), 3);
        assert!(a.picks.iter().chain(a.bans.iter()).all(|s| s.champion_id != 86 && s.champion_id != 99));
        assert!(a.picks.iter().all(|s| s.sample_size > 0));
        assert_eq!(a.loadout.unwrap().champion_id, 86);
    }
}
