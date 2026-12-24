//! Copy the stats bundle and the profile from the NAS share to the app data
//! dir. SQLite fails over SMB ("unable to open database file"), so we always
//! open local copies. Works offline with the last copy.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

/// `latest.json` written by the plant next to the bundles.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Latest {
    pub patch: String,
    pub file: String,
    pub built_ts: i64,
    #[serde(default)]
    pub games: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Synced {
    pub path: PathBuf,
    /// True when a new copy was made in this call.
    pub changed: bool,
}

/// Why `<share>/latest.json` can't be read, in words for the user; `None` when it can.
pub fn share_problem(share_dir: &Path) -> Option<String> {
    let shown = share_dir.display();
    match fs::metadata(share_dir.join("latest.json")) {
        Ok(_) => None,
        Err(e) => Some(match e.kind() {
            io::ErrorKind::PermissionDenied => format!(
                "Windows has no login for {shown}. Open that folder once in File Explorer, sign in with your NAS \
                 account and tick \"Remember my credentials\"."
            ),
            io::ErrorKind::NotFound if fs::metadata(share_dir).is_ok() => {
                format!("{shown} has no latest.json yet: the plant hasn't built a stats bundle there.")
            }
            _ => format!("Can't reach {shown} ({e}). Check that the NAS is on and this PC is connected to it (Tailscale), and that the path in Settings is right."),
        }),
    }
}

/// A plain file name, no directories (latest.json comes from the share).
fn safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['/', '\\', ':'])
        && name != "."
        && name != ".."
        && name.ends_with(".sqlite")
}

fn copy_atomic(src: &Path, dst: &Path) -> io::Result<()> {
    let tmp = dst.with_extension("sqlite.part");
    fs::copy(src, &tmp)?;
    fs::rename(&tmp, dst)
}

/// Sync `<share>/latest.json` + bundle into `local_dir`. Re-copies when
/// `built_ts` changes. Falls back to the last local copy when the share is
/// unreachable. `Ok(None)` = nothing available at all.
pub fn sync_bundle(share_dir: &Path, local_dir: &Path) -> io::Result<Option<Synced>> {
    fs::create_dir_all(local_dir)?;
    let local_latest_path = local_dir.join("latest.json");
    let local_latest: Option<Latest> = fs::read_to_string(&local_latest_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(|l: &Latest| safe_file_name(&l.file));

    let remote: Option<Latest> = match fs::read_to_string(share_dir.join("latest.json")) {
        Ok(s) => match serde_json::from_str::<Latest>(&s) {
            Ok(l) if safe_file_name(&l.file) => Some(l),
            Ok(l) => {
                log::warn!("bundle: share latest.json names an unsafe file {:?}", l.file);
                None
            }
            Err(e) => {
                log::warn!("bundle: share latest.json unreadable as JSON: {e}");
                None
            }
        },
        Err(e) => {
            log::warn!("bundle: can't read share latest.json: {e}");
            None
        }
    };

    if let Some(remote) = remote {
        let dst = local_dir.join(&remote.file);
        let up_to_date = local_latest.as_ref().map(|l| l.built_ts == remote.built_ts && l.file == remote.file).unwrap_or(false)
            && dst.exists();
        if up_to_date {
            return Ok(Some(Synced { path: dst, changed: false }));
        }
        log::info!(
            "bundle: copying {} built {} ({} games; had {})",
            remote.file,
            remote.built_ts,
            remote.games,
            local_latest.as_ref().map(|l| l.built_ts.to_string()).unwrap_or_else(|| "none".into())
        );
        match copy_atomic(&share_dir.join(&remote.file), &dst) {
            Ok(()) => {
                fs::write(&local_latest_path, serde_json::to_string(&remote)?)?;
                return Ok(Some(Synced { path: dst, changed: true }));
            }
            Err(e) => log::warn!("bundle copy failed: {e}"),
        }
    }
    Ok(local_bundle(local_dir))
}

/// The bundle already on this PC: the one `latest.json` names, else the newest file.
pub fn local_bundle(local_dir: &Path) -> Option<Synced> {
    let named = fs::read_to_string(local_dir.join("latest.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<Latest>(&s).ok())
        .filter(|l| safe_file_name(&l.file))
        .map(|l| local_dir.join(l.file))
        .filter(|p| p.exists());
    let newest = || {
        fs::read_dir(local_dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "sqlite"))
            .max_by_key(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
    };
    named.or_else(newest).map(|path| Synced { path, changed: false })
}

/// Once `keep` opened fine: remove older bundles and half-finished copies.
pub fn remove_old_bundles(local_dir: &Path, keep: &Path) {
    for e in fs::read_dir(local_dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p != keep && p.extension().is_some_and(|x| x == "sqlite" || x == "part") {
            let _ = fs::remove_file(p);
        }
    }
}

/// A bundle that doesn't open: drop it, so the next sync copies it again instead of
/// finding it "up to date".
pub fn forget_bundle(local_dir: &Path, bad: &Path) {
    let _ = fs::remove_file(local_dir.join("latest.json"));
    let _ = fs::remove_file(bad);
}

/// Size + mtime of the remote profile, used as its version stamp.
fn stamp(p: &Path) -> Option<String> {
    let m = fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}:{}", m.len(), t))
}

/// Sync `<share>/profile.sqlite` into `local_dir/profile.sqlite`.
pub fn sync_profile(share_dir: &Path, local_dir: &Path) -> io::Result<Option<Synced>> {
    sync_file(share_dir, local_dir, "profile.sqlite")
}

/// Sync `<share>/review.sqlite` (M4 post-game review) into `local_dir`.
pub fn sync_review(share_dir: &Path, local_dir: &Path) -> io::Result<Option<Synced>> {
    sync_file(share_dir, local_dir, "review.sqlite")
}

/// The copy of a fixed-name file already on this PC.
pub fn local_file(local_dir: &Path, name: &str) -> Option<Synced> {
    let path = local_dir.join(name);
    path.exists().then_some(Synced { path, changed: false })
}

/// Same as `forget_bundle` for a fixed-name file.
pub fn forget_file(bad: &Path) {
    let _ = fs::remove_file(bad.with_extension("stamp"));
}

/// Copy a single fixed-name file when its size/mtime stamp changes; keep the
/// last local copy when the share is unreachable.
fn sync_file(share_dir: &Path, local_dir: &Path, name: &str) -> io::Result<Option<Synced>> {
    fs::create_dir_all(local_dir)?;
    let dst = local_dir.join(name);
    let stamp_path = dst.with_extension("stamp");
    let src = share_dir.join(name);
    if let Some(remote) = stamp(&src) {
        let local = fs::read_to_string(&stamp_path).ok();
        if local.as_deref() == Some(remote.as_str()) && dst.exists() {
            return Ok(Some(Synced { path: dst, changed: false }));
        }
        match copy_atomic(&src, &dst) {
            Ok(()) => {
                fs::write(&stamp_path, remote)?;
                return Ok(Some(Synced { path: dst, changed: true }));
            }
            Err(e) => log::warn!("{name} copy failed: {e}"),
        }
    }
    Ok(local_file(local_dir, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smartlol-sync-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn share_problem_explains() {
        let share = tmp("probe");
        assert!(share_problem(&share).unwrap().contains("no latest.json"));
        fs::write(share.join("latest.json"), "{}").unwrap();
        assert_eq!(share_problem(&share), None);
        assert!(share_problem(&share.join("nope")).unwrap().starts_with("Can't reach"));
    }

    #[test]
    fn copies_and_recopies_on_new_build() {
        let share = tmp("share");
        let local = tmp("local");
        fs::write(share.join("16.1.sqlite"), b"v1").unwrap();
        fs::write(share.join("latest.json"), r#"{"patch":"16.1","file":"16.1.sqlite","built_ts":1,"games":5}"#).unwrap();

        let s = sync_bundle(&share, &local).unwrap().unwrap();
        assert!(s.changed);
        assert_eq!(fs::read(&s.path).unwrap(), b"v1");
        assert!(!sync_bundle(&share, &local).unwrap().unwrap().changed);

        fs::write(share.join("16.2.sqlite"), b"v2").unwrap();
        fs::write(share.join("latest.json"), r#"{"patch":"16.2","file":"16.2.sqlite","built_ts":2}"#).unwrap();
        let s = sync_bundle(&share, &local).unwrap().unwrap();
        assert!(s.changed);
        assert_eq!(fs::read(&s.path).unwrap(), b"v2");
        assert!(local.join("16.1.sqlite").exists(), "kept until the new one has opened");
        fs::write(local.join("16.0.sqlite.part"), b"half").unwrap();
        remove_old_bundles(&local, &s.path);
        assert!(!local.join("16.1.sqlite").exists() && !local.join("16.0.sqlite.part").exists());
        assert!(s.path.exists());

        // Share gone: last local copy still served.
        let gone = share.join("missing");
        let s = sync_bundle(&gone, &local).unwrap().unwrap();
        assert!(!s.changed);
        assert!(s.path.ends_with("16.2.sqlite"));
    }

    #[test]
    fn a_broken_copy_is_fetched_again() {
        let share = tmp("bad-share");
        let local = tmp("bad-local");
        fs::write(local.join("16.1.sqlite"), b"older").unwrap();
        fs::write(share.join("16.2.sqlite"), b"v2").unwrap();
        fs::write(share.join("latest.json"), r#"{"patch":"16.2","file":"16.2.sqlite","built_ts":2}"#).unwrap();
        let s = sync_bundle(&share, &local).unwrap().unwrap();
        forget_bundle(&local, &s.path);
        assert!(local_bundle(&local).unwrap().path.ends_with("16.1.sqlite"), "the older one serves meanwhile");
        assert!(sync_bundle(&share, &local).unwrap().unwrap().changed, "copied again");
    }

    #[test]
    fn rejects_path_traversal() {
        let share = tmp("evil");
        let local = tmp("evil-local");
        fs::write(share.join("latest.json"), r#"{"patch":"x","file":"..\\..\\x.sqlite","built_ts":1}"#).unwrap();
        assert_eq!(sync_bundle(&share, &local).unwrap(), None);
        assert!(!safe_file_name("a/b.sqlite"));
        assert!(!safe_file_name("x.exe"));
        assert!(safe_file_name("16.23.sqlite"));
    }

    #[test]
    fn profile_sync() {
        let share = tmp("pshare");
        let local = tmp("plocal");
        assert_eq!(sync_profile(&share, &local).unwrap(), None);
        fs::write(share.join("profile.sqlite"), b"p").unwrap();
        assert!(sync_profile(&share, &local).unwrap().unwrap().changed);
        assert!(!sync_profile(&share, &local).unwrap().unwrap().changed);
    }
}
