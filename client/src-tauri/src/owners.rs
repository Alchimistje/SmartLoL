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
/// Empty when the profile holds none; `None` when it can't be read, which says nothing about them.
pub fn plant_accounts(profile: &Path) -> Option<Vec<(String, String)>> {
    let db = Connection::open_with_flags(profile, OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    let v: String = match db.query_row("SELECT value FROM meta WHERE key = 'accounts'", [], |r| r.get(0)) {
        Ok(v) => v,
        Err(rusqlite::Error::QueryReturnedNoRows) => return Some(Vec::new()),
        Err(_) => return None,
    };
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
}

/// The plant's accounts from the profile share, else from the last local copy. A share that can be
/// read but has no profile yet belongs to a new plant: no accounts. `None` = no way to tell.
pub fn share_accounts(share: &Path, local_copy: &Path) -> Option<Vec<(String, String)>> {
    let file = share.join("profile.sqlite");
    let missing = std::fs::metadata(&file).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if missing && std::fs::read_dir(share).is_ok() {
        return Some(Vec::new());
    }
    plant_accounts(&file).or_else(|| plant_accounts(local_copy))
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

/// What to write to the plant after an edit in Settings: its list with this edit applied. Another
/// PC can know accounts this one doesn't, and those must stay: the plant stops tracking whatever
/// is not in the list. `current` = the plant's list, `None` when there is none yet.
pub fn apply_edit(old: &Accounts, new: &Accounts, plant: &[(String, String)], current: Option<Accounts>) -> Result<Accounts, String> {
    let theirs = to_plant_frame(new, plant)?;
    let Some(current) = current else { return Ok(theirs) };
    // The old list the same way round as the new one.
    let was = if theirs == *new { old.clone() } else { Accounts { me: old.duo.clone(), duo: old.me.clone() } };
    let edit = |now: Vec<String>, was: &[String], new: &[String]| -> Vec<String> {
        let (was, wanted) = (keys(was), keys(new));
        let mut out: Vec<String> = now.into_iter().filter(|a| wanted.contains(&key(a)) || !was.contains(&key(a))).collect();
        let have = keys(&out);
        out.extend(new.iter().filter(|a| !have.contains(&key(a))).cloned());
        out
    };
    // An account moved to the other side must not stay behind on this one.
    let (new_me, new_duo) = (keys(&theirs.me), keys(&theirs.duo));
    let mut me = edit(current.me, &was.me, &theirs.me);
    let mut duo = edit(current.duo, &was.duo, &theirs.duo);
    me.retain(|a| !new_duo.contains(&key(a)));
    duo.retain(|a| !new_me.contains(&key(a)));
    Ok(Accounts { me, duo })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_leaves_accounts_only_another_pc_knows() {
        let plant = vec![("me".into(), "a#1".into()), ("me".into(), "home#1".into()), ("duo".into(), "d#1".into())];
        let on_plant = || Some(acc(&["A#1@euw1", "Home#1@euw1"], &["D#1@euw1"]));
        // Added here: Home, which this PC doesn't list, stays.
        let w = apply_edit(&acc(&["a#1"], &["d#1"]), &acc(&["a#1", "New#1"], &["d#1"]), &plant, on_plant()).unwrap();
        assert_eq!(w, acc(&["A#1@euw1", "Home#1@euw1", "New#1"], &["D#1@euw1"]));
        // Removed here: gone. Another duo: replaced.
        let w = apply_edit(&acc(&["a#1", "home#1"], &["d#1"]), &acc(&["a#1"], &["E#1"]), &plant, on_plant()).unwrap();
        assert_eq!(w, acc(&["A#1@euw1"], &["E#1"]));
        // From my duo's PC, where the sides are the other way round and only one of mine is known.
        let w = apply_edit(&acc(&["d#1"], &["a#1"]), &acc(&["d#1", "D2#1"], &["a#1"]), &plant, on_plant()).unwrap();
        assert_eq!(w, acc(&["A#1@euw1", "Home#1@euw1"], &["D#1@euw1", "D2#1"]));
        // Moved to the other side.
        let w = apply_edit(&acc(&["a#1", "home#1"], &["d#1"]), &acc(&["a#1"], &["d#1", "home#1"]), &plant, on_plant()).unwrap();
        assert_eq!(w, acc(&["A#1@euw1"], &["D#1@euw1", "home#1"]));
        assert_eq!(apply_edit(&acc(&[], &[]), &acc(&["a#1"], &[]), &[], None).unwrap(), acc(&["a#1"], &[]));
    }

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
    fn an_unreadable_profile_is_not_a_new_plant() {
        let dir = std::env::temp_dir().join(format!("smartlol-owners-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let local = dir.join("local.sqlite");
        assert_eq!(share_accounts(&dir, &local), None, "no share, no copy: unknown");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(share_accounts(&dir, &local), Some(vec![]), "an empty share: a new plant");
        let db = Connection::open(&local).unwrap();
        db.execute_batch(
            r#"CREATE TABLE meta (key TEXT, value TEXT);
               INSERT INTO meta VALUES ('accounts', '[{"owner":"me","riot_id":"Owner#EUW@euw1"}]');"#,
        )
        .unwrap();
        drop(db);
        std::fs::write(dir.join("profile.sqlite"), b"half a file").unwrap();
        assert_eq!(share_accounts(&dir, &local), Some(vec![("me".into(), "owner#euw".into())]), "the local copy answers");
        let _ = std::fs::remove_dir_all(&dir);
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
