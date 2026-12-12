//! M4 review reader against a synthetic review.sqlite, plus a smoke test on
//! the real one from the NAS (skipped when the share is unreachable).

use std::path::{Path, PathBuf};

use rusqlite::Connection;
use smartlol_client_lib::review::Review;
use smartlol_client_lib::summary;

fn tmp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("smartlol-review-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Game A (newest): me + duo on red, won. Game B: duo alone on blue, lost.
fn synthetic(dir: &Path) -> PathBuf {
    let p = dir.join("review.sqlite");
    let db = Connection::open(&p).unwrap();
    db.execute_batch(
        r#"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta VALUES ('schema_version','1'),('built_ts','1796144959'),('bundle','16.23.sqlite'),('review_days','45');
        CREATE TABLE games (match_id TEXT, owner TEXT, start_ts INTEGER, queue INTEGER, duration_s INTEGER, champion_id INTEGER,
            role TEXT, team INTEGER, win INTEGER, kills INTEGER, deaths INTEGER, assists INTEGER, cs INTEGER, p_pre REAL,
            PRIMARY KEY (match_id, owner));
        INSERT INTO games VALUES
            ('A','duo',2000,420,1800,64,'JUNGLE',200,1,3,2,9,150,0.55),
            ('A','me',2000,420,1800,238,'MIDDLE',200,1,8,1,4,210,0.55),
            ('B','duo',1000,420,1500,64,'JUNGLE',100,0,1,6,3,120,0.48);
        CREATE TABLE wp (match_id TEXT, minute INTEGER, p_blue REAL, PRIMARY KEY (match_id, minute));
        INSERT INTO wp VALUES ('A',1,0.5),('A',10,0.6),('A',30,0.1),('B',1,0.5),('B',25,0.2);
        CREATE TABLE swings (match_id TEXT, minute INTEGER, delta_blue REAL, kills_blue INTEGER, kills_red INTEGER, objectives TEXT,
            PRIMARY KEY (match_id, minute));
        INSERT INTO swings VALUES ('A',10,0.12,2,0,'grubs:blue,grubs:blue'),('A',22,-0.21,0,3,'dragons:red,towers:red');
        CREATE TABLE items (match_id TEXT, owner TEXT, slot INTEGER, item_id INTEGER, minute REAL, wpa REAL, games INTEGER,
            best_item_id INTEGER, best_wpa REAL, best_games INTEGER, PRIMARY KEY (match_id, owner, slot));
        INSERT INTO items VALUES
            ('A','me',1,3142,11.5,0.01,700,6694,0.03,300),
            ('A','me',0,3158,9.0,NULL,20,NULL,NULL,NULL),
            ('A','duo',1,6692,13.0,-0.02,400,6692,-0.02,400);
        "#,
    )
    .unwrap();
    p
}

#[test]
fn reads_and_orients_to_my_team() {
    let dir = tmp_dir("synthetic");
    let r = Review::open(&synthetic(&dir)).unwrap();
    let info = r.info();
    assert_eq!((info.games, info.built_ts, info.review_days), (2, 1796144959, 45));
    let champ = |id: i32| format!("C{id}");
    let item = |id: i32| format!("I{id}");

    let list = r.list(10, &champ);
    assert_eq!(list.iter().map(|g| g.match_id.as_str()).collect::<Vec<_>>(), vec!["A", "B"]);
    assert_eq!(list[0].players.iter().map(|p| p.owner.as_str()).collect::<Vec<_>>(), vec!["me", "duo"]);
    assert_eq!(list[0].players[0].champion_name, "C238");
    assert!(list[0].win && !list[1].win);

    // Red side: probabilities and swings flip to my team's view.
    let a = r.game("A", &champ, &item).unwrap();
    assert!(!a.blue);
    assert_eq!(a.wp, vec![[1.0, 0.5], [10.0, 0.4], [30.0, 0.9]]);
    assert_eq!(a.p_end, Some(0.9));
    assert!((a.swings[0].delta + 12.0).abs() < 1e-9);
    assert_eq!((a.swings[0].kills_us, a.swings[0].kills_them), (0, 2));
    assert!(!a.swings[0].objectives[0].ours && a.swings[0].objectives[0].count == 2);
    assert!(a.swings[1].objectives.iter().all(|o| o.ours));
    // Items: me first, by slot; null WPA / best stay None.
    assert_eq!(a.items.iter().map(|i| (i.owner.as_str(), i.slot)).collect::<Vec<_>>(), vec![("me", 0), ("me", 1), ("duo", 1)]);
    assert_eq!((a.items[0].wpa, a.items[0].best_item_name.clone()), (None, None));
    assert!((a.items[1].wpa.unwrap() - 1.0).abs() < 1e-9 && a.items[1].best_item_name.as_deref() == Some("I6694"));

    // Duo-only game on blue stays as-is.
    let b = r.game("B", &champ, &item).unwrap();
    assert!(b.blue && b.wp[1] == [25.0, 0.2] && b.items.is_empty() && b.swings.is_empty());
    assert!(r.game("nope", &champ, &item).is_none());

    // Summary payload: numbers + champion/item names only, no ids of people or the match.
    let body = summary::request_body(&a).to_string();
    assert!(body.contains("claude-haiku-5-5") && body.contains("\"cache_control\"") && body.contains("C238"));
    assert!(!body.contains("\"A\"") && !body.contains("match_id") && !body.contains("riot"));
}

#[test]
fn rejects_missing_schema() {
    let dir = tmp_dir("schema");
    let p = synthetic(&dir);
    Connection::open(&p).unwrap().execute("DELETE FROM meta WHERE key='schema_version'", []).unwrap();
    assert!(Review::open(&p).is_err());
}

#[test]
fn real_review_smoke() {
    let share = Path::new(r"\\10.11.4.1\SmartLoLData\profiles");
    if !share.join("review.sqlite").exists() {
        eprintln!("share unreachable, skipping real review test");
        return;
    }
    let local = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("review-real");
    let synced = smartlol_client_lib::sync::sync_review(share, &local).unwrap().expect("review");
    let t = std::time::Instant::now();
    let r = Review::open(&synced.path).unwrap();
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    let champ = |id: i32| format!("C{id}");
    let list = r.list(30, &champ);
    assert!(!list.is_empty());
    let g = r.game(&list[0].match_id, &champ, &champ).unwrap();
    assert!(g.wp.iter().all(|p| (0.0..=1.0).contains(&p[1])));
    // A finished game's curve should end on the right side of 50 %.
    let decided = list
        .iter()
        .filter_map(|l| r.game(&l.match_id, &champ, &champ))
        .filter(|g| g.p_end.is_some_and(|p| (p > 0.5) == g.game.win))
        .count();
    eprintln!("real review: {} games, opened in {ms:.1} ms, {decided}/{} curves end on the winning side", r.info().games, list.len());
    assert!(decided * 10 >= list.len() * 8);
}

#[test]
fn form_report_scores_against_the_benchmark() {
    use smartlol_client_lib::form::{report, Bench};
    let dir = tmp_dir("form");
    let p = synthetic(&dir);
    {
        let db = Connection::open(&p).unwrap();
        db.execute_batch(
            r#"
            CREATE TABLE form (match_id TEXT, owner TEXT, metric TEXT, value REAL, PRIMARY KEY (match_id, owner, metric));
            INSERT INTO form VALUES
                ('A','me','cs10',90),('A','me','deaths14',0),('A','duo','cs10',40),
                ('B','duo','cs10',50),('B','duo','deaths14',4),('B','stranger','cs10',99);
            "#,
        )
        .unwrap();
    }
    let r = Review::open(&p).unwrap();
    let champ = |id: i32| format!("C{id}");
    let bench = |_c: i32, _r: &str, m: &str| match m {
        "cs10" => Some(Bench { games: 100, avg: 70.0, sd: 10.0 }),
        "deaths14" => Some(Bench { games: 100, avg: 1.0, sd: 1.0 }),
        _ => None,
    };
    let me = report(&r, "me", 20, &bench, &champ);
    assert_eq!((me.games, me.wins), (1, 1));
    let cs = me.metrics.iter().find(|m| m.key == "cs10").unwrap();
    assert!((cs.z - 2.0).abs() < 1e-9 && cs.percentile > 95.0);
    let d = me.metrics.iter().find(|m| m.key == "deaths14").unwrap();
    assert!(d.z > 0.0, "fewer early deaths is better");

    let duo = report(&r, "duo", 20, &bench, &champ);
    assert_eq!(duo.games, 2);
    let cs = duo.metrics.iter().find(|m| m.key == "cs10").unwrap();
    assert_eq!(cs.trend, vec![-2.0, -3.0], "oldest first");
    assert!(duo.focus.is_empty(), "too few games for focus points");
    assert_eq!(duo.champions.len(), 1);
}

/// Prints the real form report from the synced files: `cargo test --test review_test -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_form_report() {
    use smartlol_client_lib::bundle::{Bundle, Role};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let latest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(base.join("bundles").join("latest.json")).unwrap()).unwrap();
    let b = Bundle::open(&base.join("bundles").join(latest["file"].as_str().unwrap())).unwrap();
    let r = Review::open(&base.join("profiles").join("review.sqlite")).unwrap();
    let bench = |c: i32, role: &str, m: &str| {
        let role = Role::parse(role)?;
        b.bench.get(&(c, role, m.to_string())).or_else(|| b.bench_role.get(&(role, m.to_string()))).copied()
    };
    let champ = |id: i32| b.champions.get(&id).cloned().unwrap_or_default();
    let rep = smartlol_client_lib::form::report(&r, "me", 20, &bench, &champ);
    eprintln!("{} games, {} wins, focus {:?}", rep.games, rep.wins, rep.focus);
    for m in &rep.metrics {
        eprintln!("{:<20} mine {:>8.2} typical {:>8.2} z {:>5.2} pct {:>3.0} n {}", m.label, m.mine, m.typical, m.z, m.percentile, m.games);
    }
    for c in rep.champions.iter().take(6) {
        eprintln!("{:<12} {:<7} {}g {}w overall {:+.2}", c.champion_name, c.role, c.games, c.wins, c.overall);
    }
}

/// Prints the real duo report from the synced profile: `cargo test --test review_test real_duo -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_duo_report() {
    use smartlol_client_lib::bundle::{Bundle, Profile};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let latest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(base.join("bundles").join("latest.json")).unwrap()).unwrap();
    let b = Bundle::open(&base.join("bundles").join(latest["file"].as_str().unwrap())).unwrap();
    let p = Profile::open(&base.join("profiles").join("profile.sqlite")).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    for days in [None, Some(90)] {
        let r = smartlol_client_lib::together::report(Some(&b), &p, &|c| b.name(c), now, days);
        eprintln!("--- days {days:?}: {} stored rows, note {:?}", p.games.len(), r.note);
        eprintln!(
            "together {:?}  me solo {:?}  duo solo {:?}  opposed {}  lift {:?}",
            r.together, r.me_solo, r.duo_solo, r.opposed, r.lift_pp
        );
        for c in &r.roles {
            eprintln!("  {:<8} + {:<8} {}g {}w {:+.1}", c.me_role, c.duo_role, c.games, c.wins, c.score_pp);
        }
        for x in r.pairs.iter().take(10) {
            eprintln!(
                "  {:<12} {:<7} + {:<12} {:<7} {}g {}w {:+.1} syn {:?} {:?}",
                x.me_champion_name, x.me_role, x.duo_champion_name, x.duo_role, x.games, x.wins, x.score_pp, x.synergy_pp, x.tag
            );
        }
    }
}

/// Prints the real matchup report (my most-played role, champion and most-faced opponent):
/// `cargo test --test review_test real_matchup -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_matchup_report() {
    use smartlol_client_lib::bundle::{Bundle, Profile};
    let base = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("nl.smartlol.client");
    let latest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(base.join("bundles").join("latest.json")).unwrap()).unwrap();
    let b = Bundle::open(&base.join("bundles").join(latest["file"].as_str().unwrap())).unwrap();
    let p = Profile::open(&base.join("profiles").join("profile.sqlite")).unwrap();
    eprintln!(
        "bundle v{} {}: {} lane-curve keys, {} lane-fight keys; profile v{}, {} games, {} with opponent, {} with gd15",
        b.schema_version,
        b.patch,
        b.lane_curve.len(),
        b.lane_fight.len(),
        p.schema_version,
        p.games.len(),
        p.games.iter().filter(|g| g.opponent_id != 0).count(),
        p.games.iter().filter(|g| g.gd15.is_some()).count()
    );
    let r = smartlol_client_lib::matchup::report(&b, Some(&p), "me", None, 0, 0, &|c| b.name(c));
    eprintln!("{} {} vs {}: win {:?} counter {:?} note {:?}", r.role, r.me_name, r.enemy_name, r.win_chance, r.counter_pp, r.note);
    eprintln!("forecast {:?}", r.forecast);
    eprintln!("curve {:?}", r.curve.iter().map(|c| (c.minute, c.gd, c.games)).collect::<Vec<_>>());
    eprintln!("fight {:?}\nusual {:?}", r.fight, r.fight_usual);
    eprintln!("record {:?}\nwith {:?}", r.record, r.record_with);
    for f in &r.faced {
        eprintln!("  vs {:<12} {:?}", f.enemy_name, f.record);
    }
}
