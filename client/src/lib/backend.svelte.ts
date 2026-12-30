// Single source of truth for the UI. In Tauri it listens to the Rust `state`
// event; in a plain browser (`npm run dev`) it serves mock data so the UI can
// be worked on without League running.
import type { BuildBranch, BuildPath, ChatReply, ChatTurn, ComfortCurve, ComfortRow, CompLine, CompReadReply, DuoReport, FormReport, GamePlan, MatchupReport, MatchupTarget, MonitorInfo, ReviewGame, ReviewInfo, ReviewListItem, OwnerRank, Settings, Snapshot, TipsResult, UpdateStatus } from "./types";
import { emptySnapshot } from "./types";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Preview data, loaded only when it is used (the installed app never does). */
const mock = () => import("./mock");

export interface IconMap {
  version: string;
  byId: Record<string, string>;
  byName: Record<string, string>;
  /** rune / rune style id -> icon path under cdn/img/ */
  runes?: Record<string, string>;
  /** Rune trees: rows of rune ids, keystone row first. */
  runeTrees?: { id: number; slots: number[][] }[];
}

/** Always replaced as a whole, never changed in place: no need to track every nested value. */
class Store {
  snap = $state.raw<Snapshot>(emptySnapshot);
  champions = $state.raw<Record<number, string>>({});
  icons = $state.raw<IconMap>({ version: "", byId: {}, byName: {} });
  update = $state.raw<UpdateStatus | null>(null);
}
export const store = new Store();

/** `next` with every part that didn't change replaced by the one from `prev`. The backend sends the
 *  whole state each time (every 2 s in a game), so only the screens whose data changed redraw. */
export function keepSame<T>(prev: unknown, next: T): T {
  if (prev === next || !prev || !next || typeof prev !== "object" || typeof next !== "object") return next;
  if (Array.isArray(prev) !== Array.isArray(next)) return next;
  const a = prev as Record<string, unknown>;
  const b = next as Record<string, unknown>;
  const keys = Object.keys(b);
  let same = keys.length === Object.keys(a).length;
  for (const k of keys) {
    b[k] = keepSame(a[k], b[k]);
    if (b[k] !== a[k]) same = false;
  }
  return same ? (prev as T) : next;
}

function setSnap(next: Snapshot) {
  // A new champ select starts without the last one's choices (the backend forgets them too).
  if (next.champSelect && !store.snap.champSelect) draftUi.reset();
  store.snap = keepSame(store.snap, next);
}

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

function reportUi(m: string) {
  if (isTauri) void invoke("log_ui_error", { message: m }).catch(() => {});
  else console.error(m);
}

/** A screen error caught by the boundary in App.svelte. */
export function logUiError(e: unknown) {
  reportUi(`caught: ${e instanceof Error ? (e.stack ?? e.message) : String(e)}`);
}

export async function init(): Promise<void> {
  if (!isTauri) {
    const { mockChampions, mockIcons, mockSnapshots } = await mock();
    store.champions = mockChampions;
    store.snap = mockSnapshots.champselect;
    store.icons = mockIcons();
    return;
  }
  // UI errors go to SmartLoL.log (the release build has no console).
  window.addEventListener("error", (e) => reportUi(`${e.message} at ${e.filename}:${e.lineno}`));
  window.addEventListener("unhandledrejection", (e) => reportUi(`unhandled: ${e.reason?.stack ?? e.reason}`));

  const { listen } = await import("@tauri-apps/api/event");
  /** Listen first, then ask for the current value; an event that came in meanwhile is newer.
   *  Each part stands alone: one that fails doesn't hold back the others. */
  async function follow<P>(event: string, cmd: string, set: (p: P) => void): Promise<void> {
    let got = false;
    await listen<P>(event, (e) => {
      got = true;
      set(e.payload);
    });
    const now = await invoke<P>(cmd);
    if (!got) set(now);
  }
  const parts = await Promise.allSettled([
    follow<Snapshot>("state", "get_snapshot", setSnap),
    follow<Record<string, string>>("champions", "get_champions", (m) => (store.champions = toNumKeys(m))),
    follow<IconMap>("icons", "get_icons", (m) => (store.icons = m)),
    follow<UpdateStatus>("update", "update_status", (u) => (store.update = u)),
    listen("review", () => reviewListeners.forEach((f) => f())),
    listen<{ championId: number; lines: ImportLine[] }>("lock-import", (e) => {
      draftUi.imported = e.payload.lines;
      draftUi.importedFor = e.payload.championId;
    }),
  ]);
  const failed = parts.filter((p) => p.status === "rejected");
  failed.forEach((p) => reportUi(`init: ${p.reason}`));
  // Without the state there is nothing to show; the rest only leaves out icons or names.
  if (parts[0].status === "rejected") throw parts[0].reason;
}

/** Look for a newer release now (Settings button). */
export async function updateCheck(): Promise<void> {
  if (isTauri) store.update = await invoke<UpdateStatus>("update_check");
}

/** Download, install and restart (only on a click). */
export async function updateInstall(): Promise<void> {
  if (isTauri) await invoke("update_install");
}

const DDRAGON = "https://ddragon.leagueoflegends.com/cdn";

/** Data Dragon champion portrait by id (preferred) or display name; "" when unknown. */
export function champIconUrl(id?: number, name?: string): string {
  const { version, byId, byName } = store.icons;
  if (!version) return "";
  const key = (id ? byId[String(id)] : undefined) ?? (name ? byName[name.toLowerCase()] : undefined);
  return key ? `${DDRAGON}/${version}/img/champion/${key}.png` : "";
}

/** Data Dragon item icon; "" when no patch version is known yet. */
export function itemIconUrl(id: number): string {
  const v = store.icons.version;
  return v && id ? `${DDRAGON}/${v}/img/item/${id}.png` : "";
}

const SPELL_KEYS: Record<number, string> = {
  1: "SummonerBoost", 3: "SummonerExhaust", 4: "SummonerFlash", 6: "SummonerHaste", 7: "SummonerHeal",
  11: "SummonerSmite", 12: "SummonerTeleport", 13: "SummonerMana", 14: "SummonerDot", 21: "SummonerBarrier",
  32: "SummonerSnowball",
};

/** Data Dragon summoner spell icon by spell id. */
export function spellIconUrl(id: number): string {
  const v = store.icons.version;
  const key = SPELL_KEYS[id];
  return v && key ? `${DDRAGON}/${v}/img/spell/${key}.png` : "";
}

// Stat shards are not in runesReforged.json; Data Dragon still hosts their icons.
const SHARD_ICONS: Record<number, string> = {
  5008: "AdaptiveForce", 5005: "AttackSpeed", 5007: "CDRScaling", 5002: "Armor", 5003: "MagicRes",
  5001: "HealthScaling", 5011: "HealthPlus", 5010: "MovementSpeed", 5013: "Tenacity",
};

/** Data Dragon rune, rune style or stat shard icon by id; "" when unknown. */
export function runeIconUrl(id: number): string {
  const path = store.icons.runes?.[String(id)];
  if (path) return `${DDRAGON}/img/${path}`;
  const shard = SHARD_ICONS[id];
  return shard ? `${DDRAGON}/img/perk-images/StatMods/StatMods${shard}Icon.png` : "";
}

/** `8100:8112,8126,8140,8105|8200:8224,8233|5008,5008,5001` -> keystone + runes, then shards. */
function runePageIcons(option: string): string[] {
  const [prim = "", sub = "", shards = ""] = option.split("|");
  const ids = (s: string) => (s.includes(":") ? s.split(":")[1] : s).split(",").map(Number).filter(Boolean);
  return [...ids(prim), ...ids(sub), ...ids(shards)].map(runeIconUrl).filter(Boolean);
}

/** Icons for a loadout option: item ids (start, core, boots), spell ids ("4+14") or runes. */
export function optionIcons(kind: string, option: string): string[] {
  const ids = (option.match(/\d+/g) ?? []).map(Number);
  if (kind === "spells") return ids.map(spellIconUrl).filter(Boolean);
  if (kind === "keystone") return ids.map(runeIconUrl).filter(Boolean);
  if (kind === "runes") return runePageIcons(option);
  if (["start", "boots", "core_path", "core1", "core2", "core3", "vs_comp"].includes(kind))
    return ids.filter((i) => i >= 1000).map(itemIconUrl).filter(Boolean);
  return [];
}

function toNumKeys(m: Record<string, string>): Record<number, string> {
  const out: Record<number, string> = {};
  for (const [k, v] of Object.entries(m)) out[Number(k)] = v;
  return out;
}

export function champName(id: number): string {
  if (!id) return "";
  return store.champions[id] ?? `Champion ${id}`;
}

let browserSettings: Settings | null = null;

/** The settings as last read or saved, for controls that show the same one in two places. */
class Saved {
  settings = $state.raw<Settings | null>(null);
}
export const saved = new Saved();

export async function getSettings(): Promise<Settings> {
  if (isTauri) {
    const s = await invoke<Settings>("get_settings");
    saved.settings = structuredClone(s);
    return s;
  }
  browserSettings ??= (await mock()).mockSettings;
  saved.settings = browserSettings;
  return structuredClone(browserSettings);
}

export async function saveSettings(s: Settings): Promise<Settings> {
  if (!isTauri) {
    saved.settings = browserSettings = structuredClone(s);
    return s;
  }
  const r = await invoke<Settings>("save_settings", { new: s });
  saved.settings = structuredClone(r);
  return r;
}

/** Change stored settings: read what's there now, apply `change`, write it back. One at a time, so two
 *  controls changed right after each other don't undo one another. */
let settingsQueue: Promise<unknown> = Promise.resolve();
export function changeSettings(change: (cur: Settings) => void): Promise<Settings> {
  const run = settingsQueue.then(async () => {
    const cur = await getSettings();
    change(cur);
    return saveSettings(cur);
  });
  settingsQueue = run.catch(() => {});
  return run;
}

/** Accounts the data plant knows (lowercase `name#tag`); `null` when the profile can't be read. */
export async function plantAccountKeys(): Promise<string[] | null> {
  return isTauri ? invoke<string[] | null>("plant_account_keys") : ["testme#euw"];
}

export async function listMonitors(): Promise<MonitorInfo[]> {
  return isTauri ? invoke<MonitorInfo[]>("list_monitors") : (await mock()).mockMonitors;
}

export async function moveToMonitor(name: string): Promise<void> {
  if (isTauri) await invoke("move_to_monitor", { name });
}

export async function hideWindow(): Promise<void> {
  if (isTauri) await invoke("hide_window");
}

/** Close the post-game screen. */
export async function dismissLastGame(): Promise<void> {
  if (isTauri) await invoke("dismiss_last_game");
  else store.snap = { ...store.snap, lastGame: null };
}

export interface ImportLine {
  part: "runes" | "spells" | "items";
  ok: boolean;
  message: string;
}

/** What I picked and saw in this champ select. Kept outside the screen, so opening a matchup or the
 *  settings during the draft doesn't lose it; a new champ select starts empty. */
class DraftUi {
  /** Rune page / spell pair picked per champion (default: the most played). */
  runes = $state<Record<number, string>>({});
  spells = $state<Record<number, string>>({});
  /** Result of the last import and the champion it was for. */
  imported = $state.raw<ImportLine[]>([]);
  importedFor = $state(0);
  chat = $state.raw<ChatTurn[]>([]);
  /** The last written tips and comp read, with the draft state they were for. */
  tips = $state.raw<{ for: string; result: TipsResult } | null>(null);
  comp = $state.raw<{ for: string; lines: CompLine[] } | null>(null);
  reset() {
    this.runes = {};
    this.spells = {};
    this.imported = [];
    this.importedFor = 0;
    this.chat = [];
    this.tips = null;
    this.comp = null;
    goingFor.championId = 0;
    goingFor.itemId = 0;
  }
}
export const draftUi = new DraftUi();

/** Remember the rune page, spell pair or 1st item picked for my champion (used by both imports). */
export async function chooseLoadout(championId: number, pick: { runes?: string; spells?: string; firstItem?: number }): Promise<void> {
  if (isTauri) await invoke("choose_loadout", { championId, runes: null, spells: null, firstItem: null, ...pick }).catch(() => {});
}

/** The 1st item I'm going for, kept from champ select into the game. */
export const goingFor = $state({ championId: 0, itemId: 0 });

/** The branch of the 1st item I clicked, if any. */
export function pickedBranch(path: BuildPath | null | undefined): BuildBranch | undefined {
  if (!path || goingFor.championId !== path.championId) return undefined;
  return path.branches.find((b) => b.itemId === goingFor.itemId);
}

export function goFor(championId: number, itemId: number): void {
  goingFor.championId = championId;
  goingFor.itemId = itemId;
  void chooseLoadout(championId, { firstItem: itemId });
}

/** User-clicked import of the current loadout into the League client. */
export async function importLoadout(parts: ImportLine["part"][]): Promise<ImportLine[]> {
  if (!isTauri) {
    await new Promise((r) => setTimeout(r, 400));
    return parts.map((part) => ({ part, ok: part !== "spells", message: part === "spells" ? "spells can only be set during champ select" : "done (mock)" }));
  }
  return invoke<ImportLine[]>("import_loadout", { parts });
}

/** User-clicked champ select action: hover a pick or ban, or lock a ban the user confirmed. */
export async function champSelectAct(championId: number, kind: "pick" | "ban", lock = false): Promise<string> {
  if (!isTauri) return lock ? "banned (mock)" : "hovered (mock)";
  return invoke<string>("champ_select_act", { championId, kind, lock });
}

/** Comfort in win-probability points for experience `x` (games), as bundle.rs computes it. */
export function comfortPp(c: ComfortCurve, x: number, recent = 0): number {
  const cap = Math.max(1, c.mainGames);
  const climb = Math.log(1 + Math.min(Math.max(x, 0), cap) / 25) / Math.log(1 + cap / 25);
  const exp = -c.penaltyPp * Math.exp(-x / Math.max(1, c.learnGames)) + c.mainPp * climb;
  return exp + c.recentPp * (1 - Math.exp(-recent / 5));
}

/** My champions' comfort under `curve` in `role` (not saved). */
export async function comfortPreview(curve: ComfortCurve, role: string): Promise<ComfortRow[]> {
  if (isTauri) return invoke<ComfortRow[]>("comfort_preview", { curve, role });
  const mock: [number, string, number, number, number, number][] = [
    [112, "Viktor", 13, 14, 469880, 2], [142, "Zoe", 23, 30, 429503, 6], [910, "Hwei", 59, 71, 132328, 12],
    [34, "Anivia", 4, 5, 148639, 0], [103, "Ahri", 7, 7, 82029, 1], [41, "Gangplank", 0, 0, 20990, 0],
  ];
  return mock
    .map(([id, name, rg, all, m, recent]) => {
      const x = rg + curve.offRole * (all - rg) + (curve.masteryWeight * m) / Math.max(1, curve.pointsPerGame);
      return {
        championId: id, championName: name, roleGames: rg, allGames: all, mastery: m, recentGames: recent,
        experience: Math.round(x * 10) / 10, comfortPp: Math.round(comfortPp(curve, x, recent) * 10) / 10, resultsPp: 0,
      };
    })
    .sort((a, b) => b.comfortPp - a.comfortPp);
}

/** The last champ-select game plan, kept for the in-game view (and across a client restart). */
const PLAN_KEY = "smartlol.lastPlan";
export const lastPlan = $state<{ result: TipsResult | null; at: number }>(
  (() => {
    try {
      const p = JSON.parse(localStorage.getItem(PLAN_KEY) ?? "null");
      if (typeof p?.at === "number" && typeof p.result?.champion === "string" && Array.isArray(p.result.tips)) return p;
    } catch {
      /* unreadable: start without one */
    }
    return { result: null, at: 0 };
  })(),
);
export function keepPlan(r: TipsResult) {
  lastPlan.result = r;
  lastPlan.at = Date.now();
  try {
    localStorage.setItem(PLAN_KEY, JSON.stringify({ result: r, at: lastPlan.at }));
  } catch {
    /* storage full or unavailable: the in-memory copy still works */
  }
}

/** Haiku tips for the current champ select or queue (cached per context on the Rust side). */
export async function gameTips(): Promise<TipsResult> {
  if (!isTauri) {
    await new Promise((r) => setTimeout(r, 600));
    return {
      key: "mock", champion: "Zed", role: "MIDDLE", mode: "champ_select", error: null,
      tips: [
        { topic: "Lane", text: "Jinx goes bot (99%), so your lane is open: shove wave 2 for level 2 and look for the first shadow-W trade when their Q is down." },
        { topic: "Build", text: "Rush Youmuu's (+1.2 pts over 900 games); go Serylda's second only if two enemies stack armor." },
        { topic: "Spike", text: "Level 6 plus your first item around 13 min is your roaming window before Jinx completes her first item (~14)." },
        { topic: "Mindset", text: "Hit 8.1 CS/min (p75 benchmark) before roaming; missed waves delay your item spike more than a failed roam." },
      ],
    };
  }
  return invoke<TipsResult>("game_tips");
}

/** Phase plan of the running game; null without real stats. Never changes during a game. */
export async function gamePlan(): Promise<GamePlan | null> {
  return isTauri ? invoke<GamePlan | null>("game_plan") : (await mock()).mockPlan();
}

/** Tips for the running game's draft (every lane certain). Ask once per game. */
export async function liveTips(): Promise<TipsResult> {
  return isTauri ? invoke<TipsResult>("live_tips") : (await mock()).mockLiveTips();
}

/** Haiku read of both team comps (cached per draft state in the backend). */
export async function compRead(): Promise<CompReadReply> {
  if (!isTauri) {
    await new Promise((r) => setTimeout(r, 800));
    return {
      key: "mock", error: null,
      lines: [
        { label: "Our win condition", text: "Lee Sin and Zed pick off Jinx before fights; play around their level 6 and first item, then force dragon 2." },
        { label: "Their win condition", text: "Jinx scales: if fights go long she resets with her passive and cleans up." },
        { label: "Cover", text: "Your lanes are the weak part (−2.3). Ahri beats Zed early: give up the first waves and look for Lee Sin at level 3." },
        { label: "Exploit", text: "They have no hard engage yet; Morgana's black shield blocks one pick, so bait it first." },
        { label: "Synergy", text: "Lee Sin's R kicks a target into Zed's death mark range." },
        { label: "Watch out", text: "Morgana Q into Jinx E chains for a full catch on Zed." },
      ],
    };
  }
  return invoke<CompReadReply>("comp_read");
}

/** Draft chat; an empty question asks why the top 3 picks rank as they do. */
export async function draftChat(question: string, history: ChatTurn[]): Promise<ChatReply> {
  if (!isTauri) {
    await new Promise((r) => setTimeout(r, 700));
    return {
      error: null,
      answer: question
        ? "Into Jinx bot and Lee Sin jungle, Zed's edge is mostly strength (+1.2) and synergy with your jungler (+0.4). Small effects; play for lane priority and first dragon."
        : "Yasuo: +2.4, mostly champion strength (+1.9) and a small edge vs Jinx (+0.6); his windwall blocks her rockets in skirmishes.\nZed: +1.7 from strength (+1.2) and synergy with Lee Sin (+0.4); shove and roam with him.\nCaitlyn: +1.0 strength, but −0.4 blind-pick risk; only take her mid if you have played her.",
    };
  }
  return invoke<ChatReply>("draft_chat", { question, history });
}

/** Dev helper: show a fixture state (browser: mock data; Tauri debug build: Rust fixture). */
export async function loadFixture(kind: "disconnected" | "idle" | "champselect" | "ban" | "locked" | "full" | "early" | "kaisa" | "tear" | "ingame" | "aram" | "aramselect" | "postgame" | "keyexpired" | "oldpatch"): Promise<void> {
  if (!isTauri || kind === "keyexpired" || kind === "kaisa" || kind === "tear" || kind === "aram" || kind === "aramselect" || kind === "ban" || kind === "locked" || kind === "full" || kind === "oldpatch") {
    const next = (await mock()).mockSnapshots[kind];
    if (next.champSelect && !store.snap.champSelect) draftUi.reset();
    store.snap = next;
    return;
  }
  await invoke("debug_fixture", { kind });
}

// ---- M4 post-game review ---------------------------------------------------

export async function reviewInfo(): Promise<ReviewInfo> {
  return isTauri ? invoke<ReviewInfo>("review_info") : (await mock()).mockReview.info;
}

export async function reviewList(limit = 30): Promise<ReviewListItem[]> {
  return isTauri ? invoke<ReviewListItem[]>("review_list", { limit }) : (await mock()).mockReview.list.slice(0, limit);
}

export async function reviewGame(matchId: string): Promise<ReviewGame | null> {
  return isTauri ? invoke<ReviewGame | null>("review_game", { matchId }) : (await mock()).mockReview.game(matchId);
}

/** Account analysis: my (or my duo's) last games vs the benchmark for the same champion-role. */
export async function formReport(owner: "me" | "duo", limit: number): Promise<FormReport> {
  return isTauri ? invoke<FormReport>("form_report", { owner, limit }) : (await mock()).mockForm(owner, limit);
}

/** My and my duo's Solo/Duo rank from the League client (empty when it isn't running). */
export async function ranks(): Promise<OwnerRank[]> {
  return isTauri ? invoke<OwnerRank[]>("ranks") : (await mock()).mockRank;
}

/** My champions with comfort numbers for one lane (suggestions for the lane pool). */
export async function comfortRows(role: string): Promise<ComfortRow[]> {
  if (!isTauri) return (await mock()).mockComfortRows(role);
  const s = await getSettings();
  return invoke<ComfortRow[]>("comfort_preview", { curve: s.draftWeights.curve, role });
}

/** How me and my duo do together, over the last `days` days (0 = everything stored). */
export async function duoReport(days: number): Promise<DuoReport> {
  return isTauri ? invoke<DuoReport>("duo_report", { days }) : (await mock()).mockDuo(days);
}

/** One champion vs one lane opponent; 0 / "" picks my most-played champion / most-faced opponent / role. */
export async function matchupReport(t: MatchupTarget): Promise<MatchupReport> {
  const args = { role: t.role || null, me: t.me || null, enemy: t.enemy || null };
  return isTauri ? invoke<MatchupReport>("matchup_report", args) : (await mock()).mockMatchup(t);
}

/** Matchup view: open (non-null) on this target. Set from the header or a lane row in champ select. */
export const matchupNav = $state<{ target: MatchupTarget | null }>({ target: null });

/** Haiku focus points (rejects with a reason when offline / no key: show numbers only). */
export async function reviewSummary(matchId: string): Promise<string[]> {
  if (!isTauri) throw new Error("no API key in browser mock");
  return invoke<string[]>("review_summary", { matchId });
}

const reviewListeners = new Set<() => void>();

/** Call `cb` when new review data is in (after a game, or a new file from the plant).
 *  Returns the function that stops it: return that from `onMount`. */
export function onReviewChanged(cb: () => void): () => void {
  reviewListeners.add(cb);
  return () => void reviewListeners.delete(cb);
}
