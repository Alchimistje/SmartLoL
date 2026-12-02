// Single source of truth for the UI. In Tauri it listens to the Rust `state`
// event; in a plain browser (`npm run dev`) it serves mock data so the UI can
// be worked on without League running.
import type { MonitorInfo, ReviewGame, ReviewInfo, ReviewListItem, Settings, Snapshot } from "./types";
import { emptySnapshot } from "./types";
import { mockChampions, mockMonitors, mockReview, mockSettings, mockSnapshots } from "./mock";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface IconMap {
  version: string;
  byId: Record<string, string>;
  byName: Record<string, string>;
}

export const store = $state({
  snap: emptySnapshot as Snapshot,
  champions: {} as Record<number, string>,
  icons: { version: "", byId: {}, byName: {} } as IconMap,
});

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function init(): Promise<void> {
  if (!isTauri) {
    store.champions = mockChampions;
    store.snap = mockSnapshots.champselect;
    store.icons = mockIcons();
    return;
  }
  const { listen } = await import("@tauri-apps/api/event");
  await listen<Snapshot>("state", (e) => (store.snap = e.payload));
  await listen<Record<string, string>>("champions", (e) => (store.champions = toNumKeys(e.payload)));
  store.snap = await invoke<Snapshot>("get_snapshot");
  store.champions = toNumKeys(await invoke<Record<string, string>>("get_champions"));
  await listen<IconMap>("icons", (e) => (store.icons = e.payload));
  store.icons = await invoke<IconMap>("get_icons");
}

const DDRAGON = "https://ddragon.leagueoflegends.com/cdn";

/** Data Dragon champion portrait by id (preferred) or display name; "" when unknown. */
export function champIconUrl(id?: number, name?: string): string {
  const { version, byId, byName } = store.icons;
  if (!version) return "";
  const key = (id ? byId[String(id)] : undefined) ?? (name ? byName[name.toLowerCase()] : undefined);
  return key ? `${DDRAGON}/${version}/img/champion/${key}.png` : "";
}

// Browser dev mode: build keys from mock names (Data Dragon keys are the name without spaces/punctuation,
// close enough for previewing).
function mockIcons(): IconMap {
  const byId: Record<string, string> = {};
  const byName: Record<string, string> = {};
  for (const [id, name] of Object.entries(mockChampions)) {
    const key = name.replace(/[^A-Za-z]/g, "");
    byId[id] = key;
    byName[name.toLowerCase()] = key;
  }
  return { version: "16.23.1", byId, byName };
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

let browserSettings = { ...mockSettings };

export async function getSettings(): Promise<Settings> {
  return isTauri ? invoke<Settings>("get_settings") : { ...browserSettings };
}

export async function saveSettings(s: Settings): Promise<Settings> {
  if (!isTauri) return (browserSettings = { ...s });
  return invoke<Settings>("save_settings", { new: s });
}

export async function listMonitors(): Promise<MonitorInfo[]> {
  return isTauri ? invoke<MonitorInfo[]>("list_monitors") : mockMonitors;
}

export async function moveToMonitor(name: string): Promise<void> {
  if (isTauri) await invoke("move_to_monitor", { name });
}

export async function hideWindow(): Promise<void> {
  if (isTauri) await invoke("hide_window");
}

/** Dev helper: show a fixture state (browser: mock data; Tauri debug build: Rust fixture). */
export async function loadFixture(kind: "disconnected" | "idle" | "champselect" | "ingame"): Promise<void> {
  if (!isTauri) {
    store.snap = mockSnapshots[kind];
    return;
  }
  await invoke("debug_fixture", { kind });
}

// ---- M4 post-game review ---------------------------------------------------

export async function reviewInfo(): Promise<ReviewInfo> {
  return isTauri ? invoke<ReviewInfo>("review_info") : mockReview.info;
}

export async function reviewList(limit = 30): Promise<ReviewListItem[]> {
  return isTauri ? invoke<ReviewListItem[]>("review_list", { limit }) : mockReview.list;
}

export async function reviewGame(matchId: string): Promise<ReviewGame | null> {
  return isTauri ? invoke<ReviewGame | null>("review_game", { matchId }) : mockReview.game(matchId);
}

/** Haiku focus points (rejects with a reason when offline / no key: show numbers only). */
export async function reviewSummary(matchId: string): Promise<string[]> {
  if (!isTauri) throw new Error("no API key in browser mock");
  return invoke<string[]>("review_summary", { matchId });
}

/** Called when the loader picked up new review data. */
export async function onReviewChanged(cb: () => void): Promise<void> {
  if (!isTauri) return;
  const { listen } = await import("@tauri-apps/api/event");
  await listen("review", cb);
}
