//! User-clicked champ select actions: hover a pick, hover a ban, and lock a ban
//! the user confirmed in SmartLoL.
//!
//! Riot policy: nothing here runs without a click. A pick is only ever hovered
//! (declared), never locked; a ban is locked only after the user confirms that
//! exact champion. Only my own actions are touched.

use reqwest::Method;
use serde_json::json;

use crate::lcu::client::{LcuClient, LcuError};
use crate::lcu::model::{ChampSelectAction, ChampSelectSession};

const SESSION: &str = "/lol-champ-select/v1/session";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pick,
    Ban,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "pick" => Some(Kind::Pick),
            "ban" => Some(Kind::Ban),
            _ => None,
        }
    }
    fn as_str(self) -> &'static str {
        match self {
            Kind::Pick => "pick",
            Kind::Ban => "ban",
        }
    }
}

/// My open action of this kind. A pick can be hovered before my turn (the planning
/// phase declaration); a ban only while it is in progress.
pub fn my_action(s: &ChampSelectSession, kind: Kind) -> Option<&ChampSelectAction> {
    let mine = || {
        s.actions
            .iter()
            .flatten()
            .filter(move |a| a.actor_cell_id == s.local_player_cell_id && a.kind == kind.as_str() && !a.completed)
    };
    mine().find(|a| a.is_in_progress).or_else(|| match kind {
        Kind::Pick => mine().next(),
        Kind::Ban => None,
    })
}

/// My locked champion: my pick action is completed (the champion itself comes from
/// my slot, which follows a trade).
pub fn my_locked_champion(s: &ChampSelectSession) -> Option<i32> {
    let me = s.local_player_cell_id;
    let locked = s
        .actions
        .iter()
        .flatten()
        .any(|a| a.actor_cell_id == me && a.kind == "pick" && a.completed);
    if !locked {
        return None;
    }
    s.my_team.iter().find(|p| p.cell_id == me).map(|p| p.champion_id).filter(|&c| c > 0)
}

pub fn taken(s: &ChampSelectSession, champ: i32) -> bool {
    s.actions.iter().flatten().any(|a| a.completed && a.champion_id == champ)
        // A teammate who only hovers it hasn't taken it.
        || s.my_team.iter().chain(&s.their_team).any(|p| s.picked(p) == champ && p.cell_id != s.local_player_cell_id)
}

/// Hover `champ` on my open action of `kind`; with `lock` (bans only) also lock it in.
pub async fn run(lcu: &LcuClient, champ: i32, kind: Kind, lock: bool) -> Result<String, String> {
    if champ <= 0 {
        return Err("no champion".into());
    }
    if lock && kind != Kind::Ban {
        return Err("SmartLoL only hovers picks; lock it in the client".into());
    }
    let err = |e: LcuError| e.to_string();
    // The client's own state right now, not our last copy of it.
    let session: ChampSelectSession = lcu.get(SESSION).await.map_err(err)?;
    let s = &session;
    let a = my_action(s, kind).ok_or(match kind {
        Kind::Pick => "you have no pick left to hover",
        Kind::Ban => "it isn't your turn to ban",
    })?;
    if taken(s, champ) {
        return Err("already picked or banned".into());
    }
    let id = a.id;
    let path = format!("{SESSION}/actions/{id}");
    if !lock {
        lcu.send(Method::PATCH, &path, Some(&json!({"championId": champ}))).await.map_err(err)?;
        return Ok("hovered".into());
    }
    // The client can accept a request without locking anything: only believe what it shows afterwards.
    let first = lcu.send(Method::PATCH, &path, Some(&json!({"championId": champ, "completed": true}))).await;
    if is_locked(lcu, id, champ).await {
        return Ok("banned".into());
    }
    let second = lcu.send(Method::POST, &format!("{path}/complete"), None).await;
    if is_locked(lcu, id, champ).await {
        return Ok("banned".into());
    }
    Err(match second.err().or(first.err()) {
        Some(e) => format!("not banned, lock it in the client ({e})"),
        None => "not banned, lock it in the client".into(),
    })
}

/// The client shows action `id` completed with `champ` (it takes a moment).
async fn is_locked(lcu: &LcuClient, id: i64, champ: i32) -> bool {
    for _ in 0..4 {
        if lcu.get::<ChampSelectSession>(SESSION).await.is_ok_and(|s| completed(&s, id, champ)) {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    }
    false
}

fn completed(s: &ChampSelectSession, id: i64, champ: i32) -> bool {
    s.actions.iter().flatten().any(|a| a.id == id && a.completed && a.champion_id == champ)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lcu::model::ChampSelectPlayer;

    fn act(id: i64, cell: i64, kind: &str, champ: i32, completed: bool, in_progress: bool) -> ChampSelectAction {
        ChampSelectAction {
            id,
            actor_cell_id: cell,
            champion_id: champ,
            completed,
            is_in_progress: in_progress,
            is_ally_action: cell < 5,
            kind: kind.into(),
        }
    }

    fn session(actions: Vec<Vec<ChampSelectAction>>) -> ChampSelectSession {
        ChampSelectSession {
            local_player_cell_id: 2,
            my_team: (0..5).map(|c| ChampSelectPlayer { cell_id: c, champion_id: if c == 2 { 99 } else { 0 }, ..Default::default() }).collect(),
            their_team: vec![ChampSelectPlayer { cell_id: 5, champion_id: 157, ..Default::default() }],
            actions,
            ..Default::default()
        }
    }

    #[test]
    fn finds_my_open_actions() {
        // Ban phase: my ban is in progress, my pick comes later.
        let s = session(vec![
            vec![act(1, 1, "ban", 0, false, true), act(2, 2, "ban", 0, false, true)],
            vec![act(10, 2, "pick", 0, false, false)],
        ]);
        assert_eq!(my_action(&s, Kind::Ban).unwrap().id, 2);
        assert_eq!(my_action(&s, Kind::Pick).unwrap().id, 10, "a pick can be hovered before my turn");

        // Someone else's ban turn: I can't ban yet.
        let s = session(vec![vec![act(1, 1, "ban", 0, false, true), act(2, 2, "ban", 0, false, false)]]);
        assert!(my_action(&s, Kind::Ban).is_none());

        // Done banning: no ban action left.
        let s = session(vec![vec![act(2, 2, "ban", 64, true, false)]]);
        assert!(my_action(&s, Kind::Ban).is_none());
    }

    #[test]
    fn locked_only_after_my_pick_completes() {
        let hovering = session(vec![vec![act(10, 2, "pick", 99, false, true)]]);
        assert_eq!(my_locked_champion(&hovering), None, "hovering on my turn is not locked");
        let locked = session(vec![vec![act(10, 2, "pick", 99, true, false)]]);
        assert_eq!(my_locked_champion(&locked), Some(99));
    }

    #[test]
    fn a_ban_counts_only_when_the_client_shows_it() {
        let s = |done| session(vec![vec![act(2, 2, "ban", 64, done, !done)]]);
        assert!(!completed(&s(false), 2, 64), "only hovered");
        assert!(completed(&s(true), 2, 64));
        assert!(!completed(&s(true), 2, 11), "another champion");
    }

    #[test]
    fn taken_champions() {
        let s = session(vec![vec![act(1, 1, "ban", 64, true, false)]]);
        assert!(taken(&s, 64), "banned");
        assert!(taken(&s, 157), "enemy has it");
        assert!(!taken(&s, 99), "my own hover is not taken");
        assert!(!taken(&s, 1));
    }
}
