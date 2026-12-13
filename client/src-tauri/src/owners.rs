//! Whose point of view: the data plant builds the profile and review data with its own "me" and
//! "duo" (the accounts on the plant). Someone else using the same share, e.g. the duo on their own PC,
//! has those two the other way round in Settings. The accounts in Settings lead: when they match the
//! plant's accounts crossed over, "me" and "duo" are swapped as the data is loaded, and accounts are
//! written back to the plant in its own frame.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use crate::settings::Accounts;

/// "Name#TAG@euw1" -> "name#tag" (platform and case ignored).
pub fn key(spec: &str) -> String {
    spec.split('@').next().unwrap_or("").trim().to_lowercase()
}

/// The plant's accounts as recorded in `profile.sqlite` (meta "accounts"): (owner, key).
/// Empty when the file or the field is missing.
pub fn plant_accounts(profile: &Path) -> Vec<(String, String)> {
    let read = || -> Option<Vec<(String, String)>> {
        let db = Connection::open_with_flags(profile, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
        let v: String = db.query_row("SELECT value FROM meta WHERE key = 'accounts'", [], |r| r.get(0)).ok()?;
        let list: Vec<serde_json::Value> = serde_json::from_str(&v).ok()?;
        Some(
            list.iter()
                .filter_map(|a| {
                    let owner = a.get("owner")?.as_str()?.to_ascii_lowercase();
                    let id = a.get("riot_id")?.as_str()?;
                    Some((owner, key(id)))
                })
                .collect(),
        )
    };
    read().unwrap_or_default()
}

fn keys(list: &[String]) -> HashSet<String> {
    list.iter().map(|s| key(s)).filter(|k| !k.is_empty()).collect()
}

/// (matches the same way round, matches crossed over) between Settings and the plant.
fn overlap(local: &Accounts, plant: &[(String, String)]) -> (usize, usize) {
    let (me, duo) = (keys(&local.me), keys(&local.duo));
    let mut straight = 0;
    let mut crossed = 0;
    for (owner, k) in plant {
        match owner.as_str() {
            "me" if me.contains(k) => straight += 1,
            "me" if duo.contains(k) => crossed += 1,
            "duo" if duo.contains(k) => straight += 1,
            "duo" if me.contains(k) => crossed += 1,
            _ => {}
        }
    }
    (straight, crossed)
}

/// True when the plant's "me" is my duo per Settings (and the other way round).
pub fn crossed(local: &Accounts, plant: &[(String, String)]) -> bool {
    let (straight, crossed) = overlap(local, plant);
    crossed > straight
}

/// "me" <-> "duo"; anything else unchanged.
pub fn flip(owner: &str) -> String {
    match owner {
        "me" => "duo".into(),
        "duo" => "me".into(),
        o => o.into(),
    }
}

/// Settings accounts as the plant should store them (its own "me" first). Refuses when the plant
/// already has accounts and none of these match them: that would hand someone else's plant over.
pub fn to_plant_frame(local: &Accounts, plant: &[(String, String)]) -> Result<Accounts, String> {
    let (straight, crossed) = overlap(local, plant);
    if !plant.is_empty() && straight + crossed == 0 {
        return Err("none of these accounts are on the data plant yet, so they weren't sent to it (they're saved here). \
                    Add at least one account the plant already tracks, or ask whoever runs the plant to add them."
            .into());
    }
    Ok(if crossed > straight {
        Accounts { me: local.duo.clone(), duo: local.me.clone() }
    } else {
        local.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acc(me: &[&str], duo: &[&str]) -> Accounts {
        Accounts { me: me.iter().map(|s| s.to_string()).collect(), duo: duo.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn detects_the_duo_point_of_view() {
        let plant = vec![("me".into(), "owner#euw".into()), ("duo".into(), "friend#euw".into())];
        assert!(!crossed(&acc(&["Owner#EUW@euw1"], &["Friend#EUW"]), &plant));
        assert!(crossed(&acc(&["friend#euw@euw1"], &["Owner#EUW"]), &plant));
        assert!(crossed(&acc(&["Friend#EUW"], &[]), &plant), "one side is enough");
        assert!(!crossed(&acc(&[], &[]), &plant), "no Settings: the plant's view");
        assert!(!crossed(&acc(&["Other#1"], &[]), &[]), "no plant accounts recorded");
    }

    #[test]
    fn writes_accounts_in_the_plant_frame() {
        let plant = vec![("me".into(), "owner#euw".into()), ("duo".into(), "friend#euw".into())];
        let w = to_plant_frame(&acc(&["Friend#EUW@euw1", "FriendAlt#EUW@euw1"], &["Owner#EUW@euw1"]), &plant).unwrap();
        assert_eq!(w.me, vec!["Owner#EUW@euw1"]);
        assert_eq!(w.duo, vec!["Friend#EUW@euw1", "FriendAlt#EUW@euw1"]);
        assert!(to_plant_frame(&acc(&["Stranger#1"], &[]), &plant).is_err());
        assert!(to_plant_frame(&acc(&["New#1"], &["Duo#1"]), &[]).is_ok(), "a new plant takes anything");
    }

    #[test]
    fn swapping_a_profile_flips_every_owner() {
        use crate::bundle::{OwnGame, Profile};
        let mut p = Profile::default();
        p.avg_wr.insert("me".into(), 0.6);
        p.avg_wr.insert("duo".into(), 0.4);
        p.games = vec![OwnGame { owner: "me".into(), champion_id: 238, ..Default::default() }];
        p.swap_owners();
        assert_eq!(p.avg_wr["duo"], 0.6);
        assert_eq!(p.avg_wr["me"], 0.4);
        assert_eq!(p.games[0].owner, "duo");
    }
}
