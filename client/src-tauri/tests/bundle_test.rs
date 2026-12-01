//! Stats bundle reader + draft engine against a tiny synthetic bundle created
//! here, plus a smoke test against the real bundle from the NAS (skipped when
//! the share is unreachable).

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use smartlol_client_lib::bundle::{Bundle, Profile, Role};
use smartlol_client_lib::ddragon::Names;
use smartlol_client_lib::draft::{self, DraftContext};
use smartlol_client_lib::lcu::model::{ChampSelectView, LiveGameView, LiveItem, LivePlayerView, SlotView};

fn tmp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("smartlol-bundle-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Champions: 1 Alpha (mid, strong, blind risk), 2 Bravo (mid, counters Echo),
/// 3 Charlie (jungle), 4 Delta (mid, too few games), 5 Echo (mid), 6 Foxtrot (top).
fn synthetic_bundle(dir: &Path) -> PathBuf {
    let path = dir.join("16.1.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        r#"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE model (key TEXT PRIMARY KEY, value REAL NOT NULL);
        CREATE TABLE champions (champion_id INTEGER PRIMARY KEY, key TEXT, name TEXT, tags TEXT);
        CREATE TABLE champ_role (champion_id INTEGER, role TEXT, games INTEGER, wins INTEGER, pick_rate REAL, ban_rate REAL,
            win_rate REAL, strength REAL, blind_risk REAL, PRIMARY KEY (champion_id, role));
        CREATE TABLE synergy (champion_id INTEGER, role TEXT, ally_id INTEGER, ally_role TEXT, games INTEGER, wins INTEGER, delta REAL,
            PRIMARY KEY (champion_id, role, ally_id, ally_role));
        CREATE TABLE counter (champion_id INTEGER, role TEXT, enemy_id INTEGER, enemy_role TEXT, games INTEGER, wins INTEGER, delta REAL,
            PRIMARY KEY (champion_id, role, enemy_id, enemy_role));
        CREATE TABLE loadout (champion_id INTEGER, role TEXT, kind TEXT, option TEXT, games INTEGER, wins INTEGER,
            pick_rate REAL, win_rate REAL, wpa REAL, wpa_se REAL, PRIMARY KEY (champion_id, role, kind, option));
        INSERT INTO meta VALUES ('schema_version','1'),('patch','16.1'),('ddragon_version','16.1.1'),('games','1000'),('built_ts','42');
        INSERT INTO model VALUES ('side',0.05),('pair_scale',1.0),('strength_sd',0.2),('pair_sd',0.08);
        INSERT INTO champions VALUES (1,'Alpha','Alpha',''),(2,'Bravo','Bravo',''),(3,'Charlie','Charlie',''),
            (4,'Delta','Delta',''),(5,'Echo','Echo',''),(6,'Foxtrot','Foxtrot','');
        INSERT INTO champ_role VALUES
            (1,'MIDDLE',100,55,0.2,0.1,0.55,0.20,0.05),
            (2,'MIDDLE',100,52,0.2,0.1,0.52,0.10,0.0),
            (3,'JUNGLE',100,50,0.2,0.1,0.50,0.00,0.0),
            (4,'MIDDLE',10,9,0.01,0.0,0.90,0.50,0.0),
            (5,'MIDDLE',100,50,0.3,0.1,0.50,0.10,0.0),
            (5,'TOP',40,20,0.05,0.1,0.50,0.00,0.0),
            (6,'TOP',100,55,0.5,0.2,0.55,0.30,0.0);
        INSERT INTO synergy VALUES (1,'MIDDLE',3,'JUNGLE',50,30,0.05),(3,'JUNGLE',1,'MIDDLE',50,30,0.05);
        INSERT INTO counter VALUES (2,'MIDDLE',5,'MIDDLE',60,40,0.30),(5,'MIDDLE',2,'MIDDLE',60,20,-0.30),
            (6,'TOP',3,'JUNGLE',30,20,0.10);
        INSERT INTO loadout VALUES
            (2,'MIDDLE','keystone','8112',50,27,0.5,0.54,0.010,0.02),
            (2,'MIDDLE','keystone','8010',10,9,0.1,0.90,0.500,0.20),
            (2,'MIDDLE','spells','4+14',40,22,0.4,0.55,0.020,0.03),
            (2,'MIDDLE','core_path','6672>3124>3302',30,17,0.3,0.57,0.030,0.04),
            (2,'MIDDLE','start','1056+2003x2',45,24,0.5,0.53,0.000,0.03);
        "#,
    )
    .unwrap();
    path
}

fn synthetic_profile(dir: &Path) -> PathBuf {
    let path = dir.join("profile.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        r#"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT);
        CREATE TABLE champ (owner TEXT, champion_id INTEGER, role TEXT, games INTEGER, wins INTEGER, recent_games INTEGER,
            recent_wins INTEGER, last_ts INTEGER, mastery_points INTEGER, mastery_level INTEGER, comfort REAL);
        INSERT INTO champ VALUES ('me',1,'ANY',200,110,20,12,0,250000,7,0.0),
                                 ('me',2,'MIDDLE',1,0,1,0,0,500,1,-0.5),
                                 ('duo',3,'JUNGLE',300,160,30,17,0,300000,7,0.0);
        "#,
    )
    .unwrap();
    path
}

fn slot(cell: i64, champ: i32, hover: i32, role: &str, me: bool) -> SlotView {
    SlotView { cell_id: cell, champion_id: champ, hover_champion_id: hover, role: role.into(), is_me: me, ..Default::default() }
}

/// Me mid (no champ yet), ally Charlie jungle locked; optional enemy Echo.
fn view(enemy_echo: bool) -> ChampSelectView {
    ChampSelectView {
        phase: "BAN_PICK".into(),
        blue_side: true,
        my_cell_id: 2,
        my_role: "middle".into(),
        my_team: vec![slot(1, 3, 0, "jungle", false), slot(2, 0, 0, "middle", true)],
        their_team: vec![slot(5, if enemy_echo { 5 } else { 0 }, 0, "", false)],
        ..Default::default()
    }
}

#[test]
fn opens_bundle_and_lookups() {
    let dir = tmp_dir("open");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    assert_eq!(b.patch, "16.1");
    assert_eq!(b.ddragon_version, "16.1.1");
    assert_eq!(b.games, 1000);
    assert_eq!(b.built_ts, 42);
    assert_eq!(b.champions.len(), 6);
    assert_eq!(b.main_role(5), Some(Role::Middle));
    assert_eq!(b.roles_of[&5], vec![Role::Middle, Role::Top]);
    // Counter is antisymmetric, also when only one direction is stored.
    assert_eq!(b.counter(2, Role::Middle, 5, Role::Middle), 0.30);
    assert_eq!(b.counter(5, Role::Middle, 2, Role::Middle), -0.30);
    assert_eq!(b.counter(3, Role::Jungle, 6, Role::Top), -0.10);
    assert_eq!(b.counter(1, Role::Middle, 6, Role::Top), 0.0);
    assert_eq!(b.synergy(3, Role::Jungle, 1, Role::Middle), 0.05);
}

#[test]
fn schema_versions() {
    let dir = tmp_dir("schema");
    let p = synthetic_bundle(&dir);
    let db = Connection::open(&p).unwrap();
    // v2 (additive tables) and newer still open.
    db.execute("UPDATE meta SET value='2' WHERE key='schema_version'", []).unwrap();
    db.execute_batch("CREATE TABLE ingame_model (key TEXT PRIMARY KEY, value TEXT NOT NULL);").unwrap();
    assert_eq!(Bundle::open(&p).unwrap().schema_version, 2);
    db.execute("UPDATE meta SET value='3' WHERE key='schema_version'", []).unwrap();
    assert!(Bundle::open(&p).is_ok());
    // Missing / 0: rejected.
    db.execute("UPDATE meta SET value='0' WHERE key='schema_version'", []).unwrap();
    assert!(Bundle::open(&p).is_err());
    // A required table gone: rejected.
    db.execute("UPDATE meta SET value='3' WHERE key='schema_version'", []).unwrap();
    db.execute_batch("DROP TABLE counter;").unwrap();
    assert!(Bundle::open(&p).is_err());
}

#[test]
fn team_logit_matches_formula() {
    let dir = tmp_dir("logit");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let allies = [draft::Slot { champ: 1, role: Role::Middle }, draft::Slot { champ: 3, role: Role::Jungle }];
    let enemies = [draft::Slot { champ: 5, role: Role::Middle }, draft::Slot { champ: 6, role: Role::Top }];
    // side + (0.2 + 0) − (0.1 + 0.3) + (syn 0.05 + counter(Charlie vs Foxtrot) −0.1)
    let expect = 0.05 + 0.2 - 0.4 + 0.05 - 0.10;
    assert!((draft::team_logit(&b, true, &allies, &enemies) - expect).abs() < 1e-12);
    // Red side flips only the side term.
    assert!((draft::team_logit(&b, false, &allies, &enemies) - (expect - 0.10)).abs() < 1e-12);
}

#[test]
fn picks_blind_vs_revealed() {
    let dir = tmp_dir("picks");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();

    // Blind: Alpha (0.20 − 0.05 blind risk + 0.05 synergy) beats Bravo (0.10).
    let ctx = DraftContext::from_view(&view(false), &b);
    assert_eq!(ctx.my_role, Some(Role::Middle));
    let picks = draft::pick_suggestions(&b, None, &ctx);
    let ids: Vec<i32> = picks.iter().map(|p| p.champion_id).collect();
    assert_eq!(ids[0], 1, "{picks:?}");
    assert!(!ids.contains(&4), "under 30 games is never suggested");
    assert!(!ids.contains(&3), "picked ally is unavailable");
    assert!(picks.iter().all(|p| p.role == "MIDDLE"));
    assert_eq!(picks[0].sample_size, 100);
    assert!(picks[0].reason.contains("blind-pick risk"), "{}", picks[0].reason);

    // Echo revealed mid: Bravo's +0.30 counter wins; Echo itself is unavailable.
    let ctx = DraftContext::from_view(&view(true), &b);
    assert_eq!(ctx.enemies, vec![draft::Slot { champ: 5, role: Role::Middle }]);
    let picks = draft::pick_suggestions(&b, None, &ctx);
    assert_eq!(picks[0].champion_id, 2, "{picks:?}");
    assert!(picks[0].reason.contains("vs Echo lane"), "{}", picks[0].reason);
    assert!(picks[0].delta_wp > picks[1].delta_wp);
    assert!(picks.iter().all(|p| p.champion_id != 5));
}

#[test]
fn comfort_from_profile() {
    let dir = tmp_dir("comfort");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let prof = Profile::open(&synthetic_profile(&dir)).unwrap();
    assert_eq!(prof.comfort("me", 1, Role::Middle), Some(0.0), "falls back to role ANY");
    assert_eq!(prof.comfort("me", 2, Role::Middle), Some(-0.5));
    assert_eq!(prof.comfort("me", 6, Role::Top), None);

    // Bravo's comfort −0.5 outweighs its +0.30 counter: Alpha first now.
    let ctx = DraftContext::from_view(&view(true), &b);
    let picks = draft::pick_suggestions(&b, Some(&prof), &ctx);
    assert_eq!(picks[0].champion_id, 1, "{picks:?}");
    let bravo = picks.iter().find(|p| p.champion_id == 2).unwrap();
    assert!(bravo.reason.contains("comfort"), "{}", bravo.reason);
}

#[test]
fn bans_rank_enemy_threats() {
    let dir = tmp_dir("bans");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let ctx = DraftContext::from_view(&view(true), &b);
    let bans = draft::ban_suggestions(&b, &ctx);
    // Foxtrot top: strong, high pick rate, counters our jungler.
    assert_eq!(bans[0].champion_id, 6, "{bans:?}");
    assert_eq!(bans[0].role, "TOP");
    assert!(bans[0].delta_wp > 0.0);
    // Echo is already picked; Charlie is ours; nothing with 0 threat.
    assert!(bans.iter().all(|s| s.champion_id != 5 && s.champion_id != 3 && s.delta_wp > 0.0));
}

#[test]
fn loadout_best_per_kind_with_min_games() {
    let dir = tmp_dir("loadout");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let mut v = view(true);
    v.my_team[1].hover_champion_id = 2;
    let advice = draft::draft(&b, None, &Names::default(), &v);
    let l = advice.loadout.expect("loadout for hovered Bravo");
    assert_eq!(l.champion_id, 2);
    assert_eq!(l.role, "MIDDLE");
    let ks = l.picks.iter().find(|p| p.kind == "keystone").unwrap();
    assert_eq!(ks.option, "8112", "8010 has too few games");
    assert_eq!(ks.games, 50);
    let kinds: Vec<&str> = l.picks.iter().map(|p| p.kind.as_str()).collect();
    assert_eq!(kinds, ["keystone", "spells", "start", "core_path"]);
    assert_eq!(l.picks[2].label, "Item 1056 + Item 2003 ×2");
}

#[test]
fn next_items_skip_owned() {
    let dir = tmp_dir("items");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let me = LivePlayerView {
        champion_name: "Bravo".into(),
        is_ally: true,
        is_me: true,
        position: "middle".into(),
        items: vec![LiveItem { item_id: 6672, display_name: "x".into(), slot: 0, count: 1 }],
        ..Default::default()
    };
    let game = LiveGameView { allies: vec![me], ..Default::default() };
    let items = draft::next_items(&b, &Names::default(), &game);
    assert_eq!(items.iter().map(|i| i.item_id).collect::<Vec<_>>(), vec![3124, 3302]);
}

/// Real bundle from the share, if reachable. Copied locally first (SQLite over SMB fails).
#[test]
fn real_bundle_smoke() {
    let share = Path::new(r"\\10.11.4.1\SmartLoLData\bundles");
    if !share.join("latest.json").exists() {
        eprintln!("share unreachable, skipping real bundle test");
        return;
    }
    let local = tmp_dir("real");
    let synced = smartlol_client_lib::sync::sync_bundle(share, &local).unwrap().expect("bundle");
    let b = Bundle::open(&synced.path).unwrap();
    assert!(b.games > 0 && !b.champ_role.is_empty() && !b.ddragon_version.is_empty());

    // Fixture champ select: me mid hovering Zed, duo Lee Sin, enemy Jinx.
    let s: smartlol_client_lib::lcu::model::ChampSelectSession =
        serde_json::from_str(include_str!("fixtures/champ_select_session.json")).unwrap();
    let me: smartlol_client_lib::lcu::model::CurrentSummoner =
        serde_json::from_str(include_str!("fixtures/current_summoner.json")).unwrap();
    let v = ChampSelectView::from_session(&s, &me, &Default::default());

    let t = std::time::Instant::now();
    let n = 50;
    let mut advice = Default::default();
    for _ in 0..n {
        advice = draft::draft(&b, None, &Names::default(), &v);
    }
    let per = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
    eprintln!("real bundle {}: {:.2} ms per draft update; picks {:?}", b.patch, per,
        advice.picks.iter().map(|p| (&p.champion_name, format!("{:+.1}", p.delta_wp), &p.reason)).collect::<Vec<_>>());
    assert!(!advice.picks.is_empty());
    assert!(advice.picks.iter().all(|p| p.sample_size >= draft::MIN_PICK_GAMES));
    assert!(per < 50.0, "draft update too slow: {per} ms (debug build)");

    // Real profile, if the plant has written one.
    let pshare = Path::new(r"\\10.11.4.1\SmartLoLData\profiles");
    if let Ok(Some(p)) = smartlol_client_lib::sync::sync_profile(pshare, &local.join("profiles")) {
        let prof = Profile::open(&p.path).expect("real profile opens");
        eprintln!("real profile: {} comfort rows", prof.comfort.len());
        let with = draft::draft(&b, Some(&prof), &Names::default(), &v);
        assert!(!with.picks.is_empty());
    }

    // Real names from the app's Data Dragon cache (no network in tests).
    let cache = std::env::var("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"nl.smartlol.client\ddragon")).ok();
    if let Some(cache) = cache.filter(|c| c.join(&b.ddragon_version).join("item.json").exists()) {
        let names = tokio::runtime::Runtime::new().unwrap().block_on(smartlol_client_lib::ddragon::load(&cache, &b.ddragon_version));
        assert!(!names.items.is_empty() && !names.spells.is_empty() && !names.runes.is_empty());
        let champ = advice.picks[0].champion_id;
        if let Some(l) = draft::loadout(&b, &names, champ, Some(Role::Middle)) {
            for p in &l.picks {
                eprintln!("  {:<10} {:<70} wpa {:+.1} n={}", p.kind, p.label, p.wpa, p.games);
                assert!(!p.label.contains("Item ") && !p.label.contains("Rune ") && !p.label.contains("Spell "), "unresolved id in {}", p.label);
            }
        }
    }
}
