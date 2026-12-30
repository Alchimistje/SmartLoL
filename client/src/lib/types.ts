// Mirrors the serialized Rust types in src-tauri/src (state.rs, lcu/model.rs, stats.rs).

export interface PartyMember {
  riotId: string;
  isMe: boolean;
  isLeader: boolean;
  firstPosition: string;
  secondPosition: string;
}

export interface Party {
  queueId: number;
  members: PartyMember[];
}

export interface SlotView {
  cellId: number;
  championId: number;
  hoverChampionId: number;
  role: string;
  spell1Id: number;
  spell2Id: number;
  isMe: boolean;
  isDuo: boolean;
  riotId: string | null;
}

export interface CurrentAction {
  kind: string;
  isMine: boolean;
  isAlly: boolean;
}

export interface ChampSelectView {
  phase: string;
  blueSide: boolean;
  myCellId: number;
  myRole: string;
  myTeam: SlotView[];
  theirTeam: SlotView[];
  myBans: number[];
  theirBans: number[];
  myBanHover: number;
  /** Bans still to be made (a player can also ban nobody, so counting them isn't enough). */
  bansLeft: boolean;
  /** My pick is locked in. */
  myLocked: boolean;
  /** Summoner's Rift; other modes have no draft advice. */
  onRift: boolean;
  currentAction: CurrentAction | null;
}

export interface LiveItem {
  itemID: number;
  displayName: string;
  slot: number;
  count: number;
}

export interface LivePlayerView {
  championName: string;
  isAlly: boolean;
  isMe: boolean;
  isDuo: boolean;
  /** As the game shows it; for display only. */
  riotId: string | null;
  position: string;
  level: number;
  kills: number;
  deaths: number;
  assists: number;
  cs: number;
  items: LiveItem[];
}

export interface LiveGameView {
  gameMode: string;
  /** Summoner's Rift; other maps have no build or win chance. */
  onRift: boolean;
  gameTime: number;
  myGold: number;
  iAmDead: boolean;
  allies: LivePlayerView[];
  enemies: LivePlayerView[];
}

export interface ChampSuggestion {
  championId: number;
  championName: string;
  role: string;
  deltaWp: number;
  sampleSize: number;
  reason: string;
}

/** Picked clearly more against my lane opponent (Rust `vs::VsMark`). Shares 0-1. */
export interface VsMark {
  championId: number;
  championName: string;
  share: number;
  usualShare: number;
  games: number;
}

export interface LoadoutPick {
  kind: string;
  label: string;
  option: string;
  wpa: number;
  winRate: number;
  games: number;
  /** Share of the kind's games (rune options: the keystone's; spells: the pair's). 0 = n/a. */
  share: number;
  vs?: VsMark | null;
}

export interface Loadout {
  championId: number;
  championName: string;
  role: string;
  sampleSize: number;
  picks: LoadoutPick[];
  /** Best rune page per keystone, most played first. */
  runeOptions: LoadoutPick[];
  /** Summoner spell pairs, most played first. */
  spellOptions: LoadoutPick[];
}

export interface ItemSuggestion {
  itemId: number;
  itemName: string;
  /** 0 = boots, 1..6 = nth completed legendary. */
  slot: number;
  /** Percentage points, with standard error. */
  wpa: number;
  wpaSe: number;
  sampleSize: number;
  reason: string;
}

export interface DraftAdvice {
  picks: ChampSuggestion[];
  /** My hovered/locked champion, scored even when `picks` leaves it out. */
  myPick: ChampSuggestion | null;
  bans: ChampSuggestion[];
  loadout: Loadout | null;
  /** Champion-only scout of revealed enemy picks (M5). */
  scout: Scout | null;
  /** Predicted lane per revealed enemy champion. */
  enemyRoles: RoleGuess[];
  /** Advice for my duo, when one is in my team. */
  duo: DuoAdvice | null;
  /** Team comp read for both sides. */
  comp: CompRead | null;
  /** Lane-by-lane forecast, ours vs theirs (empty without a v6 bundle). */
  lanes: LaneRow[];
  /** Our win chance by game length. */
  curve: PowerCurve | null;
  build: BuildPath | null;
  /** How hard my champion's matchups are against the revealed enemies. */
  difficulty: Difficulty | null;
}

/** Sum of my champion's measured matchups (Rust `stats::Difficulty`). */
export interface Difficulty {
  level: "hard" | "tough" | "even" | "good" | "easy";
  /** Win-probability points of all matchups together. */
  pp: number;
  /** The matchups that decide it, biggest first. */
  because: { championId: number; championName: string; lane: boolean; pp: number }[];
  /** Enemies still to be revealed. */
  unknown: number;
}

export interface LaneForecast {
  gd15: number;
  xpd15: number;
  csd15: number;
  /** Chance to be ahead in gold at 15 (0-1). */
  ahead15: number;
  /** Games of this exact matchup (0 = estimated from both champions' usual lanes). */
  games: number;
}

export interface LaneRow {
  role: string;
  ours: number;
  theirs: number;
  forecast: LaneForecast | null;
  /** [econ, snowball] in win-% points. */
  oursEcon: [number, number] | null;
  theirsEcon: [number, number] | null;
}

export interface PowerCurve {
  labels: string[];
  ours: number[];
  note: string;
}

export interface MemberView {
  championId: number;
  role: string;
  dmgClass: string;
  frontline: boolean;
  ranged: boolean;
  scalingPp: number;
}

export interface TeamCompView {
  members: MemberView[];
  ad: number;
  ap: number;
  mixed: number;
  frontline: number;
  ranged: number;
  scalingPp: number;
  openRoles: string[];
}

/** Win-chance points in our favour from one part of the draft (biggest usual cause first). */
export interface EdgePart {
  kind: "champions" | "lanes" | "matchups" | "synergy" | "comp";
  pp: number;
}

export interface CompRead {
  edge: EdgePart[];
  ours: TeamCompView;
  theirs: TeamCompView;
  notes: string[];
  needs: string[];
}

export interface CompLine {
  label: string;
  text: string;
}

export interface CompReadReply {
  key: string;
  lines: CompLine[];
  error: string | null;
}

export interface PairSuggestion {
  meChampionId: number;
  meRole: string;
  duoChampionId: number;
  duoRole: string;
  /** Joint win-probability change (pp) of both picks, synergy included. */
  deltaWp: number;
  synergyPp: number;
}

export interface DuoAdvice {
  riotId: string | null;
  role: string;
  championId: number;
  locked: boolean;
  picks: ChampSuggestion[];
  pairs: PairSuggestion[];
  swap: string | null;
  loadout: Loadout | null;
}

export interface RoleGuess {
  championId: number;
  role: string;
  /** 0–1 confidence. */
  prob: number;
}

/** One phase of the game (Rust `plan::Phase`). */
export interface PlanPhase {
  /** first | six | end | mid | late */
  key: string;
  label: string;
  from: number;
  /** 0 = until the end. */
  to: number;
  stance: string;
  tone: "good" | "even" | "bad";
  why: string;
}

/** The running game's plan, from its champions and lanes only (Rust `plan::GamePlan`). */
export interface GamePlan {
  champion: string;
  role: string;
  against: string[];
  phases: PlanPhase[];
  /** First spawns, and when to be done shopping for them (minutes). */
  objectives: { name: string; at: number; backBy: number }[];
  firstBack: { itemIds: number[]; name: string; gold: number } | null;
  spike: { itemId: number; itemName: string; minute: number | null; enemyMinute: number | null } | null;
}

export interface Tip {
  /** Phase key; "" = the whole game. Missing in plans saved before 0.5.5. */
  phase?: string;
  topic: string;
  text: string;
}

export interface ChatTurn {
  question: string;
  answer: string;
}

export interface ChatReply {
  answer: string;
  error: string | null;
}

export interface TipsResult {
  key: string;
  champion: string;
  role: string;
  mode: string;
  tips: Tip[];
  error: string | null;
}

export interface LiveAdvice {
  /** My team's win probability (0-1) from the in-game model; null without a v2 bundle. */
  winProb: number | null;
  /** [game minute, win probability] points. */
  trend: [number, number][];
  nextItems: ItemSuggestion[];
  build: BuildPath | null;
  focus: string[];
}

export interface BundleInfo {
  source: string;
  patch: string;
  isMock: boolean;
  games: number;
  builtTs: number;
  hasProfile: boolean;
}

export interface Snapshot {
  lcuConnected: boolean;
  me: string | null;
  meLevel: number;
  phase: string;
  party: Party;
  champSelect: ChampSelectView | null;
  draft: DraftAdvice | null;
  live: LiveGameView | null;
  liveAdvice: LiveAdvice | null;
  bundle: BundleInfo | null;
  pool: OwnerPool[];
  patchAlerts: PatchAlerts | null;
  draftMs: number;
  plant: PlantHealth | null;
  /** The game that just ended, until the next champ select or the user closes it. */
  lastGame: PostGame | null;
  /** Why the data share can't be read; null when it can. */
  shareError: string | null;
  /** Patch of the installed game ("17.1"); null when the client hasn't said. */
  gamePatch: string | null;
}

export interface PostGame {
  view: LiveGameView;
  advice: LiveAdvice;
  win: boolean | null;
  /** `EUW1_123…` once the client's end-of-game stats are in. */
  matchId: string | null;
  /** Epoch ms. */
  endedAt: number;
}

/** NAS data plant health (unix seconds). */
export interface PlantHealth {
  state: "ok" | "key" | "offline" | "profile" | "unknown";
  keyRejectedSince: number | null;
  updatedTs: number | null;
  ownCrawledTs: number | null;
  profileTs: number | null;
}

export interface Settings {
  hotkey: string;
  alwaysOnTop: boolean;
  startWithWindows: boolean;
  importOnLock: boolean;
  monitor: string | null;
  bundlePath: string;
  profilePath: string;
  /** Patch whose alert banner was dismissed. */
  dismissedAlertPatch: string | null;
  draftWeights: DraftWeights;
  /** Riot IDs ("Name#TAG@euw1"); written to the profile folder for the data plant. */
  accounts: { me: string[]; duo: string[] };
  /** Champions I flagged per lane ("TOP" … "UTILITY"), in my order. */
  pool: Record<string, number[]>;
}

/** How much each part of the pick score counts (1 = as measured). */
export interface DraftWeights {
  comfort: number;
  strength: number;
  matchup: number;
  synergy: number;
  comp: number;
  poolOnly: boolean;
  curve: ComfortCurve;
}

/** Comfort curve (see bundle.rs ComfortCurve). Points are win-probability points near 50%. */
export interface ComfortCurve {
  penaltyPp: number;
  learnGames: number;
  mainPp: number;
  mainGames: number;
  pointsPerGame: number;
  masteryWeight: number;
  offRole: number;
  recentPp: number;
  resultsWeight: number;
  resultsK: number;
}

export interface ComfortRow {
  championId: number;
  championName: string;
  roleGames: number;
  allGames: number;
  mastery: number;
  recentGames: number;
  experience: number;
  comfortPp: number;
  resultsPp: number;
}

export interface MonitorInfo {
  name: string;
  width: number;
  height: number;
  x: number;
  y: number;
  primary: boolean;
  current: boolean;
}

export const emptySnapshot: Snapshot = {
  lcuConnected: false,
  me: null,
  meLevel: 0,
  phase: "",
  party: { queueId: 0, members: [] },
  champSelect: null,
  draft: null,
  live: null,
  liveAdvice: null,
  bundle: null,
  pool: [],
  patchAlerts: null,
  draftMs: 0,
  plant: null,
  lastGame: null,
  shareError: null,
  gamePatch: null,
};

// ---- M4 post-game review ---------------------------------------------------

export interface ReviewInfo {
  available: boolean;
  builtTs: number;
  bundle: string;
  reviewDays: number;
  games: number;
  error: string | null;
}

export interface ReviewPlayer {
  /** "me" or "duo". */
  owner: string;
  championId: number;
  championName: string;
  role: string;
  kills: number;
  deaths: number;
  assists: number;
  cs: number;
}

export interface ReviewListItem {
  matchId: string;
  /** Epoch ms. */
  startTs: number;
  queue: number;
  durationS: number;
  win: boolean;
  /** Draft model's win probability for my team (0-1). */
  pPre: number | null;
  players: ReviewPlayer[];
  /** From the League client's match history right after the game; items follow from the plant. */
  instant: boolean;
}

export interface Objective {
  kind: string;
  ours: boolean;
  count: number;
}

export interface Swing {
  minute: number;
  /** My team's win-probability change, percentage points. */
  delta: number;
  killsUs: number;
  killsThem: number;
  objectives: Objective[];
}

export interface ReviewItem {
  owner: string;
  slot: number;
  itemId: number;
  itemName: string;
  minute: number;
  wpa: number | null;
  games: number;
  bestItemId: number | null;
  bestItemName: string | null;
  bestWpa: number | null;
  bestGames: number;
}

export interface ReviewGame extends ReviewListItem {
  blue: boolean;
  /** [minute, my team's win probability]. */
  wp: [number, number][];
  pEnd: number | null;
  swings: Swing[];
  /** Minute of the first clear drop: where a review should start. */
  turn: number | null;
  items: ReviewItem[];
}

// ---- M5 pool, patch alerts, scout -----------------------------------------

export interface PoolPick {
  rank: number;
  championId: number;
  championName: string;
  /** "played" or "learn". */
  kind: string;
  gainWp: number;
  blindWp: number;
  covers: string[];
}

export interface RolePool {
  role: string;
  /** Champions played in this role, in pick order (up to 3). */
  picks: PoolPick[];
  /** "Worth learning": new champions for this role (usually one). */
  learn: PoolPick[];
}

export interface OwnerPool {
  owner: string;
  roles: RolePool[];
}

export interface AlertLine {
  owner: string;
  championId: number;
  championName: string;
  role: string;
  kind: string;
  text: string;
  deltaWp: number | null;
  games: number;
  /** Raw options for best_* changes (item / rune / spell ids). */
  old: string;
  new: string;
}

export interface PatchAlerts {
  oldPatch: string;
  newPatch: string;
  lines: AlertLine[];
}

export interface ScoutChamp {
  championId: number;
  championName: string;
  role: string;
  firstItemMin: number | null;
  firstItemGames: number;
  /** AD, AP, tank or utility (from class tags). */
  damage: string;
}

export interface Scout {
  enemies: ScoutChamp[];
  mix: { ad: number; ap: number; tank: number; utility: number };
}

// ---- Account analysis (form) ------------------------------------------------

export interface FormMetric {
  key: string;
  label: string;
  unit: "" | "%" | "min" | "g";
  lowerIsBetter: boolean;
  games: number;
  mine: number;
  typical: number;
  /** Average score in SDs; positive = better than typical. */
  z: number;
  /** Average per-game percentile vs the benchmark, 0-100. */
  percentile: number;
  /** Per-game scores, oldest first. */
  trend: number[];
  /** Start (epoch ms) of the game behind each score. */
  trendTs: number[];
}

export interface FormChamp {
  championId: number;
  championName: string;
  role: string;
  games: number;
  wins: number;
  z: Record<string, number>;
  overall: number;
}

export interface FormReport {
  owner: string;
  games: number;
  wins: number;
  metrics: FormMetric[];
  champions: FormChamp[];
  /** Metric keys to work on, weakest first. */
  focus: string[];
  /** Metric keys clearly above the benchmark, strongest first. */
  strengths: string[];
  note: string | null;
}

/** Solo/Duo standing of me or my duo. */
export interface OwnerRank {
  owner: "me" | "duo";
  riotId: string;
  solo: QueueRank | null;
}

/** My ranked standing from the League client. */
export interface QueueRank {
  queue: "solo" | "flex";
  /** "EMERALD", or "" when unranked. */
  tier: string;
  division: string;
  lp: number;
  wins: number;
  losses: number;
}

export interface DuoRecord {
  games: number;
  wins: number;
}

export interface DuoCombo {
  meRole: string;
  duoRole: string;
  games: number;
  wins: number;
  /** Shrunk win rate minus our overall win rate together, in points. */
  scorePp: number;
}

export interface DuoPair {
  meChampionId: number;
  meChampionName: string;
  meRole: string;
  duoChampionId: number;
  duoChampionName: string;
  duoRole: string;
  games: number;
  wins: number;
  scorePp: number;
  /** How this pair does in general this patch, in points (null = unknown). */
  synergyPp: number | null;
  lastTs: number;
  tag: "best" | "weakest" | null;
}

export interface DuoReport {
  days: number | null;
  together: DuoRecord;
  meSolo: DuoRecord;
  duoSolo: DuoRecord;
  opposed: number;
  /** My win rate with my duo minus without, in points. */
  liftPp: number | null;
  roles: DuoCombo[];
  pairs: DuoPair[];
  queues: { queue: number; games: number; wins: number }[];
  /** Last games together, oldest first. */
  recent: boolean[];
  firstTs: number;
  lastTs: number;
  note: string | null;
}

/** Lane-phase kills between two laners (before `laneEndMin`). */
export interface Fight {
  games: number;
  /** Share of games the first kill between the laners is ours / theirs (0-1). */
  killFirst: number;
  deathFirst: number;
  /** Solo kills of / deaths to the lane opponent per game. */
  soloKills: number;
  soloDeaths: number;
  /** Share of games we get / give the game's first blood (0-1). */
  firstBlood: number;
  firstBloodDied: number;
}

export interface CurvePoint {
  minute: number;
  gd: number;
  games: number;
}

export interface MyRecord {
  games: number;
  wins: number;
  gd15: number | null;
  laneKills: number | null;
  laneDeaths: number | null;
  timelineGames: number;
}

export interface MyGame {
  matchId: string;
  startTs: number;
  championId: number;
  championName: string;
  win: boolean;
  gd15: number | null;
  laneKills: number | null;
  laneDeaths: number | null;
}

export interface FacedRow {
  enemyId: number;
  enemyName: string;
  record: MyRecord;
  lastTs: number;
}

export interface ChampOption {
  id: number;
  name: string;
  games: number;
}

export interface MatchupReport {
  role: string;
  me: number;
  meName: string;
  enemy: number;
  enemyName: string;
  /** The lane on its own: win chance from both champions and the counter term (0-1). */
  winChance: number | null;
  counterPp: number | null;
  forecast: LaneForecast | null;
  curve: CurvePoint[];
  curveUsual: CurvePoint[];
  fight: Fight | null;
  fightUsual: Fight | null;
  laneEndMin: number;
  record: MyRecord;
  recordWith: MyRecord;
  recent: MyGame[];
  faced: FacedRow[];
  myChampions: ChampOption[];
  enemyChampions: ChampOption[];
  note: string | null;
}

/** What the Matchup view opens on (0 / "" = defaults). */
export interface MatchupTarget {
  role: string;
  me: number;
  enemy: number;
}

/** Self-update state (Rust `update::UpdateStatus`). */
export interface UpdateStatus {
  current: string;
  available: string | null;
  notes: string | null;
  checkedAt: number | null;
  error: string | null;
  hasToken: boolean;
  tokenFile: string;
  busy: boolean;
}

/** Branching build path (Rust `buildpath::BuildPath`). */
export interface BuildOption {
  itemId: number;
  extraIds: number[];
  itemName: string;
  gold: number;
  wpa: number;
  wpaSe: number;
  games: number;
  owned: boolean;
  vsComp: boolean;
  /** Average win chance (0-1) just before buying; null in older bundles. */
  avgP: number | null;
  /** Bought mostly by players who were already ahead. */
  winMore: boolean;
  /** WPA (points) when bought behind / even / ahead; null = too few games. */
  behind: number | null;
  even: number | null;
  ahead: number | null;
  /** Boots only. */
  vs?: VsMark | null;
  /** Kai'Sa: abilities this purchase would evolve. */
  evolves?: string[];
}
export interface Evolve {
  ability: string;
  stat: string;
  have: number;
  need: number;
}
export interface BuildComponent {
  itemId: number;
  gold: number;
  owned: boolean;
  evolves?: string[];
}
export interface BuildStep {
  kind: "start" | "back" | "item1" | "boots" | "item2" | "item3";
  status: "done" | "current" | "next";
  options: BuildOption[];
  components: BuildComponent[];
  goldLeft: number;
  /** Current step: the marked option (the best, or the one my parts go into). First back: the part to buy early. 0 = none. */
  target: number;
}
export interface BuildPath {
  championId: number;
  role: string;
  steps: BuildStep[];
  late: BuildOption[];
  vsComp: string;
  live: boolean;
  /** One per offered 1st item, best first; empty once it is bought or without the data. */
  branches: BuildBranch[];
  /** The part to buy ahead of its item, until I hold it. */
  early?: EarlyPart | null;
  /** Parts players buy early clearly more against my lane opponent. */
  vsParts?: { itemId: number; itemName: string; gold: number; vs: VsMark }[];
  /** Kai'Sa in game: progress per ability, else empty. */
  evolve?: Evolve[];
}
/** A part to buy long before the item it goes into. */
export interface EarlyPart {
  itemId: number;
  itemName: string;
  gold: number;
  forItem: number;
  forName: string;
  /** Share (0-1) of the item's buyers who do this; null for the Tear. */
  share: number | null;
}
/** The build when going for one 1st item, and the keystones taken with it (most played first). */
export interface BuildBranch {
  itemId: number;
  steps: BuildStep[];
  late: BuildOption[];
  early?: EarlyPart | null;
  keystones: { keystone: number; share: number; games: number }[];
}
