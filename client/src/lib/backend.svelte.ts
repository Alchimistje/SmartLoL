// Single source of truth for the UI. In Tauri it listens to the Rust `state`
// event; in a plain browser (`npm run dev`) it serves mock data so the UI can
// be worked on without League running.
import type { MonitorInfo, Settings, Snapshot } from "./types";
import { emptySnapshot } from "./types";
import { mockChampions, mockMonitors, mockSettings, mockSnapshots } from "./mock";

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export const store = $state({
  snap: emptySnapshot as Snapshot,
  champions: {} as Record<number, string>,
});

async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(cmd, args);
}

export async function init(): Promise<void> {
  if (!isTauri) {
    store.champions = mockChampions;
    store.snap = mockSnapshots.champselect;
    return;
  }
  const { listen } = await import("@tauri-apps/api/event");
  await listen<Snapshot>("state", (e) => (store.snap = e.payload));
  await listen<Record<string, string>>("champions", (e) => (store.champions = toNumKeys(e.payload)));
  store.snap = await invoke<Snapshot>("get_snapshot");
  store.champions = toNumKeys(await invoke<Record<string, string>>("get_champions"));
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
