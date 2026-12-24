//! Typed subsets of the LCU / Live Client JSON, plus the sanitized views that
//! are sent to the UI.
//!
//! Other players (docs/GOALS.md): the in-game view carries the names the game itself
//! shows, for display only; no advice may depend on who someone is. Champ select names
//! only the logged-in account and party members, since Riot forbids revealing the others.

use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Raw LCU types (only the fields we need; unknown fields are ignored)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct CurrentSummoner {
    pub puuid: String,
    /// Needed for the item-set endpoint only.
    pub summoner_id: u64,
    pub game_name: String,
    pub tag_line: String,
    pub summoner_level: u32,
}

impl CurrentSummoner {
    pub fn riot_id(&self) -> String {
        format!("{}#{}", self.game_name, self.tag_line)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lobby {
    pub members: Vec<LobbyMember>,
    pub game_config: LobbyGameConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyGameConfig {
    pub queue_id: i32,
    pub map_id: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyMember {
    pub puuid: String,
    pub game_name: String,
    pub game_tag: String,
    pub tag_line: String,
    pub summoner_name: String,
    pub is_leader: bool,
    pub first_position_preference: String,
    pub second_position_preference: String,
}

impl LobbyMember {
    pub fn riot_id(&self) -> Option<String> {
        let name = if self.game_name.is_empty() { &self.summoner_name } else { &self.game_name };
        let tag = if self.tag_line.is_empty() { &self.game_tag } else { &self.tag_line };
        if name.is_empty() {
            None
        } else if tag.is_empty() {
            Some(name.clone())
        } else {
            Some(format!("{name}#{tag}"))
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectSession {
    pub local_player_cell_id: i64,
    pub my_team: Vec<ChampSelectPlayer>,
    pub their_team: Vec<ChampSelectPlayer>,
    pub actions: Vec<Vec<ChampSelectAction>>,
    pub bans: ChampSelectBans,
    pub timer: ChampSelectTimer,
    pub is_custom_game: bool,
    /// ARAM-style champ select (a shared bench of champions).
    pub bench_enabled: bool,
}

/// Note: deliberately has no `gameName` / `summonerId` fields, so other
/// players' names are never even deserialized. `puuid` is only compared
/// against the user's and the party's PUUIDs and never forwarded.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectPlayer {
    pub cell_id: i64,
    pub champion_id: i32,
    pub champion_pick_intent: i32,
    pub assigned_position: String,
    pub spell1_id: i64,
    pub spell2_id: i64,
    pub puuid: String,
    pub team: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectAction {
    pub id: i64,
    pub actor_cell_id: i64,
    pub champion_id: i32,
    pub completed: bool,
    pub is_in_progress: bool,
    pub is_ally_action: bool,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectBans {
    pub my_team_bans: Vec<i32>,
    pub their_team_bans: Vec<i32>,
}

/// Only the phase name is used; the countdown is not shown.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectTimer {
    pub phase: String,
}

// ---------------------------------------------------------------------------
// Party (me + duo/party members): the only players we may name
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PartyMember {
    pub riot_id: String,
    pub is_me: bool,
    pub is_leader: bool,
    pub first_position: String,
    pub second_position: String,
    #[serde(skip)]
    pub puuid: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Party {
    pub queue_id: i32,
    pub members: Vec<PartyMember>,
    /// Map of the lobby (0 = not known).
    #[serde(skip)]
    pub map_id: i32,
}

impl Party {
    pub fn from_lobby(lobby: &Lobby, me_puuid: &str) -> Self {
        Party {
            queue_id: lobby.game_config.queue_id,
            map_id: lobby.game_config.map_id,
            members: lobby
                .members
                .iter()
                .map(|m| PartyMember {
                    riot_id: m.riot_id().unwrap_or_default(),
                    is_me: !me_puuid.is_empty() && m.puuid == me_puuid,
                    is_leader: m.is_leader,
                    first_position: m.first_position_preference.clone(),
                    second_position: m.second_position_preference.clone(),
                    puuid: m.puuid.clone(),
                })
                .collect(),
        }
    }

    pub fn is_duo_puuid(&self, puuid: &str) -> bool {
        !puuid.is_empty() && self.members.iter().any(|m| !m.is_me && m.puuid == puuid)
    }

    pub fn duo_by_puuid(&self, puuid: &str) -> Option<&PartyMember> {
        if puuid.is_empty() {
            return None;
        }
        self.members.iter().find(|m| !m.is_me && m.puuid == puuid)
    }

    pub fn duo_by_riot_id(&self, riot_id: &str) -> Option<&PartyMember> {
        if riot_id.is_empty() {
            return None;
        }
        self.members
            .iter()
            .find(|m| !m.is_me && m.riot_id.eq_ignore_ascii_case(riot_id))
    }
}

// ---------------------------------------------------------------------------
// Sanitized champ-select view
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SlotView {
    pub cell_id: i64,
    pub champion_id: i32,
    pub hover_champion_id: i32,
    pub role: String,
    pub spell1_id: i64,
    pub spell2_id: i64,
    pub is_me: bool,
    pub is_duo: bool,
    /// Only set for me and party members.
    pub riot_id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CurrentAction {
    pub kind: String,
    pub is_mine: bool,
    pub is_ally: bool,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChampSelectView {
    pub phase: String,
    /// Team 1 = blue side.
    pub blue_side: bool,
    pub my_cell_id: i64,
    pub my_role: String,
    pub my_team: Vec<SlotView>,
    pub their_team: Vec<SlotView>,
    pub my_bans: Vec<i32>,
    pub their_bans: Vec<i32>,
    /// My own in-progress ban hover (visible to me in the client anyway).
    pub my_ban_hover: i32,
    /// My pick is locked in (my slot's champion is then final).
    pub my_locked: bool,
    /// Bans still to be made, now or in a later round (tournament draft has two).
    pub bans_left: bool,
    /// Summoner's Rift: the only map there is draft data for.
    pub on_rift: bool,
    pub current_action: Option<CurrentAction>,
    /// The party member the duo advice is for (cell id), and whether that is someone other than
    /// the duo from Settings: then my duo's champions and results say nothing about them.
    #[serde(skip)]
    pub duo_cell: Option<i64>,
    #[serde(skip)]
    pub duo_is_other: bool,
}

impl ChampSelectSession {
    /// The champion this player has picked for good (0 = none). While it is their turn the client
    /// already puts the champion they hover in their slot, with the pick action still open.
    pub fn picked(&self, p: &ChampSelectPlayer) -> i32 {
        let open = self.actions.iter().flatten().any(|a| a.kind == "pick" && a.actor_cell_id == p.cell_id && !a.completed);
        if open { 0 } else { p.champion_id }
    }
}

impl ChampSelectView {
    pub fn from_session(s: &ChampSelectSession, me: &CurrentSummoner, party: &Party) -> Self {
        let me_cell = s.local_player_cell_id;
        let slot = |p: &ChampSelectPlayer, ally: bool| {
            let is_me = ally && p.cell_id == me_cell;
            let duo = if ally && !is_me { party.duo_by_puuid(&p.puuid) } else { None };
            let picked = s.picked(p);
            let hover = if p.champion_id > 0 { p.champion_id } else { p.champion_pick_intent };
            SlotView {
                cell_id: p.cell_id,
                champion_id: picked,
                hover_champion_id: if picked == 0 { hover } else { 0 },
                role: p.assigned_position.to_lowercase(),
                spell1_id: if ally { p.spell1_id } else { 0 },
                spell2_id: if ally { p.spell2_id } else { 0 },
                is_me,
                is_duo: duo.is_some(),
                riot_id: if is_me && !me.game_name.is_empty() {
                    Some(me.riot_id())
                } else {
                    duo.map(|d| d.riot_id.clone())
                },
            }
        };
        let my_team: Vec<SlotView> = s.my_team.iter().map(|p| slot(p, true)).collect();
        let their_team: Vec<SlotView> = s.their_team.iter().map(|p| slot(p, false)).collect();

        // Bans: prefer completed ban actions (always populated), fall back to `bans`.
        let mut my_bans = Vec::new();
        let mut their_bans = Vec::new();
        let mut my_ban_hover = 0;
        let mut current_action = None;
        for a in s.actions.iter().flatten() {
            if a.kind == "ban" && a.completed && a.champion_id > 0 {
                if a.is_ally_action { my_bans.push(a.champion_id) } else { their_bans.push(a.champion_id) }
            }
            if a.is_in_progress {
                let is_mine = a.actor_cell_id == me_cell && a.is_ally_action;
                if is_mine && a.kind == "ban" && !a.completed {
                    my_ban_hover = a.champion_id;
                }
                if current_action.is_none() || is_mine {
                    current_action = Some(CurrentAction {
                        kind: a.kind.clone(),
                        is_mine,
                        is_ally: a.is_ally_action,
                    });
                }
            }
        }
        if my_bans.is_empty() {
            my_bans = s.bans.my_team_bans.iter().copied().filter(|&c| c > 0).collect();
        }
        if their_bans.is_empty() {
            their_bans = s.bans.their_team_bans.iter().copied().filter(|&c| c > 0).collect();
        }

        let mut bans = s.actions.iter().flatten().filter(|a| a.kind == "ban");
        // No actions yet: they're still to come while everyone declares a champion.
        let bans_left = if s.actions.is_empty() { s.timer.phase == "PLANNING" } else { bans.any(|a| !a.completed) };

        ChampSelectView {
            bans_left,
            on_rift: !s.bench_enabled && matches!(party.map_id, 0 | RIFT_MAP),
            duo_cell: None,
            duo_is_other: false,
            phase: s.timer.phase.clone(),
            blue_side: s.my_team.first().map(|p| p.team != 2).unwrap_or(true),
            my_cell_id: me_cell,
            my_role: my_team.iter().find(|p| p.is_me).map(|p| p.role.clone()).unwrap_or_default(),
            my_team,
            their_team,
            my_bans,
            their_bans,
            my_ban_hover,
            my_locked: s
                .actions
                .iter()
                .flatten()
                .any(|a| a.actor_cell_id == me_cell && a.kind == "pick" && a.completed),
            current_action,
        }
    }

    /// Whom the duo advice is for: the duo from Settings when they're in the party, else the
    /// first party member (as "someone else" when Settings names a duo or the party is bigger).
    pub fn seat_duo(&mut self, duo_accounts: &[String]) {
        let party: Vec<&SlotView> = self.my_team.iter().filter(|s| s.is_duo).collect();
        let is_duo = |s: &SlotView| {
            let id = crate::owners::key(s.riot_id.as_deref().unwrap_or_default());
            !id.is_empty() && duo_accounts.iter().any(|a| crate::owners::key(a) == id)
        };
        let mine = party.iter().find(|s| is_duo(s));
        self.duo_is_other = mine.is_none() && (!duo_accounts.is_empty() || party.len() > 1);
        self.duo_cell = mine.or(party.first()).map(|s| s.cell_id);
    }
}

// ---------------------------------------------------------------------------
// Live Client Data API (127.0.0.1:2999)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AllGameData {
    pub active_player: Option<ActivePlayer>,
    pub all_players: Vec<LivePlayer>,
    pub game_data: LiveGameData,
    /// Public event feed (the same one the game shows). Used only as model
    /// input; never displayed, never turned into timers.
    pub events: LiveEvents,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct LiveEvents {
    #[serde(rename = "Events")]
    pub events: Vec<LiveEvent>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct LiveEvent {
    pub event_name: String,
    /// Seconds since game start.
    pub event_time: f64,
    pub killer_name: String,
    pub victim_name: String,
    pub dragon_type: String,
    pub turret_killed: String,
    pub inhib_killed: String,
    pub assisters: Vec<String>,
    /// `GameEnd` only: "Win" or "Lose" for the local player.
    pub result: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ActivePlayer {
    pub riot_id: String,
    pub riot_id_game_name: String,
    pub summoner_name: String,
    pub level: u32,
    pub current_gold: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LivePlayer {
    pub champion_name: String,
    pub riot_id: String,
    pub riot_id_game_name: String,
    pub summoner_name: String,
    pub team: String,
    pub position: String,
    pub level: u32,
    pub is_dead: bool,
    pub is_bot: bool,
    pub items: Vec<LiveItem>,
    pub scores: LiveScores,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveItem {
    #[serde(rename = "itemID")]
    pub item_id: i32,
    pub display_name: String,
    pub slot: i32,
    pub count: i32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveScores {
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub creep_score: u32,
    pub ward_score: f64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LiveGameData {
    pub game_mode: String,
    pub game_time: f64,
    pub map_number: i32,
}

/// Summoner's Rift. Riot adds ids for other modes (ARAM 12, Arena 30); 0 = not reported.
pub const RIFT_MAP: i32 = 11;

impl LiveGameData {
    pub fn on_rift(&self) -> bool {
        matches!(self.map_number, 0 | RIFT_MAP)
    }
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LivePlayerView {
    pub champion_name: String,
    pub is_ally: bool,
    pub is_me: bool,
    pub is_duo: bool,
    /// As the game shows it; for display only.
    pub riot_id: Option<String>,
    pub position: String,
    pub level: u32,
    pub kills: u32,
    pub deaths: u32,
    pub assists: u32,
    pub cs: u32,
    pub items: Vec<LiveItem>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveGameView {
    pub game_mode: String,
    /// Summoner's Rift: the only map the builds and the win chance know.
    pub on_rift: bool,
    pub game_time: f64,
    pub my_gold: f64,
    pub i_am_dead: bool,
    pub allies: Vec<LivePlayerView>,
    pub enemies: Vec<LivePlayerView>,
}

impl LiveGameView {
    pub fn from_data(d: &AllGameData, party: &Party) -> Self {
        let (my_id, my_gold) = match &d.active_player {
            Some(a) => (
                if a.riot_id.is_empty() { a.summoner_name.clone() } else { a.riot_id.clone() },
                a.current_gold,
            ),
            None => (String::new(), 0.0),
        };
        let id_of = |p: &LivePlayer| if p.riot_id.is_empty() { p.summoner_name.clone() } else { p.riot_id.clone() };
        let me = d
            .all_players
            .iter()
            .find(|p| !my_id.is_empty() && id_of(p).eq_ignore_ascii_case(&my_id));
        let my_team = me.map(|p| p.team.clone()).unwrap_or_else(|| "ORDER".into());

        let mut view = LiveGameView {
            game_mode: d.game_data.game_mode.clone(),
            on_rift: d.game_data.on_rift(),
            game_time: d.game_data.game_time,
            my_gold,
            i_am_dead: me.map(|p| p.is_dead).unwrap_or(false),
            ..Default::default()
        };
        for p in &d.all_players {
            let pid = id_of(p);
            let is_me = !my_id.is_empty() && pid.eq_ignore_ascii_case(&my_id);
            let is_ally = p.team == my_team;
            let duo = if is_ally && !is_me { party.duo_by_riot_id(&pid) } else { None };
            let mut items = p.items.clone();
            items.sort_by_key(|i| i.slot);
            let pv = LivePlayerView {
                champion_name: p.champion_name.clone(),
                is_ally,
                is_me,
                is_duo: duo.is_some(),
                riot_id: duo.map(|d| d.riot_id.clone()).or(Some(pid)).filter(|id| !id.is_empty()),
                position: p.position.to_lowercase(),
                level: p.level,
                kills: p.scores.kills,
                deaths: p.scores.deaths,
                assists: p.scores.assists,
                cs: p.scores.creep_score,
                items,
            };
            if is_ally { view.allies.push(pv) } else { view.enemies.push(pv) }
        }
        // Always top, jungle, mid, bot, support; unknown positions last, as they came.
        let lane = |p: &LivePlayerView| {
            crate::bundle::Role::parse(&p.position)
                .and_then(|r| crate::bundle::Role::ALL.iter().position(|x| *x == r))
                .unwrap_or(5)
        };
        view.allies.sort_by_key(lane);
        view.enemies.sort_by_key(lane);
        view
    }
}

// ---------------------------------------------------------------------------
// WAMP 1.0 events from the LCU websocket
// ---------------------------------------------------------------------------

/// Payload of `[8, "OnJsonApiEvent_...", { data, eventType, uri }]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LcuEvent {
    #[serde(default)]
    pub data: serde_json::Value,
    #[serde(default)]
    pub event_type: String,
    #[serde(default)]
    pub uri: String,
}

/// Parse one websocket text frame. Returns `None` for anything that is not a
/// WAMP EVENT (opcode 8) with a JSON-API payload.
pub fn parse_wamp_event(text: &str) -> Option<LcuEvent> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let arr = v.as_array()?;
    if arr.len() < 3 || arr[0].as_i64()? != 8 {
        return None;
    }
    serde_json::from_value(arr[2].clone()).ok()
}

impl LivePlayer {
    /// Does an event's actor name (`KillerName`, `VictimName`) refer to this
    /// player? The feed uses the game name; older builds used the summoner name.
    pub fn is_named(&self, name: &str) -> bool {
        !name.is_empty()
            && [&self.riot_id_game_name, &self.riot_id, &self.summoner_name]
                .iter()
                .any(|n| !n.is_empty() && n.eq_ignore_ascii_case(name))
    }
}

impl AllGameData {
    /// The local player's entry in `allPlayers`.
    pub fn me(&self) -> Option<&LivePlayer> {
        let a = self.active_player.as_ref()?;
        let id = if a.riot_id.is_empty() { &a.summoner_name } else { &a.riot_id };
        self.all_players.iter().find(|p| {
            !id.is_empty() && (p.riot_id.eq_ignore_ascii_case(id) || p.summoner_name.eq_ignore_ascii_case(id))
        })
    }
}
