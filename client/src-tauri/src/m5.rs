//! M5 views (docs/M5_PLAN.md): champion pools for me and my duo, patch
//! alerts for the champions we play, and a champion-only pre-game scout.
//! The scout uses bundle aggregates per champion only: no player names,
//! histories or anything else about other players.

use std::collections::HashSet;

use serde::Serialize;

use crate::bundle::{Bundle, Profile, Role};
use crate::ddragon::Names;
use crate::draft::DraftContext;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PoolPick {
    pub rank: u32,
    pub champion_id: i32,
    pub champion_name: String,
    /// "played" or "learn".
    pub kind: String,
    /// Win-probability points this pick adds to the pool's coverage.
    pub gain_wp: f64,
    /// Average value over lane opponents (points).
    pub blind_wp: f64,
    /// Most-picked lane opponents it answers better than the rest of the pool.
    pub covers: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RolePool {
    pub role: String,
    /// Champions I play in this role, in pick order (up to 3).
    pub picks: Vec<PoolPick>,
    /// "Worth learning": new champions for this role (usually one; more only
    /// when fewer than 2 are played and the plant fills the pool with new ones).
    pub learn: Vec<PoolPick>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OwnerPool {
    /// "me" or "duo".
    pub owner: String,
    pub roles: Vec<RolePool>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AlertLine {
    pub owner: String,
    pub champion_id: i32,
    pub champion_name: String,
    pub role: String,
    pub kind: String,
    /// "+1.8 pts" or "best core1: Kraken Slayer → Statikk Shiv".
    pub text: String,
    pub delta_wp: Option<f64>,
    pub games: u32,
    /// Raw options for `best_*` changes (item / rune / spell ids), so the UI can draw icons.
    pub old: String,
    pub new: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PatchAlerts {
    pub old_patch: String,
    /// The patch the banner belongs to (dismissed per patch).
    pub new_patch: String,
    pub lines: Vec<AlertLine>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ScoutChamp {
    pub champion_id: i32,
    pub champion_name: String,
    /// Role inferred from the bundle (lane position isn't known for enemies).
    pub role: String,
    /// Typical minute of the first completed legendary (item_wpa slot 1).
    pub first_item_min: Option<f64>,
    pub first_item_games: u32,
    /// Primary damage class from the champion's tags: AD, AP, tank or utility.
    pub damage: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DamageMix {
    pub ad: u32,
    pub ap: u32,
    pub tank: u32,
    pub utility: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Scout {
    pub enemies: Vec<ScoutChamp>,
    pub mix: DamageMix,
}

fn role_label(r: Role) -> String {
    r.as_str().to_string()
}

/// Pools for me then my duo, roles in the usual order.
pub fn pool_view(b: &Bundle, p: &Profile) -> Vec<OwnerPool> {
    let mut owners: Vec<String> = p.pool.iter().map(|r| r.owner.clone()).collect::<HashSet<_>>().into_iter().collect();
    owners.sort_by_key(|o| (o != "me", o.clone()));
    owners
        .into_iter()
        .map(|owner| OwnerPool {
            roles: Role::ALL
                .iter()
                .filter_map(|&role| {
                    let mut picks: Vec<PoolPick> = p
                        .pool
                        .iter()
                        .filter(|r| r.owner == owner && r.role == role)
                        .map(|r| PoolPick {
                            rank: r.rank,
                            champion_id: r.champion_id,
                            champion_name: b.name(r.champion_id),
                            kind: r.kind.clone(),
                            gain_wp: r.gain_wp,
                            blind_wp: r.blind_wp,
                            covers: r.covers.iter().map(|&c| b.name(c)).collect(),
                        })
                        .collect();
                    picks.sort_by_key(|x| x.rank);
                    let (learn, played): (Vec<_>, Vec<_>) = picks.into_iter().partition(|x| x.kind == "learn");
                    (!(played.is_empty() && learn.is_empty())).then(|| RolePool { role: role_label(role), picks: played, learn })
                })
                .collect(),
            owner,
        })
        .collect()
}

/// Alerts for the newest patch in the profile, me first, biggest moves first.
pub fn patch_alerts(b: &Bundle, names: &Names, p: &Profile) -> Option<PatchAlerts> {
    let new_patch = p.alerts.iter().map(|a| a.new_patch.clone()).max_by(|x, y| patch_cmp(x, y))?;
    let rows: Vec<_> = p.alerts.iter().filter(|a| a.new_patch == new_patch).collect();
    let old_patch = rows.first().map(|a| a.old_patch.clone()).unwrap_or_default();
    let mut lines: Vec<AlertLine> = rows
        .iter()
        .map(|a| {
            let text = match a.kind.strip_prefix("best_") {
                Some(kind) => format!("best {kind}: {} → {}", names.label(kind, &a.old), names.label(kind, &a.new)),
                None => match a.delta_wp {
                    Some(d) => format!("{}{d:.1} pts", if d >= 0.0 { "+" } else { "" }),
                    None => a.kind.clone(),
                },
            };
            AlertLine {
                owner: a.owner.clone(),
                champion_id: a.champion_id,
                champion_name: b.name(a.champion_id),
                role: role_label(a.role),
                kind: a.kind.clone(),
                text,
                delta_wp: a.delta_wp,
                games: a.games,
                old: a.old.clone(),
                new: a.new.clone(),
            }
        })
        .collect();
    lines.sort_by(|x, y| {
        (x.owner != "me")
            .cmp(&(y.owner != "me"))
            .then(x.champion_name.cmp(&y.champion_name))
            .then((x.kind != "strength").cmp(&(y.kind != "strength")))
    });
    Some(PatchAlerts { old_patch, new_patch, lines })
}

/// "16.9" < "16.10".
fn patch_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| s.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    key(a).cmp(&key(b))
}

/// Primary damage class from Data Dragon tags.
pub fn damage_class(tags: &[String]) -> &'static str {
    let has = |t: &str| tags.iter().any(|x| x.eq_ignore_ascii_case(t));
    if has("Mage") {
        "AP"
    } else if has("Marksman") || has("Assassin") || has("Fighter") {
        "AD"
    } else if has("Tank") {
        "tank"
    } else if has("Support") {
        "utility"
    } else {
        "AD"
    }
}

/// Typical first-legendary minute: games-weighted `avg_minute` over item_wpa slot 1.
pub fn first_item_minute(b: &Bundle, champ: i32, role: Role) -> Option<(f64, u32)> {
    let rows = b.item_wpa.get(&(champ, role)).or_else(|| b.main_role(champ).and_then(|r| b.item_wpa.get(&(champ, r))))?;
    let (sum, n) = rows
        .iter()
        .filter(|r| r.slot == 1 && r.games > 0 && r.avg_minute > 0.0)
        .fold((0.0, 0u32), |(s, n), r| (s + r.avg_minute * r.games as f64, n + r.games));
    (n > 0).then(|| (sum / n as f64, n))
}

/// Scout for the revealed enemy champions (None before any is revealed).
pub fn scout(b: &Bundle, ctx: &DraftContext) -> Option<Scout> {
    if ctx.enemies.is_empty() {
        return None;
    }
    let mut out = Scout::default();
    for s in &ctx.enemies {
        let by_tag = damage_class(b.tags.get(&s.champ).map(Vec::as_slice).unwrap_or_default());
        match by_tag {
            "AP" => out.mix.ap += 1,
            "tank" => out.mix.tank += 1,
            "utility" => out.mix.utility += 1,
            _ => out.mix.ad += 1,
        }
        // What the champion really deals where it was measured: Miss Fortune is tagged a mage.
        let measured = b.profiles.contains_key(&(s.champ, s.role));
        let damage = if measured { crate::teamcomp::profile(b, s.champ, s.role).dmg_class } else { by_tag.to_string() };
        let first = first_item_minute(b, s.champ, s.role);
        out.enemies.push(ScoutChamp {
            champion_id: s.champ,
            champion_name: b.name(s.champ),
            role: role_label(s.role),
            first_item_min: first.map(|f| f.0),
            first_item_games: first.map(|f| f.1).unwrap_or(0),
            damage,
        });
    }
    let order = |r: &str| Role::parse(r).map(|r| Role::ALL.iter().position(|x| *x == r).unwrap_or(9)).unwrap_or(9);
    out.enemies.sort_by_key(|e| order(&e.role));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_classes() {
        let t = |s: &str| s.split(',').map(String::from).collect::<Vec<_>>();
        assert_eq!(damage_class(&t("Mage,Assassin")), "AP");
        assert_eq!(damage_class(&t("Marksman")), "AD");
        assert_eq!(damage_class(&t("Fighter,Tank")), "AD");
        assert_eq!(damage_class(&t("Tank,Support")), "tank");
        assert_eq!(damage_class(&t("Support")), "utility");
        assert_eq!(damage_class(&[]), "AD");
    }

    #[test]
    fn patch_order() {
        assert_eq!(patch_cmp("16.9", "16.10"), std::cmp::Ordering::Less);
        assert_eq!(patch_cmp("17.1", "16.24"), std::cmp::Ordering::Greater);
    }
}
