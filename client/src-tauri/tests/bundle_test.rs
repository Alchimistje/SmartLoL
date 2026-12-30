//! Stats bundle reader + draft engine against a tiny synthetic bundle created
//! here, plus a smoke test against the real bundle from the NAS (skipped when
//! the share is unreachable).

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use smartlol_client_lib::bundle::{Bundle, Profile, Role};
use smartlol_client_lib::ddragon::Names;
use smartlol_client_lib::draft::{self, DraftContext};
use smartlol_client_lib::ingame;
use smartlol_client_lib::lcu::model::{AllGameData, ChampSelectView, LiveItem, SlotView};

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
                                 ('me',6,'ANY',0,0,0,0,0,21000,3,-0.06),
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
    // side + (0.2 + 0) − (0.1 + 0.3) + (syn 0.05 + counter(Charlie vs Foxtrot) −0.1), every
    // strength against the average pick of its role.
    let avg = |r: Role| b.role_strength[&r];
    let expect = 0.05 + 0.2 - avg(Role::Middle) - avg(Role::Jungle) - (0.4 - avg(Role::Middle) - avg(Role::Top)) + 0.05 - 0.10;
    assert!((draft::team_logit(&b, true, &allies, &enemies) - expect).abs() < 1e-12);
    // Red side flips only the side term.
    assert!((draft::team_logit(&b, false, &allies, &enemies) - (expect - 0.10)).abs() < 1e-12);
}

#[test]
fn strengths_are_against_the_average_pick() {
    let dir = tmp_dir("centre");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    for role in Role::ALL {
        let mean: f64 = b.champ_role.iter().filter(|((_, r), _)| *r == role).map(|(_, c)| c.pick_rate * c.strength).sum();
        assert!(mean.abs() < 1e-12, "{role:?}: {mean}");
    }
    // The order within a role stays, and a champion without a row sits at the model's own zero.
    assert!((b.strength(1, Role::Middle) - b.strength(2, Role::Middle) - 0.10).abs() < 1e-12);
    assert_eq!(b.strength(3, Role::Top), -b.role_strength[&Role::Top]);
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
    // 200 games (other roles count 0.4) + 250k mastery: past the penalty, into the mains bonus.
    let main = prof.comfort("me", 1, Role::Middle).unwrap();
    assert!(main > 0.15, "{main}");
    // One game: nearly the full never-played penalty.
    let one = prof.comfort("me", 2, Role::Middle).unwrap();
    assert!((-0.29..-0.25).contains(&one), "{one}");
    // Mastery only (21k, no ranked games): below zero, well under the main.
    let mastery_only = prof.comfort("me", 6, Role::Middle).unwrap();
    assert!((-0.08..-0.02).contains(&mastery_only), "{mastery_only}");
    assert!(main - mastery_only > 0.15, "a main stays well ahead: {main} vs {mastery_only}");
    assert_eq!(prof.comfort("me", 7, Role::Top), None);
    assert!(prof.in_pool("me", 1, Role::Middle), "250k mastery is pool");
    assert!(!prof.in_pool("me", 6, Role::Middle), "21k mastery is not");

    // Bravo's comfort −0.5 outweighs its +0.30 counter: Alpha first now.
    let ctx = DraftContext::from_view(&view(true), &b);
    let picks = draft::pick_suggestions(&b, Some(&prof), &ctx);
    assert_eq!(picks[0].champion_id, 1, "{picks:?}");
    let bravo = picks.iter().find(|p| p.champion_id == 2).unwrap();
    assert!(bravo.reason.contains("comfort"), "{}", bravo.reason);

    // Comfort weight 0: the counter wins again (Bravo first).
    let w0 = draft::DraftWeights { comfort: 0.0, ..Default::default() };
    let picks = draft::with_weights(w0, || draft::pick_suggestions(&b, Some(&prof), &ctx));
    assert_eq!(picks[0].champion_id, 2, "{picks:?}");

    // Pool only: just Alpha (the only pool champion for mid).
    let pool = draft::DraftWeights { pool_only: true, ..Default::default() };
    let picks = draft::with_weights(pool, || draft::pick_suggestions(&b, Some(&prof), &ctx));
    assert!(picks.iter().all(|p| p.champion_id == 1), "{picks:?}");
    assert!(!picks.is_empty());
}

#[test]
fn results_against_own_average() {
    let dir = tmp_dir("results");
    let path = dir.join("profile.sqlite");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        r#"
        CREATE TABLE champ (owner TEXT, champion_id INTEGER, role TEXT, games INTEGER, wins INTEGER, recent_games INTEGER,
            recent_wins INTEGER, last_ts INTEGER, mastery_points INTEGER, mastery_level INTEGER, comfort REAL);
        INSERT INTO champ VALUES ('me',1,'ANY',100,70,0,0,0,0,0,0),('me',2,'ANY',100,40,0,0,0,0,0,0),
                                 ('me',3,'ANY',2,2,0,0,0,0,0,0);
        "#,
    )
    .unwrap();
    drop(db);
    let prof = Profile::open(&path).unwrap();
    let good = prof.results("me", 1, Role::Middle).unwrap();
    let bad = prof.results("me", 2, Role::Middle).unwrap();
    let few = prof.results("me", 3, Role::Middle).unwrap();
    assert!(good > 0.1 && bad < -0.1, "{good} {bad}");
    assert!(few.abs() < 0.05, "two wins barely move it: {few}");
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

    // Never the champion I'm hovering myself.
    let blind = DraftContext::from_view(&view(false), &b);
    assert!(draft::ban_suggestions(&b, &blind).iter().any(|s| s.champion_id == 1));
    let mut v = view(false);
    v.my_team[1].hover_champion_id = 1;
    let mine = DraftContext::from_view(&v, &b);
    assert!(draft::ban_suggestions(&b, &mine).iter().all(|s| s.champion_id != 1));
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

fn live(me_champ: &str, position: &str, items: &[i32]) -> AllGameData {
    let mut d: AllGameData = serde_json::from_str(include_str!("fixtures/allgamedata.json")).unwrap();
    let me = d.all_players.iter_mut().find(|p| p.riot_id == "TestMe#EUW").unwrap();
    me.champion_name = me_champ.into();
    me.position = position.into();
    me.items = items.iter().map(|&id| LiveItem { item_id: id, display_name: String::new(), slot: 0, count: 1 }).collect();
    d
}

#[test]
fn next_items_skip_owned() {
    let dir = tmp_dir("items");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    // No item_wpa table: falls back to the pre-game core path.
    let items = draft::next_items(&b, &Names::default(), &live("Bravo", "MIDDLE", &[6672]));
    assert_eq!(items.iter().map(|i| i.item_id).collect::<Vec<_>>(), vec![3124, 3302]);
}

#[test]
fn next_items_from_item_wpa() {
    let dir = tmp_dir("itemwpa");
    let p = synthetic_bundle(&dir);
    let db = Connection::open(&p).unwrap();
    db.execute_batch(
        r#"
        UPDATE meta SET value='2' WHERE key='schema_version';
        CREATE TABLE item_wpa (champion_id INTEGER, role TEXT, item_id INTEGER, slot INTEGER, games INTEGER, wins INTEGER,
                               wpa REAL, wpa_se REAL, avg_minute REAL);
        INSERT INTO item_wpa VALUES
          (2,'MIDDLE',3020,0,500,260,0.010,0.004,9),
          (2,'MIDDLE',3158,0,400,200,0.020,0.005,10),
          (2,'MIDDLE',6672,1,900,470,0.030,0.006,13),
          (2,'MIDDLE',3142,1,700,360,0.010,0.006,13),
          (2,'MIDDLE',3124,2,600,320,0.040,0.007,21),
          (2,'MIDDLE',3302,2,300,150,0.050,0.009,22),
          (2,'MIDDLE',6672,2,200,100,0.090,0.020,22),
          (2,'MIDDLE',3036,2,250,120,-0.010,0.009,23),
          (2,'MIDDLE',3814,2,120,60,0.000,0.012,24),
          (2,'MIDDLE',3089,3,300,160,0.020,0.010,28);
        "#,
    )
    .unwrap();
    let b = Bundle::open(&p).unwrap();
    let ids = |v: &[smartlol_client_lib::stats::ItemSuggestion]| v.iter().map(|i| (i.item_id, i.slot)).collect::<Vec<_>>();

    // Nothing bought: first legendary + best boots.
    let first = draft::next_items(&b, &Names::default(), &live("Bravo", "MIDDLE", &[]));
    assert_eq!(ids(&first), vec![(6672, 1), (3142, 1), (3158, 0)]);
    assert!((first[0].wpa - 3.0).abs() < 1e-9 && (first[0].wpa_se - 0.6).abs() < 1e-9);
    assert_eq!(first[0].sample_size, 900);

    // One legendary + boots owned: slot 2, owned item skipped, top 3 by WPA.
    let second = draft::next_items(&b, &Names::default(), &live("Bravo", "MIDDLE", &[6672, 3020, 1036]));
    assert_eq!(ids(&second), vec![(3302, 2), (3124, 2), (3814, 2)]);

    // Mid quest upgraded Sorcerer's Shoes (3020) into Spellslinger's Shoes (3175):
    // no boots suggestion, and the upgrade is not counted as a legendary.
    let names = Names { item_from: [(3175, vec![3020]), (3020, vec![1001])].into_iter().collect(), ..Default::default() };
    let upgraded = draft::next_items(&b, &names, &live("Bravo", "MIDDLE", &[6672, 3175]));
    assert_eq!(ids(&upgraded), vec![(3302, 2), (3124, 2), (3814, 2)]);
}

#[test]
fn ingame_features_from_fixture() {
    let dir = tmp_dir("features");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let d: AllGameData = serde_json::from_str(include_str!("fixtures/allgamedata.json")).unwrap();
    let names = Names { item_gold: [(3142, 3000.0), (1036, 350.0), (6672, 3100.0)].into_iter().collect(), ..Default::default() };
    let f = ingame::features(&b, &names, &d);
    let g = |k: &str| f[k];
    assert!((g("minute") - 812.3 / 60.0).abs() < 1e-12);
    assert_eq!(g("kills"), 1.0); // 4+2+0 vs 5+0
    assert_eq!(g("levels"), 9.0); // 25 vs 16
    assert_eq!(g("cs"), 118.0);
    assert_eq!(g("spent_gold"), 3350.0 - 3100.0);
    assert_eq!(g("towers"), 1.0); // red (T2) turret fell
    assert_eq!((g("inhibs"), g("inhibs_down")), (-1.0, -1.0)); // blue inhib, 62 s ago
    assert_eq!((g("dragons"), g("blue_dragons"), g("red_dragons")), (0.0, 1.0, 1.0));
    assert_eq!((g("barons"), g("baron_active")), (1.0, 1.0));
    assert_eq!((g("grubs"), g("heralds"), g("elder"), g("elder_active")), (1.0, 0.0, 0.0, 0.0));
    assert_eq!(f.len(), 18);

    // Buffs past their window and events after "now" don't count.
    let mut later = d.clone();
    later.game_data.game_time = 800.0 + ingame::BARON_BUFF_S + 1.0;
    let f2 = ingame::features(&b, &names, &later);
    assert_eq!((f2["barons"], f2["baron_active"]), (1.0, 0.0));
    let mut earlier = d.clone();
    earlier.game_data.game_time = 650.0;
    assert_eq!(ingame::features(&b, &names, &earlier)["red_dragons"], 0.0);

    // Focus prompts: three deaths without a takedown, and dead right now.
    let focus = ingame::focus_prompts(&d);
    assert_eq!(focus.len(), 2, "{focus:?}");
    assert!(focus[0].starts_with("3 deaths"));
}

/// Rust tree walker vs. `smartlol_plant.stats.ingame.predict_json` on the real
/// model. Needs the NAS share and the plant venv (`SMARTLOL_PLANT_PY`, default
/// the main checkout's venv); skipped otherwise.
#[test]
fn ingame_model_parity_with_python() {
    let share = Path::new(r"\\10.11.4.1\SmartLoLData\bundles");
    let py = std::env::var("SMARTLOL_PLANT_PY")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Projects\SmartLoL\plant\.venv\Scripts\python.exe"));
    if !share.join("latest.json").exists() || !py.exists() {
        eprintln!("share or plant venv missing, skipping parity test");
        return;
    }
    // Under the target dir: a Store-based Python can't read %LOCALAPPDATA%\Temp.
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("parity");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let synced = smartlol_client_lib::sync::sync_bundle(share, &work).unwrap().expect("bundle");
    let b = Bundle::open(&synced.path).unwrap();
    let Some(model) = b.ingame.as_ref() else {
        eprintln!("bundle {} has no ingame_model, skipping", b.patch);
        return;
    };
    let json: String = Connection::open(&synced.path)
        .unwrap()
        .query_row("SELECT value FROM ingame_model WHERE key='model'", [], |r| r.get(0))
        .unwrap();
    std::fs::write(work.join("model.json"), &json).unwrap();

    // Fixture features plus deterministic pseudo-random vectors (some NaN).
    let fixture: AllGameData = serde_json::from_str(include_str!("fixtures/allgamedata.json")).unwrap();
    let mut xs: Vec<Vec<f64>> = vec![model.vector(&ingame::features(&b, &Names::default(), &fixture))];
    let mut seed: u64 = 0x5EED;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let scale = [45.0, 2.0, 25.0, 15000.0, 15.0, 200.0, 8.0, 3.0, 3.0, 4.0, 1.0, 2.0, 1.0, 6.0, 1.0, 1.0, 4.0, 4.0];
    for i in 0..500 {
        let x: Vec<f64> = (0..model.features.len())
            .map(|j| {
                if i % 7 == 0 && rnd() < 0.15 {
                    return f64::NAN;
                }
                let s = scale.get(j).copied().unwrap_or(5.0);
                let v = if j == 0 || j >= 16 { rnd() * s } else { (rnd() * 2.0 - 1.0) * s };
                if j == 0 || j == 1 { v } else { v.round() }
            })
            .collect();
        xs.push(x);
    }
    let rows: Vec<Vec<serde_json::Value>> = xs
        .iter()
        .map(|x| x.iter().map(|v| if v.is_nan() { serde_json::Value::Null } else { serde_json::json!(v) }).collect())
        .collect();
    std::fs::write(work.join("x.json"), serde_json::to_string(&rows).unwrap()).unwrap();
    let script = "import json, sys, math\n\
from smartlol_plant.stats.ingame import predict_json\n\
m = json.load(open(sys.argv[1]))\n\
xs = json.load(open(sys.argv[2]))\n\
print(json.dumps([float(predict_json(m, [math.nan if v is None else v for v in x])) for x in xs]))\n";
    let out = std::process::Command::new(&py)
        .args(["-c", script])
        .arg(work.join("model.json"))
        .arg(work.join("x.json"))
        .output()
        .expect("run plant python");
    assert!(out.status.success(), "python failed: {}", String::from_utf8_lossy(&out.stderr));
    let want: Vec<f64> = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(want.len(), xs.len());
    let mut worst: f64 = 0.0;
    for (x, w) in xs.iter().zip(&want) {
        let got = model.predict(x);
        worst = worst.max((got - w).abs());
        assert!((got - w).abs() < 1e-9, "x={x:?}: rust {got} vs python {w}");
    }
    eprintln!("parity: {} vectors, {} trees, max |diff| {worst:e}", xs.len(), model.trees());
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
    if b.schema_version >= 3 {
        let with_cs = b.champ_role.values().filter(|c| c.cs_min_p50.is_some()).count();
        let kaisa = b.champ_role.get(&(145, Role::Bottom)).and_then(|c| c.cs_min_p50.zip(c.cs_min_p75));
        eprintln!("real bundle v{}: {with_cs}/{} champ_role rows with CS benchmark; Kai'Sa bot {kaisa:?}", b.schema_version, b.champ_role.len());
        assert!(with_cs > 0);
    }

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
        let (names, _) = tokio::runtime::Runtime::new().unwrap().block_on(smartlol_client_lib::ddragon::load(&cache, &b.ddragon_version));
        assert!(!names.items.is_empty() && !names.spells.is_empty() && !names.runes.is_empty());
        let champ = advice.picks[0].champion_id;
        if let Some(l) = draft::loadout(&b, &names, champ, Some(Role::Middle), &[]) {
            for p in &l.picks {
                eprintln!("  {:<10} {:<70} wpa {:+.1} n={}", p.kind, p.label, p.wpa, p.games);
                assert!(!p.label.contains("Item ") && !p.label.contains("Rune ") && !p.label.contains("Spell "), "unresolved id in {}", p.label);
            }
        }
    }
}

#[test]
fn live_advice_ignores_who_the_others_are() {
    use smartlol_client_lib::stats::{BundleStats, StatsProvider};
    let dir = tmp_dir("names");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let stats = BundleStats { bundle: b.into(), profile: None, names: Default::default() };
    let raw = include_str!("fixtures/allgamedata.json");
    assert!(raw.contains("Stranger"));
    let advice = |json: &str| {
        let d: AllGameData = serde_json::from_str(json).unwrap();
        let view = smartlol_client_lib::lcu::model::LiveGameView::from_data(&d, &Default::default());
        serde_json::to_string(&stats.live_advice(&d, &view)).unwrap()
    };
    assert_eq!(advice(raw), advice(&raw.replace("Stranger", "SomeoneElse")));
}

#[test]
fn cs_focus_prompt() {
    let dir = tmp_dir("cs");
    let p = synthetic_bundle(&dir);
    // v1 bundle: no benchmark, no prompt.
    let v1 = Bundle::open(&p).unwrap();
    assert!(ingame::cs_prompt(&v1, &live("Bravo", "MIDDLE", &[])).is_none());

    let db = Connection::open(&p).unwrap();
    db.execute_batch(
        "UPDATE meta SET value='3' WHERE key='schema_version';
         ALTER TABLE champ_role ADD COLUMN cs_min_p50 REAL;
         ALTER TABLE champ_role ADD COLUMN cs_min_p75 REAL;
         UPDATE champ_role SET cs_min_p50 = 9.0, cs_min_p75 = 9.8 WHERE champion_id = 2 AND role = 'MIDDLE';",
    )
    .unwrap();
    let b = Bundle::open(&p).unwrap();
    assert_eq!(b.champ_role[&(2, Role::Middle)].cs_min_p75, Some(9.8));

    // Fixture: 98 CS at 13.5 min (103 with half a step of 10 on top) = 7.6/min, under 85 % of 9.0 (7.65).
    let d = live("Bravo", "MIDDLE", &[]);
    let msg = ingame::cs_prompt(&b, &d).expect("prompt");
    assert!(msg.starts_with("CS is 7.6/min; Bravo middle usually has about 9.0."), "{msg}");

    // Not clearly under: no prompt.
    db.execute("UPDATE champ_role SET cs_min_p50 = 8.4 WHERE champion_id = 2", []).unwrap();
    assert!(ingame::cs_prompt(&Bundle::open(&p).unwrap(), &d).is_none());
    db.execute("UPDATE champ_role SET cs_min_p50 = 9.0 WHERE champion_id = 2", []).unwrap();
    let b = Bundle::open(&p).unwrap();
    // Before minute 10, or as a support: no prompt.
    let mut early = d.clone();
    early.game_data.game_time = 9.0 * 60.0;
    assert!(ingame::cs_prompt(&b, &early).is_none());
    assert!(ingame::cs_prompt(&b, &live("Bravo", "UTILITY", &[])).is_none());

    // Shown in live advice before the "Dead:" line.
    let stats = smartlol_client_lib::stats::BundleStats { bundle: b.into(), profile: None, names: Default::default() };
    let view = smartlol_client_lib::lcu::model::LiveGameView::from_data(&d, &Default::default());
    let advice = smartlol_client_lib::stats::StatsProvider::live_advice(&stats, &d, &view);
    assert_eq!(advice.focus.len(), 3, "{:?}", advice.focus);
    assert!(advice.focus[1].starts_with("CS is") && advice.focus[2].starts_with("Dead:"));
}

/// Profile v2 tables (pool, alerts) on top of the v1 synthetic profile.
fn add_profile_v2(path: &Path) {
    Connection::open(path)
        .unwrap()
        .execute_batch(
            r#"
            INSERT INTO meta VALUES ('schema_version','2'),('built_ts','1796206552');
            CREATE TABLE pool (owner TEXT, role TEXT, rank INTEGER, champion_id INTEGER, kind TEXT, gain_wp REAL, blind_wp REAL,
                covers TEXT, PRIMARY KEY (owner, role, rank));
            INSERT INTO pool VALUES
                ('me','MIDDLE',2,6,'played',0.6,0.9,'[5]'),
                ('me','MIDDLE',1,2,'played',2.1,1.4,'[]'),
                ('me','MIDDLE',4,4,'learn',0.2,0.1,'[5,1]'),
                ('me','MIDDLE',3,1,'played',0.3,0.2,'[]'),
                ('me','TOP',1,1,'learn',1.2,0.8,'[6]'),
                ('duo','JUNGLE',1,3,'played',1.5,1.0,'[]');
            CREATE TABLE alerts (owner TEXT, champion_id INTEGER, role TEXT, kind TEXT, old TEXT, new TEXT, delta_wp REAL,
                games INTEGER, old_patch TEXT, new_patch TEXT);
            INSERT INTO alerts VALUES
                ('me',2,'MIDDLE','strength','0.05','0.12',1.8,900,'16.23','16.24'),
                ('me',2,'MIDDLE','best_core1','6672','3124',NULL,900,'16.23','16.24'),
                ('duo',3,'JUNGLE','strength','0.1','0.02',-2.0,700,'16.23','16.24'),
                ('me',1,'MIDDLE','strength','0','0.1',2.5,400,'16.9','16.10');
            "#,
        )
        .unwrap();
}

#[test]
fn m5_pool_and_alerts() {
    use smartlol_client_lib::m5;
    let dir = tmp_dir("m5");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let pp = synthetic_profile(&dir);

    // v1 profile: no pool, no alerts, still opens.
    let v1 = Profile::open(&pp).unwrap();
    assert_eq!(v1.schema_version, 1);
    assert!(m5::pool_view(&b, &v1).is_empty() && m5::patch_alerts(&b, &Names::default(), &v1).is_none());

    add_profile_v2(&pp);
    let p = Profile::open(&pp).unwrap();
    assert_eq!((p.schema_version, p.pool.len(), p.alerts.len()), (2, 6, 4));

    let pool = m5::pool_view(&b, &p);
    assert_eq!(pool.iter().map(|o| o.owner.as_str()).collect::<Vec<_>>(), vec!["me", "duo"]);
    // Played champions in pick order, the learn row (rank 4) apart as "worth learning".
    let roles = &pool[0].roles;
    assert_eq!(roles.iter().map(|r| r.role.as_str()).collect::<Vec<_>>(), vec!["TOP", "MIDDLE"]);
    let (top, mid) = (&roles[0], &roles[1]);
    assert!(top.picks.is_empty());
    assert_eq!(top.learn.iter().map(|x| (x.rank, x.champion_name.as_str())).collect::<Vec<_>>(), vec![(1, "Alpha")]);
    assert_eq!(mid.picks.iter().map(|x| (x.rank, x.champion_name.as_str(), x.kind.as_str())).collect::<Vec<_>>(),
        vec![(1, "Bravo", "played"), (2, "Foxtrot", "played"), (3, "Alpha", "played")]);
    assert_eq!(mid.learn.iter().map(|x| (x.rank, x.champion_name.as_str())).collect::<Vec<_>>(), vec![(4, "Delta")]);
    assert_eq!(mid.learn[0].covers, vec!["Echo", "Alpha"]);
    assert_eq!(pool[1].roles[0].picks[0].champion_name, "Charlie");
    assert!(pool[1].roles[0].learn.is_empty());

    // Newest patch only (16.24 > 16.10 > 16.9), me first, strength before best_*.
    let names = Names::from_docs(
        Some(&serde_json::json!({"data": {"6672": {"name": "Kraken Slayer"}, "3124": {"name": "Guinsoo's Rageblade"}}})),
        None,
        None,
    );
    let a = m5::patch_alerts(&b, &names, &p).unwrap();
    assert_eq!((a.old_patch.as_str(), a.new_patch.as_str()), ("16.23", "16.24"));
    let texts: Vec<_> = a.lines.iter().map(|l| format!("{} {} {}", l.owner, l.champion_name, l.text)).collect();
    assert_eq!(texts, vec![
        "me Bravo +1.8 pts",
        "me Bravo best core1: Kraken Slayer → Guinsoo's Rageblade",
        "duo Charlie -2.0 pts",
    ]);

    // Profile without the v2 tables but claiming v2: still opens, empty.
    Connection::open(&pp).unwrap().execute_batch("DROP TABLE pool; DROP TABLE alerts;").unwrap();
    let p = Profile::open(&pp).unwrap();
    assert!(p.pool.is_empty() && p.alerts.is_empty());
}

#[test]
fn m5_scout_champions_only() {
    let dir = tmp_dir("scout");
    let path = synthetic_bundle(&dir);
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            r#"
            UPDATE champions SET tags = 'Mage' WHERE champion_id = 5;
            UPDATE champions SET tags = 'Fighter,Tank' WHERE champion_id = 6;
            CREATE TABLE item_wpa (champion_id INTEGER, role TEXT, item_id INTEGER, slot INTEGER, games INTEGER, wins INTEGER,
                                   wpa REAL, wpa_se REAL, avg_minute REAL);
            INSERT INTO item_wpa VALUES
              (5,'MIDDLE',6655,1,300,150,0.01,0.01,12.0),
              (5,'MIDDLE',3157,1,100,50,0.0,0.01,16.0),
              (5,'MIDDLE',3020,0,400,200,0.0,0.01,8.0);
            "#,
        )
        .unwrap();
    let b = Bundle::open(&path).unwrap();
    assert_eq!(b.tags[&6], vec!["Fighter", "Tank"]);

    // Before any enemy pick: no scout.
    let mut v = ChampSelectView {
        my_role: "middle".into(),
        my_team: vec![slot(0, 0, 0, "middle", true)],
        their_team: vec![slot(5, 0, 5, "", false), slot(6, 0, 0, "", false)],
        ..Default::default()
    };
    assert!(draft::draft(&b, None, &Names::default(), &v).scout.is_none(), "hovers are not reveals");

    v.their_team = vec![slot(5, 5, 0, "", false), slot(6, 6, 0, "", false)];
    let s = draft::draft(&b, None, &Names::default(), &v).scout.unwrap();
    assert_eq!(s.enemies.iter().map(|e| (e.champion_name.as_str(), e.role.as_str(), e.damage.as_str())).collect::<Vec<_>>(),
        vec![("Foxtrot", "TOP", "AD"), ("Echo", "MIDDLE", "AP")]);
    let echo = &s.enemies[1];
    assert!((echo.first_item_min.unwrap() - 13.0).abs() < 1e-9 && echo.first_item_games == 400);
    assert!(s.enemies[0].first_item_min.is_none());
    assert_eq!((s.mix.ad, s.mix.ap, s.mix.tank), (1, 1, 0));
    // Nothing about players: the serialized scout has no riot ids / names fields.
    let json = serde_json::to_string(&s).unwrap();
    assert!(!json.contains("riot") && !json.contains("summoner") && !json.contains("puuid"));
}

/// Real profile v2 from the share, if reachable: pool and alerts load and follow
/// the plant's semantics (played champions first in pick order, learn rows apart).
#[test]
fn real_profile_pool_smoke() {
    use smartlol_client_lib::m5;
    let (bshare, pshare) = (Path::new(r"\\10.11.4.1\SmartLoLData\bundles"), Path::new(r"\\10.11.4.1\SmartLoLData\profiles"));
    if !pshare.join("profile.sqlite").exists() || !bshare.join("latest.json").exists() {
        eprintln!("share unreachable, skipping real profile test");
        return;
    }
    let local = tmp_dir("real_profile");
    let synced = smartlol_client_lib::sync::sync_bundle(bshare, &local).unwrap().expect("bundle");
    let b = Bundle::open(&synced.path).unwrap();
    let pp = smartlol_client_lib::sync::sync_profile(pshare, &local).unwrap().expect("profile");
    let p = Profile::open(&pp.path).unwrap();
    eprintln!("real profile v{}: {} pool rows, {} alert rows", p.schema_version, p.pool.len(), p.alerts.len());
    for o in m5::pool_view(&b, &p) {
        for r in &o.roles {
            let played: Vec<_> = r.picks.iter().map(|x| format!("{} {}{:+.1}", x.rank, x.champion_name, x.gain_wp)).collect();
            let learn: Vec<_> = r.learn.iter().map(|x| format!("{} {}{:+.1} covers {:?}", x.rank, x.champion_name, x.gain_wp, x.covers)).collect();
            eprintln!("  {} {}: played {played:?} | learn {learn:?}", o.owner, r.role);
            assert!(r.picks.iter().all(|x| x.kind == "played") && r.learn.iter().all(|x| x.kind == "learn"));
            assert!(r.picks.windows(2).all(|w| w[0].rank < w[1].rank));
            assert!(r.picks.len() <= 3);
        }
    }
}

#[test]
fn icon_map_from_bundle_keys() {
    use smartlol_client_lib::stats::{BundleStats, StatsProvider};

    let dir = tmp_dir("icons");
    let db = Connection::open(synthetic_bundle(&dir)).unwrap();
    // Data Dragon keys can differ from display names (Wukong -> MonkeyKing).
    db.execute("UPDATE champions SET key='MonkeyKing', name='Wukong' WHERE champion_id=6", []).unwrap();
    drop(db);
    let stats = BundleStats { bundle: Bundle::open(&dir.join("16.1.sqlite")).unwrap().into(), profile: None, names: Default::default() };
    let icons = stats.icons();
    assert_eq!(icons.version, "16.1.1");
    assert_eq!(icons.by_id[&6], "MonkeyKing");
    assert_eq!(icons.by_name["wukong"], "MonkeyKing");
    assert_eq!(icons.by_id.len(), 6);
}

#[test]
fn real_bundle_predicts_enemy_lanes() {
    let share = Path::new(r"\10.11.4.1\SmartLoLData\bundles");
    if !share.join("latest.json").exists() {
        eprintln!("share unreachable, skipping");
        return;
    }
    let local = tmp_dir("lanes");
    let synced = smartlol_client_lib::sync::sync_bundle(share, &local).unwrap().expect("bundle");
    lanes_check(&synced.path);
}

#[test]
fn local_bundle_predicts_enemy_lanes() {
    // The installed client's local bundle copy.
    let dir = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("nl.smartlol.client").join("bundles");
    let found = std::fs::read_dir(&dir)
        .ok()
        .and_then(|rd| rd.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "sqlite")));
    match found {
        Some(p) => lanes_check(&p),
        None => eprintln!("no local bundle, skipping"),
    }
}

fn lanes_check(path: &Path) {
    let b = Bundle::open(path).unwrap();
    use std::collections::HashSet;
    // Sylas, Lee Sin, Jinx, Thresh, Garen.
    let p = smartlol_client_lib::draft::predict_roles(&b, &[517, 64, 222, 412, 86], &mut HashSet::new());
    let roles: Vec<Role> = p.iter().map(|(s, _)| s.role).collect();
    eprintln!("{p:?}");
    assert_eq!(roles, vec![Role::Middle, Role::Jungle, Role::Bottom, Role::Utility, Role::Top]);
    // Flex: with Ahri revealed, Sylas moves off mid.
    let p = smartlol_client_lib::draft::predict_roles(&b, &[517, 103], &mut HashSet::new());
    eprintln!("{p:?}");
    assert_eq!(p[1].0.role, Role::Middle);
    assert_ne!(p[0].0.role, Role::Middle);
    assert!(p.iter().all(|(_, prob)| *prob > 0.0 && *prob <= 1.0));
}

#[test]
fn duo_pairs_and_picks() {
    let dir = tmp_dir("duo");
    let b = Bundle::open(&synthetic_bundle(&dir)).unwrap();
    let prof = Profile::open(&synthetic_profile(&dir)).unwrap();
    let names = smartlol_client_lib::ddragon::Names::default();
    // Me mid, duo jungle hovering Charlie, nobody locked.
    let mut v = view(false);
    v.my_team[0] = SlotView { is_duo: true, ..slot(1, 0, 3, "jungle", false) };
    let ctx = DraftContext::from_view(&v, &b);
    let duo = smartlol_client_lib::duo::advise(&b, Some(&prof), &names, &v, &ctx).expect("duo advice");
    assert_eq!(duo.role, "JUNGLE");
    assert_eq!(duo.champion_id, 3);
    assert!(!duo.locked);
    assert_eq!(duo.picks[0].champion_id, 3, "{:?}", duo.picks);
    let top = &duo.pairs[0];
    assert_eq!((top.me_champion_id, top.duo_champion_id), (1, 3), "{:?}", duo.pairs);
    assert!(top.synergy_pp > 0.0);
    assert!(duo.swap.is_none());

    // Duo locked Charlie: no duo picks or pairs; Charlie counts as my ally.
    v.my_team[0] = SlotView { is_duo: true, ..slot(1, 3, 0, "jungle", false) };
    let ctx = DraftContext::from_view(&v, &b);
    let duo = smartlol_client_lib::duo::advise(&b, Some(&prof), &names, &v, &ctx).unwrap();
    assert!(duo.locked && duo.picks.is_empty() && duo.pairs.is_empty());

    // Someone else from the party in that seat: my duo's champions say nothing about them.
    v.my_team[0] = SlotView { is_duo: true, riot_id: Some("Friend#EUW".into()), ..slot(1, 0, 0, "jungle", false) };
    v.seat_duo(&["Duo#EUW@euw1".into()]);
    assert!(v.duo_is_other && v.duo_cell == Some(1));
    let ctx = DraftContext::from_view(&v, &b);
    let other = smartlol_client_lib::duo::advise(&b, Some(&prof), &names, &v, &ctx).unwrap();
    assert!(other.picks.iter().all(|p| !p.reason.contains("duo")), "{:?}", other.picks);
    v.seat_duo(&["friend#euw@euw1".into()]);
    assert!(!v.duo_is_other);

    // No duo in the team: nothing.
    let v = view(false);
    let ctx = DraftContext::from_view(&v, &b);
    assert!(smartlol_client_lib::duo::advise(&b, Some(&prof), &names, &v, &ctx).is_none());
}

/// Prints my real blind mid picks with the local bundle + profile (run with --ignored --nocapture).
#[test]
#[ignore]
fn real_profile_mid_picks() {
    let base = std::path::PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let latest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(base.join("bundles").join("latest.json")).unwrap()).unwrap();
    let b = Bundle::open(&base.join("bundles").join(latest["file"].as_str().unwrap())).unwrap();
    let prof = Profile::open(&base.join("profiles").join("profile.sqlite")).unwrap();
    let ctx = DraftContext { my_role: Some(Role::Middle), ..DraftContext::from_view(&view(false), &b) };
    let ctx = DraftContext { allies: vec![], enemies: vec![], unavailable: Default::default(), ..ctx };
    for (label, w) in [
        ("default", draft::DraftWeights::default()),
        ("comfort 2x", draft::DraftWeights { comfort: 2.0, ..Default::default() }),
        ("pool only", draft::DraftWeights { pool_only: true, ..Default::default() }),
    ] {
        let picks = draft::with_weights(w, || draft::pick_suggestions(&b, Some(&prof), &ctx));
        eprintln!("--- {label}");
        for p in picks {
            eprintln!("{:>14} {:+.1}  {}", p.champion_name, p.delta_wp, p.reason);
        }
    }
}

/// The live path (win chance, next items, build, focus) on the local real bundle for every
/// champion in every position, at several game times: must never panic.
#[test]
#[ignore]
fn local_bundle_live_advice_never_panics() {
    use smartlol_client_lib::stats::{BundleStats, StatsProvider};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let bundle = Bundle::open(&file).unwrap();
    let (names, _) = tokio::runtime::Runtime::new().unwrap()
        .block_on(smartlol_client_lib::ddragon::load(&base.join("ddragon"), &bundle.ddragon_version));
    let champs: Vec<String> = bundle.champions.values().cloned().collect();
    eprintln!("{} champions, model: {}", champs.len(), bundle.ingame.is_some());
    let s = BundleStats { bundle: bundle.into(), profile: None, names: names.into() };
    let mut failures = Vec::new();
    for pos in ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY", "", "NONE"] {
        for c in &champs {
            for t in [0.0, 15.0, 90.0, 900.0, 2400.0] {
                let mut d = live(c, pos, &[]);
                d.game_data.game_time = t;
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let view = smartlol_client_lib::lcu::model::LiveGameView::from_data(&d, &Default::default());
                    s.live_advice(&d, &view)
                }));
                if r.is_err() { failures.push(format!("{c} {pos} t={t}")); }
            }
        }
    }
    assert!(failures.is_empty(), "{} panics, first: {:?}", failures.len(), &failures[..failures.len().min(10)]);
}

/// Every champion's build branches on a real bundle: well formed, with a first back.
#[test]
#[ignore = "needs a local schema v11 bundle"]
fn local_bundle_build_branches() {
    use smartlol_client_lib::buildpath::build_path;
    use std::collections::HashSet;
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let b = Bundle::open(&file).unwrap();
    let (names, _) = tokio::runtime::Runtime::new().unwrap()
        .block_on(smartlol_client_lib::ddragon::load(&base.join("ddragon"), &b.ddragon_version));
    let (mut paths, mut branches, mut backs, mut differ) = (0, 0, 0, 0);
    for &(c, r) in b.champ_role.iter().filter(|(_, x)| x.games >= 3000).map(|(k, _)| k) {
        let Some(p) = build_path(&b, &names, c, r, &[], &HashSet::new(), false) else { continue };
        let show = matches!((c, r), (103, Role::Middle) | (13, Role::Middle) | (222, Role::Bottom) | (81, Role::Bottom) | (64, Role::Jungle) | (122, Role::Top) | (412, Role::Utility));
        paths += 1;
        let step = |s: &[smartlol_client_lib::buildpath::BuildStep], k: &str| s.iter().find(|x| x.kind == k).map(|x| x.options.clone()).unwrap_or_default();
        let ids = |o: &[smartlol_client_lib::buildpath::BuildOption]| o.iter().map(|x| x.item_id).collect::<Vec<_>>();
        if show { eprintln!("== {} {:?}", b.name(c), r); }
        for x in &p.branches {
            branches += 1;
            let back = step(&x.steps, "back");
            backs += usize::from(!back.is_empty());
            assert!(back.len() <= 4 && back.windows(2).all(|w| w[0].gold <= w[1].gold), "{c} {r:?}");
            assert_eq!(ids(&step(&x.steps, "item1")), ids(&step(&p.steps, "item1")));
            for k in ["item2", "item3"] {
                assert!(!ids(&step(&x.steps, k)).contains(&x.item_id), "{c} {r:?} {k}");
            }
            assert!(!ids(&x.late).contains(&x.item_id));
            differ += usize::from(ids(&step(&x.steps, "item2")) != ids(&step(&p.steps, "item2")));
            if show {
                let t = |k: &str| step(&x.steps, k).iter().map(|o| format!("{} {:.0}g {:+.1} n={}", o.item_name, o.gold, o.wpa, o.games)).collect::<Vec<_>>().join(" | ");
                eprintln!("  {}\n     back:  {}\n     boots: {}\n     2nd:   {}\n     runes: {:?}", names.item(x.item_id), t("back"), t("boots"), t("item2"),
                    x.keystones.iter().take(3).map(|k| format!("{} {:.0}%", names.rune(k.keystone as i32), k.share * 100.0)).collect::<Vec<_>>());
            }
        }
    }
    eprintln!("{paths} builds, {branches} branches, {backs} with a first back, {differ} with other 2nd items than the default");
    assert!(branches > 0 && backs == branches);
}

/// Every champion on a real bundle, in game: nothing the game forbids next to what I hold, and
/// where the best 1st item goes when another one is bought first.
#[test]
#[ignore = "needs a local schema v11 bundle"]
fn local_bundle_live_builds_respect_what_i_hold() {
    use smartlol_client_lib::{buildpath::live_path, exclusive::clashes};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let b = Bundle::open(&file).unwrap();
    let (names, _) = tokio::runtime::Runtime::new().unwrap()
        .block_on(smartlol_client_lib::ddragon::load(&base.join("ddragon"), &b.ddragon_version));
    let (mut skipped, mut best, mut offered, mut never) = (0, 0, 0, 0);
    for &(c, r) in b.champ_role.iter().filter(|(_, x)| x.games >= 3000).map(|(k, _)| k) {
        let path = |bag: &[i32]| live_path(&b, &names, c, r, &[], bag).unwrap();
        let empty = path(&[]);
        assert_eq!(empty.steps.iter().find(|s| s.status == "current").unwrap().kind, "start", "{c} {r:?}");
        let firsts: Vec<i32> = empty.steps.iter().find(|s| s.kind == "item1").unwrap().options.iter().map(|o| o.item_id).collect();
        for &bought in &firsts {
            let p = path(&[bought]);
            let at = |k: &str| p.steps.iter().find(|s| s.kind == k).map(|s| s.options.clone()).unwrap_or_default();
            assert_eq!(at("item1")[0].item_id, bought);
            for o in at("item2").iter().chain(&at("item3")).chain(&p.late) {
                assert!(!clashes(&b.item_groups, &names, o.item_id, &[bought]), "{c} {r:?}: {} after {}", o.item_name, names.item(bought));
            }
            if bought != firsts[0] {
                skipped += 1;
                match at("item2").iter().position(|o| o.item_id == firsts[0]) {
                    Some(0) => best += 1,
                    Some(_) => offered += 1,
                    None if clashes(&b.item_groups, &names, firsts[0], &[bought]) => never += 1,
                    None => {}
                }
            }
        }
    }
    // A build with a Tear item asks for the Tear until I hold it, and has it on the first back.
    let (mut tears, mut on_back) = (0, 0);
    let mut orders: std::collections::BTreeMap<String, u32> = Default::default();
    for &(c, r) in b.champ_role.iter().filter(|(_, x)| x.games >= 3000).map(|(k, _)| k) {
        let p = live_path(&b, &names, c, r, &[], &[1056]).unwrap();
        for x in p.branches.iter().filter(|x| x.early.as_ref().is_some_and(|e| e.item_id != 3070)) {
            let e = x.early.as_ref().unwrap();
            eprintln!("ahead: {} {r:?}, {} first: {} for {} {:?}", b.name(c), names.item(x.item_id), e.item_name, e.for_name, e.share);
        }
        let order = |s: &[smartlol_client_lib::buildpath::BuildStep]| s.iter().map(|s| s.kind.as_str()).filter(|k| matches!(*k, "item1" | "boots" | "item2")).collect::<Vec<_>>().join(" ");
        *orders.entry(order(&p.steps)).or_insert(0) += 1;
        if [(777, Role::Middle), (107, Role::Jungle), (350, Role::Utility), (103, Role::Middle)].contains(&(c, r)) {
            eprintln!("order: {} {r:?} {}", b.name(c), order(&p.steps));
        }
        for x in p.branches.iter().filter(|x| x.early.as_ref().is_some_and(|e| e.item_id == 3070)) {
            tears += 1;
            if let Some(s) = x.steps.iter().find(|s| s.kind == "back") {
                assert!(s.options.len() <= 4 && s.options.iter().any(|o| o.item_id == 3070 || o.extra_ids.contains(&3070)), "{c} {r:?} {}", x.item_id);
                on_back += 1;
            }
            let after = live_path(&b, &names, c, r, &[], &[x.item_id, 3070]).unwrap();
            // Holding the Tear, another part may be next (Lost Chapter), never a second Tear.
            if let Some(e) = &after.early {
                eprintln!("after the Tear: {} {r:?}, {} first: {} for {} {:?}", b.name(c), names.item(x.item_id), e.item_name, e.for_name, e.share);
                assert!(e.item_id != 3070 && e.share.is_some(), "{c} {r:?} {}", x.item_id);
            }
            if [(69, Role::Middle), (45, Role::Middle), (13, Role::Middle), (81, Role::Bottom)].contains(&(c, r)) {
                eprintln!("{} {r:?}, {} first: {:?}", b.name(c), names.item(x.item_id), x.steps.iter().filter(|s| s.kind == "back").flat_map(|s| s.options.iter().map(|o| format!("{} {:.0}g {:+.1}", o.item_name, o.gold, o.wpa))).collect::<Vec<_>>());
            }
        }
    }
    eprintln!("order of the first steps: {orders:?}");
    eprintln!("builds that need a Tear: {tears}, with a first back {on_back}");
    assert!(tears > 20);
    // Kai'Sa: progress and late items per 1st item.
    for first in [6672, 3032] {
        let mut p = live_path(&b, &names, 145, Role::Bottom, &[], &[first, 3006, 3124]).unwrap();
        smartlol_client_lib::evolve::mark(&names, &mut p, &[first, 3006, 3124], 12);
        eprintln!("Kai'Sa {}: {:?}", names.item(first), p.evolve.iter().map(|e| format!("{} {:.0}/{:.0}", e.ability, e.have, e.need)).collect::<Vec<_>>());
        for s in p.steps.iter().filter(|s| s.status == "current") {
            eprintln!("  {}: {:?}", s.kind, s.options.iter().map(|o| format!("{} {:?}", o.item_name, o.evolves)).collect::<Vec<_>>());
        }
        eprintln!("  late: {:?}", p.late.iter().map(|o| format!("{} {:+.1} {:?}", o.item_name, o.wpa, o.evolves)).collect::<Vec<_>>());
        assert_eq!(p.evolve.len(), 3);
    }
    eprintln!("best 1st item skipped {skipped}x: still the best 2nd item {best}, among the options {offered}, forbidden {never}");
}

/// Lists the UI renders keyed ({#each ... (key)}) must not repeat a key: Svelte stops
/// updating the screen on a duplicate. Walks the JSON the UI gets.
fn dup_keys(v: &serde_json::Value, path: &str, out: &mut Vec<String>) {
    use serde_json::Value;
    match v {
        Value::Array(a) => {
            // Rendered by position (each ... (i)): repeats there are fine.
            let by_index = [".options", ".runeOptions", ".spellOptions", ".components", ".late", ".members", ".enemies", ".pairs", ".nextItems", "Bans"];
            if by_index.iter().any(|e| path.ends_with(e)) {
                for x in a { dup_keys(x, &format!("{path}[]"), out); }
                return;
            }
            for key in ["championId", "itemId", "kind", "cellId", "part"] {
                let ks: Vec<String> = a.iter().filter_map(|x| x.get(key).map(|k| k.to_string())).collect();
                if ks.len() == a.len() && !ks.is_empty() {
                    let mut seen = std::collections::HashSet::new();
                    for k in &ks {
                        if !seen.insert(k) {
                            out.push(format!("{path} by {key}: {k}"));
                        }
                    }
                }
            }
            let pk: Vec<String> = a.iter().filter_map(|x| Some(format!("{}-{}", x.get("meChampionId")?, x.get("duoChampionId")?))).collect();
            if !pk.is_empty() && pk.len() == a.len() {
                let mut seen = std::collections::HashSet::new();
                for k in &pk { if !seen.insert(k) { out.push(format!("{path} pair {k}")); } }
            }
            for x in a { dup_keys(x, &format!("{path}[]"), out); }
        }
        Value::Object(o) => for (k, x) in o { dup_keys(x, &format!("{path}.{k}"), out) },
        _ => {}
    }
}

#[test]
#[ignore]
fn local_bundle_keyed_lists_are_unique() {
    use smartlol_client_lib::stats::{BundleStats, StatsProvider};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let bundle = Bundle::open(&file).unwrap();
    let (names, _) = tokio::runtime::Runtime::new().unwrap()
        .block_on(smartlol_client_lib::ddragon::load(&base.join("ddragon"), &bundle.ddragon_version));
    let champs: Vec<(i32, String)> = bundle.champions.iter().map(|(k, v)| (*k, v.clone())).collect();
    let profile = Profile::open(&base.join("profiles").join("profile.sqlite")).ok();
    let s = BundleStats { bundle: bundle.into(), profile, names: names.into() };
    let sess: smartlol_client_lib::lcu::model::ChampSelectSession =
        serde_json::from_str(include_str!("fixtures/champ_select_session.json")).unwrap();
    let me: smartlol_client_lib::lcu::model::CurrentSummoner =
        serde_json::from_str(include_str!("fixtures/current_summoner.json")).unwrap();
    let base_v = ChampSelectView::from_session(&sess, &me, &Default::default());
    let mut found = std::collections::BTreeMap::<String, String>::new();
    for role in ["top", "jungle", "middle", "bottom", "utility"] {
        for (id, name) in &champs {
            for locked in [false, true] {
                let mut v = base_v.clone();
                v.my_role = role.into();
                v.my_locked = locked;
                for p in v.my_team.iter_mut().filter(|p| p.is_me) {
                    p.role = role.into();
                    if locked { p.champion_id = *id; p.hover_champion_id = 0 } else { p.champion_id = 0; p.hover_champion_id = *id }
                }
                let a = s.draft_advice(&v);
                let mut out = Vec::new();
                dup_keys(&serde_json::to_value(&a).unwrap(), "draft", &mut out);
                for o in out { found.entry(o).or_insert_with(|| format!("{name} {role} locked={locked}")); }
            }
            let mut d = live(name, &role.to_uppercase(), &[]);
            d.game_data.game_time = 600.0;
            let view = smartlol_client_lib::lcu::model::LiveGameView::from_data(&d, &Default::default());
            let mut out = Vec::new();
            dup_keys(&serde_json::to_value(s.live_advice(&d, &view)).unwrap(), "live", &mut out);
            for o in out { found.entry(o).or_insert_with(|| format!("{name} {role} live")); }
        }
    }
    for (k, ex) in &found { eprintln!("DUP {k}   e.g. {ex}"); }
    assert!(found.is_empty(), "{} duplicate-key kinds", found.len());
}

/// Instant review of a real game saved from the client's match history (others' identities
/// removed): `SMARTLOL_LASTGAME=<dir with game.json, timeline.json, me.txt>`.
#[test]
#[ignore]
fn local_bundle_instant_review_of_a_saved_game() {
    use smartlol_client_lib::instant::{build, Who};
    let Ok(dir) = std::env::var("SMARTLOL_LASTGAME").map(PathBuf::from) else {
        eprintln!("skipped: set SMARTLOL_LASTGAME to a saved game");
        return;
    };
    let read = |f: &str| -> serde_json::Value {
        // PowerShell writes UTF-8 with a BOM.
        let s = std::fs::read_to_string(dir.join(f)).unwrap();
        serde_json::from_str(s.trim_start_matches('\u{feff}')).unwrap()
    };
    let (game, timeline) = (read("game.json"), read("timeline.json"));
    let me = std::fs::read_to_string(dir.join("me.txt")).unwrap().trim_start_matches('\u{feff}').trim().to_string();
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let bundle = Bundle::open(&file).unwrap();
    let who = Who { me_puuid: me, ..Default::default() };
    let r = build(&bundle, &game, &timeline, &who, &|c| bundle.champions.get(&c).cloned().unwrap_or_default())
        .expect("my game");
    eprintln!("{} {} win={} pre={:?} end={:?}", r.game.match_id, r.game.players[0].champion_name, r.game.win, r.game.p_pre, r.p_end);
    for p in r.wp.iter().step_by(3) {
        eprintln!("  min {:>2}: {:.0}%", p[0], 100.0 * p[1]);
    }
    for s in &r.swings {
        eprintln!("  swing min {}: {:+.1} pp, kills {}-{}, {:?}", s.minute, s.delta, s.kills_us, s.kills_them, s.objectives);
    }
    assert!(r.wp.len() >= 10 && r.swings.len() == 4);
    let (last, win) = (r.p_end.unwrap(), r.game.win);
    assert!(if win { last > 0.5 } else { last < 0.5 }, "the curve ends on the result's side");
}

/// Phase plans over every common lane matchup of a real bundle: a believable mix of stances, and
/// what is good for one side is bad for the other.
#[test]
#[ignore = "needs a local bundle"]
fn local_bundle_phase_plans() {
    use smartlol_client_lib::draft::{DraftContext, Slot};
    use smartlol_client_lib::plan::{game_plan, GamePlan};
    use std::collections::{BTreeMap, HashSet};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let b = Bundle::open(&file).unwrap();
    let (names, _) = tokio::runtime::Runtime::new().unwrap()
        .block_on(smartlol_client_lib::ddragon::load(&base.join("ddragon"), &b.ddragon_version));
    eprintln!("per-phase kills: {}", !b.lane_phase.is_empty());
    let top = |r: Role| {
        let mut v: Vec<(u32, i32)> = b.champ_role.iter().filter(|(k, _)| k.1 == r).map(|(k, x)| (x.games, k.0)).collect();
        v.sort_by(|a, b| b.cmp(a));
        v.into_iter().map(|x| x.1).take(30).collect::<Vec<_>>()
    };
    let pool: Vec<Vec<i32>> = Role::ALL.iter().map(|r| top(*r)).collect();
    let plan = |me: Role, ours: &[Slot], theirs: &[Slot]| -> GamePlan {
        let ctx = DraftContext {
            blue: true, my_role: Some(me), my_champ: ours.iter().find(|s| s.role == me).unwrap().champ,
            allies: ours.iter().filter(|s| s.role != me).copied().collect(), enemies: theirs.to_vec(),
            unavailable: HashSet::new(), enemy_roles: vec![],
        };
        game_plan(&b, &names, &ctx, true).unwrap()
    };
    let mut mix: BTreeMap<String, u32> = BTreeMap::new();
    let (mut n, mut changes, mut shown) = (0, 0, 0);
    for (ri, &role) in Role::ALL.iter().enumerate() {
        for i in 0..30 {
            for j in (0..30).step_by(4).filter(|j| *j != i) {
                let team = |k: usize| Role::ALL.iter().enumerate().map(|(x, r)| Slot { champ: pool[x][if x == ri { k } else { (k * 7 + x * 3) % 30 }], role: *r }).collect::<Vec<_>>();
                let (ours, theirs) = (team(i), team(j));
                let p = plan(role, &ours, &theirs);
                assert_eq!(p.phases.len(), 5, "{role:?} {i} {j}");
                assert!(p.first_back.is_some() && p.spike.as_ref().is_some_and(|s| s.minute.is_some()), "{} {role:?}", p.champion);
                let q = plan(role, &theirs, &ours);
                for (x, y) in p.phases.iter().zip(&q.phases) {
                    assert!(!(x.tone == "good" && y.tone == "good") || role == Role::Jungle || x.stance == "All-in" || y.stance == "All-in"
                        || x.stance == "Poke" || y.stance == "Poke", "{} vs {}: {x:?} {y:?}", p.champion, q.champion);
                    *mix.entry(format!("{:?} {} {}", role, x.key, x.stance)).or_insert(0) += 1;
                }
                changes += usize::from(p.phases[..3].iter().any(|x| x.tone != p.phases[0].tone));
                n += 1;
                if i < 2 && j == 4 && shown < 12 {
                    shown += 1;
                    eprintln!("== {} {role:?} vs {:?}; first back {:?}; spike {:?}", p.champion, p.against, p.first_back.as_ref().map(|f| (&f.name, f.gold)), p.spike);
                    for x in &p.phases { eprintln!("   {:>2}-{:<2} {:<10} {}", x.from, x.to, x.stance, x.why); }
                }
            }
        }
    }
    let per_role = n / 5;
    for (k, v) in &mix { eprintln!("{k}: {}%", v * 100 / per_role); }
    eprintln!("{n} plans, {}% change tone during the lane", changes * 100 / n as usize);
}

/// One real answer from the tips model for a full draft: tips for every phase. Costs a call, so only
/// with SMARTLOL_LIVE_TIPS=1.
#[test]
#[ignore = "asks the tips model"]
fn live_tips_cover_the_phases() {
    if std::env::var("SMARTLOL_LIVE_TIPS").is_err() {
        return;
    }
    use smartlol_client_lib::draft::{DraftContext, Slot};
    use smartlol_client_lib::tips;
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let config = PathBuf::from(std::env::var("APPDATA").unwrap()).join("nl.smartlol.client");
    let file = std::env::var("SMARTLOL_BUNDLE").map(PathBuf::from).unwrap_or(base.join("bundles").join("16.24.sqlite"));
    let b = Bundle::open(&file).unwrap();
    let team = |c: [i32; 5]| Role::ALL.iter().zip(c).map(|(r, champ)| Slot { champ, role: *r }).collect::<Vec<_>>();
    // Gnar, Lee Sin, Ahri (me), Jinx, Thresh against Darius, Viego, Zed, Caitlyn, Leona.
    let ctx = DraftContext {
        blue: true, my_role: Some(Role::Middle), my_champ: 103,
        allies: team([150, 64, 103, 222, 412]).into_iter().filter(|s| s.role != Role::Middle).collect(),
        enemies: team([122, 234, 238, 51, 89]),
        unavailable: Default::default(), enemy_roles: vec![],
    };
    let out = tokio::runtime::Runtime::new().unwrap().block_on(async {
        let (names, _) = smartlol_client_lib::ddragon::load(&base.join("ddragon"), &b.ddragon_version).await;
        let mut v = tips::draft_context(&b, &names, None, &ctx).unwrap();
        eprintln!("{:#}", v["plan"]);
        tips::attach_kits(&mut v, &base.join("ddragon")).await;
        let key = smartlol_client_lib::summary::api_key(&config).expect("no API key");
        let t = std::time::Instant::now();
        let r = tips::generate(&key, &v).await.unwrap();
        eprintln!("{:.1} s", t.elapsed().as_secs_f64());
        r
    });
    for t in &out {
        eprintln!("[{}] {}: {}", t.phase, t.topic, t.text);
    }
    for p in ["first", "six", "end", "mid", "late"] {
        assert!(out.iter().any(|t| t.phase == p), "no tip for {p}");
    }
}
