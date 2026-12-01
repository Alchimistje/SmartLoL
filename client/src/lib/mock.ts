// Browser-only preview data (`npm run dev` without Tauri). Same shapes the Rust
// side produces from the synthetic fixtures in src-tauri/tests/fixtures.
import type { Settings, MonitorInfo, Snapshot, SlotView } from "./types";
import { emptySnapshot } from "./types";

export const mockChampions: Record<number, string> = {
  25: "Morgana", 51: "Caitlyn", 64: "Lee Sin", 86: "Garen", 99: "Lux", 122: "Darius",
  157: "Yasuo", 222: "Jinx", 238: "Zed", 412: "Thresh",
};

const party = {
  queueId: 420,
  members: [
    { riotId: "TestMe#EUW", isMe: true, isLeader: true, firstPosition: "MIDDLE", secondPosition: "TOP" },
    { riotId: "TestDuo#EUW", isMe: false, isLeader: false, firstPosition: "JUNGLE", secondPosition: "UTILITY" },
  ],
};

const base: Snapshot = {
  ...emptySnapshot,
  lcuConnected: true,
  me: "TestMe#EUW",
  meLevel: 321,
  phase: "Lobby",
  party,
  bundle: { source: "mock (browser preview)", patch: "-", isMock: true },
};

const slot = (cellId: number, o: Partial<SlotView>): SlotView => ({
  cellId, championId: 0, hoverChampionId: 0, role: "", spell1Id: 0, spell2Id: 0,
  isMe: false, isDuo: false, riotId: null, ...o,
});

export const mockSnapshots: Record<string, Snapshot> = {
  disconnected: { ...emptySnapshot, bundle: base.bundle },
  idle: base,
  champselect: {
    ...base,
    phase: "ChampSelect",
    champSelect: {
      phase: "BAN_PICK",
      myCellId: 2,
      myRole: "middle",
      myTeam: [
        slot(0, { hoverChampionId: 25, role: "top", spell1Id: 4, spell2Id: 12 }),
        slot(1, { championId: 64, role: "jungle", spell1Id: 4, spell2Id: 11, isDuo: true, riotId: "TestDuo#EUW" }),
        slot(2, { hoverChampionId: 238, role: "middle", spell1Id: 4, spell2Id: 14, isMe: true, riotId: "TestMe#EUW" }),
        slot(3, { role: "bottom", spell1Id: 4, spell2Id: 7 }),
        slot(4, { role: "utility", spell1Id: 4, spell2Id: 3 }),
      ],
      theirTeam: [slot(5, { championId: 222 }), slot(6, {}), slot(7, {}), slot(8, {}), slot(9, {})],
      myBans: [86],
      theirBans: [99],
      myBanHover: 0,
      currentAction: { kind: "pick", isMine: true, isAlly: true },
    },
    draft: {
      picks: [
        { championId: 157, championName: "Yasuo", deltaWp: 2.4, sampleSize: 4200, reason: "placeholder (mock data)" },
        { championId: 238, championName: "Zed", deltaWp: 1.7, sampleSize: 3300, reason: "placeholder (mock data)" },
        { championId: 51, championName: "Caitlyn", deltaWp: 1.0, sampleSize: 2400, reason: "placeholder (mock data)" },
      ],
      bans: [
        { championId: 25, championName: "Morgana", deltaWp: 1.8, sampleSize: 9000, reason: "placeholder (mock data)" },
        { championId: 122, championName: "Darius", deltaWp: 1.4, sampleSize: 7500, reason: "placeholder (mock data)" },
      ],
      loadout: {
        championId: 238, keystone: "Conqueror", secondaryTree: "Resolve", summoners: ["Flash", "Teleport"],
        startingItems: ["Doran's Blade", "Health Potion"], coreItems: ["Item A", "Item B", "Item C"],
        skillOrder: "Q > E > W", wpa: 1.2, sampleSize: 1830,
      },
    },
  },
  ingame: {
    ...base,
    phase: "InProgress",
    live: {
      gameMode: "CLASSIC",
      gameTime: 812.3,
      myGold: 1234.5,
      iAmDead: true,
      allies: [
        { championName: "Zed", isAlly: true, isMe: true, isDuo: false, riotId: "TestMe#EUW", position: "middle", level: 9, kills: 4, deaths: 3, assists: 2, cs: 98,
          items: [{ itemID: 1036, displayName: "Long Sword", slot: 0, count: 1 }, { itemID: 3142, displayName: "Youmuu's Ghostblade", slot: 1, count: 1 }] },
        { championName: "Lee Sin", isAlly: true, isMe: false, isDuo: true, riotId: "TestDuo#EUW", position: "jungle", level: 8, kills: 2, deaths: 1, assists: 6, cs: 70, items: [] },
        { championName: "Morgana", isAlly: true, isMe: false, isDuo: false, riotId: null, position: "top", level: 8, kills: 0, deaths: 0, assists: 1, cs: 80, items: [] },
      ],
      enemies: [
        { championName: "Jinx", isAlly: false, isMe: false, isDuo: false, riotId: null, position: "bottom", level: 9, kills: 5, deaths: 1, assists: 0, cs: 120,
          items: [{ itemID: 6672, displayName: "Kraken Slayer", slot: 0, count: 1 }] },
        { championName: "Thresh", isAlly: false, isMe: false, isDuo: false, riotId: null, position: "utility", level: 7, kills: 0, deaths: 2, assists: 5, cs: 10, items: [] },
      ],
    },
    liveAdvice: {
      nextItems: [
        { itemId: 0, itemName: "Next item (mock)", wpa: 0.9, sampleSize: 2400, reason: "placeholder (mock data)" },
        { itemId: 0, itemName: "Alternative (mock)", wpa: 0.4, sampleSize: 1100, reason: "placeholder (mock data)" },
      ],
      focus: ["Deaths are stacking. Breathe, reset, play the next wave safe.", "Dead: good moment to check the next item."],
    },
  },
};

export const mockSettings: Settings = {
  hotkey: "Ctrl+Shift+L",
  monitor: null,
  bundlePath: "\\\\10.11.4.1\\SmartLoLData\\bundles\\",
};

export const mockMonitors: MonitorInfo[] = [
  { name: "\\\\.\\DISPLAY1", width: 2560, height: 1440, x: 0, y: 0, primary: true, current: false },
  { name: "\\\\.\\DISPLAY2", width: 1920, height: 1080, x: 2560, y: 0, primary: false, current: true },
];
