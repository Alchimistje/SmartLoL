//! Deserialization + sanitization tests against synthetic fixtures.
//! The fixtures use made-up names (TestMe, TestDuo, Stranger*) only.

use smartlol_client_lib::lcu::model::*;

const SESSION: &str = include_str!("fixtures/champ_select_session.json");
const LOBBY: &str = include_str!("fixtures/lobby.json");
const SUMMONER: &str = include_str!("fixtures/current_summoner.json");
const GAME: &str = include_str!("fixtures/allgamedata.json");
const WAMP: &str = include_str!("fixtures/wamp_event.json");

fn me() -> CurrentSummoner {
    serde_json::from_str(SUMMONER).unwrap()
}

fn party() -> Party {
    let lobby: Lobby = serde_json::from_str(LOBBY).unwrap();
    Party::from_lobby(&lobby, &me().puuid)
}

#[test]
fn current_summoner_deserializes() {
    let s = me();
    assert_eq!(s.riot_id(), "TestMe#EUW");
    assert_eq!(s.summoner_level, 321);
}

#[test]
fn a_hover_on_your_turn_is_not_a_pick() {
    let mut s: ChampSelectSession = serde_json::from_str(include_str!("fixtures/champ_select_session.json")).unwrap();
    // My turn: the client puts my hover in the slot while the action is still open.
    s.my_team[2].champion_id = 238;
    let v = ChampSelectView::from_session(&s, &Default::default(), &Default::default());
    let me = v.my_team.iter().find(|p| p.is_me).unwrap();
    assert_eq!((me.champion_id, me.hover_champion_id), (0, 238));
    assert_eq!(v.my_team[1].champion_id, 64, "a completed pick stays a pick");
    assert!(v.on_rift && !v.bans_left);

    // Every ban made, but a second ban round to come.
    s.actions.push(vec![smartlol_client_lib::lcu::model::ChampSelectAction { kind: "ban".into(), ..Default::default() }]);
    assert!(ChampSelectView::from_session(&s, &Default::default(), &Default::default()).bans_left);
    // Planning: no actions yet, so the bans are still ahead.
    s.actions.clear();
    s.timer.phase = "PLANNING".into();
    assert!(ChampSelectView::from_session(&s, &Default::default(), &Default::default()).bans_left);
    s.timer.phase = "BAN_PICK".into();
    s.bench_enabled = true;
    let aram = ChampSelectView::from_session(&s, &Default::default(), &Default::default());
    assert!(!aram.bans_left && !aram.on_rift);
}

#[test]
fn lobby_gives_party_with_duo() {
    let p = party();
    assert_eq!(p.queue_id, 420);
    assert_eq!(p.members.len(), 2);
    assert!(p.members[0].is_me && p.members[0].is_leader);
    assert_eq!(p.members[1].riot_id, "TestDuo#EUW");
    assert!(p.is_duo_puuid("puuid-duo-0001"));
    assert!(!p.is_duo_puuid("puuid-me-0000"));
    assert!(!p.is_duo_puuid(""));
    // PUUIDs are never serialized to the UI.
    assert!(!serde_json::to_string(&p).unwrap().contains("puuid"));
}

#[test]
fn champ_select_session_view() {
    let s: ChampSelectSession = serde_json::from_str(SESSION).unwrap();
    assert_eq!(s.local_player_cell_id, 2);
    assert_eq!(s.my_team.len(), 5);
    assert_eq!(s.their_team.len(), 5);

    let v = ChampSelectView::from_session(&s, &me(), &party());
    assert_eq!(v.phase, "BAN_PICK");
    assert_eq!(v.my_role, "middle");
    assert_eq!(v.my_bans, vec![86]);
    assert_eq!(v.their_bans, vec![99]);

    let mine = v.my_team.iter().find(|p| p.is_me).unwrap();
    assert_eq!(mine.cell_id, 2);
    assert_eq!(mine.champion_id, 0);
    assert_eq!(mine.hover_champion_id, 238);
    assert_eq!(mine.riot_id.as_deref(), Some("TestMe#EUW"));

    let duo = v.my_team.iter().find(|p| p.is_duo).unwrap();
    assert_eq!(duo.cell_id, 1);
    assert_eq!(duo.champion_id, 64);
    assert_eq!(duo.riot_id.as_deref(), Some("TestDuo#EUW"));

    // Ally hover visible to me in the client.
    assert_eq!(v.my_team[0].hover_champion_id, 25);
    assert_eq!(v.their_team[0].champion_id, 222);

    let action = v.current_action.as_ref().unwrap();
    assert_eq!(action.kind, "pick");
    assert!(action.is_mine);
}

#[test]
fn champ_select_view_leaks_no_foreign_identity() {
    let s: ChampSelectSession = serde_json::from_str(SESSION).unwrap();
    let v = ChampSelectView::from_session(&s, &me(), &party());
    let json = serde_json::to_string(&v).unwrap();
    for leak in ["Stranger", "puuid", "summonerId", "2001", "2002"] {
        assert!(!json.contains(leak), "view leaks {leak}: {json}");
    }
    let named: Vec<_> = v.my_team.iter().chain(&v.their_team).filter(|p| p.riot_id.is_some()).collect();
    assert_eq!(named.len(), 2, "only me and duo carry a name");
}

#[test]
fn champ_select_without_party_has_no_duo() {
    let s: ChampSelectSession = serde_json::from_str(SESSION).unwrap();
    let v = ChampSelectView::from_session(&s, &me(), &Party::default());
    assert!(v.my_team.iter().all(|p| !p.is_duo));
    assert!(v.my_team.iter().any(|p| p.is_me));
}

#[test]
fn bans_fall_back_to_bans_object() {
    let s: ChampSelectSession = serde_json::from_str(
        r#"{"localPlayerCellId":0,"bans":{"myTeamBans":[10,0],"theirTeamBans":[20]},"myTeam":[{"cellId":0}]}"#,
    )
    .unwrap();
    let v = ChampSelectView::from_session(&s, &CurrentSummoner::default(), &Party::default());
    assert_eq!(v.my_bans, vec![10]);
    assert_eq!(v.their_bans, vec![20]);
}

#[test]
fn live_client_view() {
    let d: AllGameData = serde_json::from_str(GAME).unwrap();
    assert_eq!(d.all_players.len(), 5);
    let v = LiveGameView::from_data(&d, &party());
    assert_eq!(v.game_mode, "CLASSIC");
    assert!((v.game_time - 812.3).abs() < 1e-9);
    assert!((v.my_gold - 1234.5).abs() < 1e-9);
    assert!(v.i_am_dead);
    assert_eq!(v.allies.len(), 3);
    assert_eq!(v.enemies.len(), 2);

    let me = v.allies.iter().find(|p| p.is_me).unwrap();
    assert_eq!(me.champion_name, "Zed");
    assert_eq!((me.kills, me.deaths, me.assists, me.cs), (4, 3, 2, 98));
    assert_eq!(me.position, "middle");
    // Items sorted by slot.
    assert_eq!(me.items.iter().map(|i| i.item_id).collect::<Vec<_>>(), vec![1036, 3142]);

    let duo = v.allies.iter().find(|p| p.is_duo).unwrap();
    assert_eq!(duo.champion_name, "Lee Sin");
    assert_eq!(duo.riot_id.as_deref(), Some("TestDuo#EUW"));

    // Everyone keeps the name the game shows.
    assert!(v.enemies.iter().all(|p| !p.is_ally && p.riot_id.as_deref().is_some_and(|n| n.starts_with("Stranger"))));
}

#[test]
fn live_view_has_no_timers() {
    let d: AllGameData = serde_json::from_str(GAME).unwrap();
    let json = serde_json::to_string(&LiveGameView::from_data(&d, &party())).unwrap();
    assert!(!json.contains("respawn"), "{json}");
}

#[test]
fn live_client_spectator_without_active_player() {
    let d: AllGameData = serde_json::from_str(r#"{"allPlayers":[{"championName":"Jinx","team":"CHAOS"}]}"#).unwrap();
    let v = LiveGameView::from_data(&d, &Party::default());
    assert!(!v.i_am_dead);
    assert_eq!(v.enemies.len(), 1);
    assert_eq!(v.enemies[0].riot_id, None, "no name: nothing to show");
}

#[test]
fn wamp_event_parses() {
    let ev = parse_wamp_event(WAMP).unwrap();
    assert_eq!(ev.uri, "/lol-gameflow/v1/gameflow-phase");
    assert_eq!(ev.event_type, "Update");
    assert_eq!(ev.data.as_str(), Some("ChampSelect"));
    assert!(parse_wamp_event("[0, \"session\", 1, \"server\"]").is_none());
    assert!(parse_wamp_event("not json").is_none());
    assert!(parse_wamp_event("").is_none());
}

#[test]
fn ended_game_is_kept_for_post_game() {
    use smartlol_client_lib::state::AppState;
    use smartlol_client_lib::stats::MockStats;
    let mut d: AllGameData = serde_json::from_str(GAME).unwrap();
    d.events.events.push(LiveEvent { event_name: "GameEnd".into(), event_time: 1500.0, result: "Lose".into(), ..Default::default() });
    let st = AppState::new(std::sync::Arc::new(MockStats { bundle_dir: "test".into() }));
    let mut g = st.inner.lock().unwrap();
    st.set_live(&mut g, Some(d));
    assert!(g.snapshot.last_game.is_none());
    st.set_live(&mut g, None);
    assert!(g.snapshot.live.is_none());
    let pg = g.snapshot.last_game.as_ref().expect("post game kept");
    assert_eq!(pg.win, Some(false));
    assert!(pg.view.allies.iter().any(|p| p.is_me));
    // A second None (phase changes after the game) keeps it.
    st.set_live(&mut g, None);
    assert!(g.snapshot.last_game.is_some());
}
