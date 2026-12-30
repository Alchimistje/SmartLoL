// Browser-only preview data (`npm run dev` without Tauri). Same shapes the Rust
// side produces from the synthetic fixtures in src-tauri/tests/fixtures.
import type { GamePlan, DuoPair, DuoReport, Fight, MatchupReport, MatchupTarget, MyRecord, FormMetric, FormReport, Settings, MonitorInfo, Snapshot, SlotView, ReviewGame, ReviewInfo, ReviewListItem, BuildPath, TipsResult, OwnerRank, ComfortRow } from "./types";
import { emptySnapshot } from "./types";
import type { IconMap } from "./backend.svelte";

export const mockChampions: Record<number, string> = {
  25: "Morgana", 51: "Caitlyn", 64: "Lee Sin", 86: "Garen", 99: "Lux", 122: "Darius",
  157: "Yasuo", 222: "Jinx", 238: "Zed", 412: "Thresh", 145: "Kai'Sa", 10: "Kayle", 7: "LeBlanc", 61: "Orianna",
  254: "Vi", 134: "Syndra", 112: "Viktor", 84: "Akali", 517: "Sylas", 121: "Kha'Zix", 104: "Graves", 103: "Ahri", 3: "Galio", 1: "Annie", 141: "Kayn", 234: "Viego", 120: "Hecarim",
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
  bundle: { source: "mock (browser preview)", patch: "-", isMock: true, games: 0, builtTs: 0, hasProfile: false },
  pool: [
    { owner: "me", roles: [
      { role: "TOP", picks: [], learn: [
        { rank: 1, championId: 10, championName: "Kayle", kind: "learn", gainWp: 0.9, blindWp: 0.4, covers: ["Darius", "Garen"] },
      ] },
      { role: "MIDDLE", picks: [
        { rank: 1, championId: 238, championName: "Zed", kind: "played", gainWp: 2.1, blindWp: 1.4, covers: [] },
        { rank: 2, championId: 7, championName: "LeBlanc", kind: "played", gainWp: 0.6, blindWp: 0.2, covers: ["Syndra"] },
        { rank: 3, championId: 157, championName: "Yasuo", kind: "played", gainWp: 0.3, blindWp: 0.1, covers: ["Viktor"] },
      ], learn: [
        { rank: 4, championId: 61, championName: "Orianna", kind: "learn", gainWp: 0.7, blindWp: 0.9, covers: ["Akali", "Sylas"] },
      ] },
      { role: "BOTTOM", picks: [
        { rank: 1, championId: 145, championName: "Kai'Sa", kind: "played", gainWp: 1.6, blindWp: 1.1, covers: [] },
        { rank: 2, championId: 51, championName: "Caitlyn", kind: "played", gainWp: 0.5, blindWp: 0.6, covers: ["Jinx"] },
      ], learn: [] },
    ] },
    { owner: "duo", roles: [
      { role: "JUNGLE", picks: [
        { rank: 1, championId: 64, championName: "Lee Sin", kind: "played", gainWp: 1.9, blindWp: 1.2, covers: [] },
      ], learn: [
        { rank: 2, championId: 254, championName: "Vi", kind: "learn", gainWp: 0.6, blindWp: 0.8, covers: ["Kha'Zix", "Graves"] },
      ] },
    ] },
  ],
  patchAlerts: {
    oldPatch: "16.23",
    newPatch: "16.24",
    lines: [
      { owner: "me", championId: 145, championName: "Kai'Sa", role: "BOTTOM", kind: "strength", text: "+1.8 pts", deltaWp: 1.8, games: 2400, old: "", new: "" },
      { owner: "me", championId: 145, championName: "Kai'Sa", role: "BOTTOM", kind: "best_core1", text: "best core1: Kraken Slayer → Statikk Shiv", deltaWp: null, games: 2400, old: "6672", new: "3087" },
      { owner: "me", championId: 145, championName: "Kai'Sa", role: "BOTTOM", kind: "best_spells", text: "best spells: Flash + Heal → Flash + Barrier", deltaWp: null, games: 2400, old: "4,7", new: "4,21" },
      { owner: "duo", championId: 64, championName: "Lee Sin", role: "JUNGLE", kind: "strength", text: "-1.6 pts", deltaWp: -1.6, games: 3100, old: "", new: "" },
      { owner: "me", championId: 238, championName: "Zed", role: "MIDDLE", kind: "strength", text: "+0.7 pts", deltaWp: 0.7, games: 5200, old: "", new: "" },
    ],
  },
  plant: { state: "ok", keyRejectedSince: null, updatedTs: Date.now() / 1000 - 40, ownCrawledTs: Date.now() / 1000 - 600, profileTs: Date.now() / 1000 - 900 },
};

const slot = (cellId: number, o: Partial<SlotView>): SlotView => ({
  cellId, championId: 0, hoverChampionId: 0, role: "", spell1Id: 0, spell2Id: 0,
  isMe: false, isDuo: false, riotId: null, ...o,
});


const bo = (itemId: number, itemName: string, gold: number, wpa: number, games: number, owned = false, vsComp = false, extraIds: number[] = []) =>
  ({ itemId, extraIds, itemName, gold, wpa, wpaSe: 0.5, games, owned, vsComp,
    avgP: itemId === 6333 ? 0.61 : 0.52, winMore: itemId === 6333, behind: games > 2000 ? wpa - 0.6 : null, even: games > 2000 ? wpa : null, ahead: games > 2000 ? wpa + 0.5 : null });
const vsAhri = (share: number, usualShare: number, games: number) => ({ championId: 103, championName: "Ahri", share, usualShare, games });
function mockBuild(live: boolean, vs = live): BuildPath {
  const path: BuildPath = {
    branches: [],
    championId: 238,
    role: "MIDDLE",
    live,
    vsComp: "healing",
    steps: [
      { kind: "start", status: live ? "done" : "current", components: [], goldLeft: 0, target: 0,
        options: [bo(1055, "Doran's Blade", 500, 0.4, 61000, live, false, [2003]), bo(1036, "Long Sword", 350, -0.2, 9000)] },
      ...(live ? [] : [{ kind: "back" as const, status: "next" as const, components: [], goldLeft: 0, target: 0,
        options: [bo(1036, "Long Sword", 350, -0.9, 15740), bo(1037, "Pickaxe", 875, 2.6, 19890), bo(1037, "Pickaxe + Long Sword", 1225, 2.9, 4560, false, false, [1036]), bo(3133, "The Brutalizer", 1337, 1.8, 6930)] }]),
      { kind: "item1", status: live ? "done" : "next", components: [], goldLeft: 0, target: 0,
        options: [bo(3142, "Youmuu's Ghostblade", 2800, 1.1, 42000, live), bo(6692, "Eclipse", 2900, 0.6, 18000), bo(6691, "Duskblade", 3100, -0.3, 4000)] },
      { kind: "boots", status: "next", components: [], goldLeft: 0, target: 0,
        options: [bo(3158, "Ionian Boots of Lucidity", 900, 0.9, 30000), bo(3047, "Plated Steelcaps", 1200, 1.4, 5200), { ...bo(3111, "Mercury's Treads", 1250, 0.2, 7000), vs: vs ? vsAhri(0.41, 0.17, 1320) : null }] },
      { kind: "item2", status: live ? "current" : "next",
        components: live ? [{ itemId: 1036, gold: 350, owned: true }, { itemId: 3133, gold: 1100, owned: false }, { itemId: 3035, gold: 1100, owned: false }] : [],
        goldLeft: live ? 2650 : 0, target: live ? 6694 : 0,
        options: [bo(6694, "Serylda's Grudge", 3000, 1.5, 3500, false, true), bo(6692, "Eclipse", 2900, 0.9, 2100), bo(3033, "Mortal Reminder", 3000, 0.7, 1800, false, true)] },
      { kind: "item3", status: "next", components: [], goldLeft: 0, target: 0,
        options: [bo(6333, "Death's Dance", 3300, 2.1, 900), bo(3814, "Edge of Night", 2900, 0.4, 1400)] },
    ],
    late: [bo(3026, "Guardian Angel", 3200, 1.9, 600), bo(3036, "Lord Dominik's Regards", 3000, 0.8, 800), bo(3156, "Maw of Malmortius", 3100, -0.4, 300)],
  };
  if (live) return path;
  // Each 1st item with its own follow-up (numbers made up, like everything here).
  const item2 = [
    path.steps.find((s) => s.kind === "item2")!.options,
    [bo(3142, "Youmuu's Ghostblade", 2800, 1.3, 2900), bo(6694, "Serylda's Grudge", 3000, 0.8, 5100, false, true), bo(3814, "Edge of Night", 2900, 0.2, 1300)],
    [bo(6692, "Eclipse", 2900, 0.7, 900), bo(3142, "Youmuu's Ghostblade", 2800, -0.1, 640)],
  ];
  const keys = [[[8112, 0.71], [8369, 0.19], [8010, 0.08]], [[8010, 0.66], [8112, 0.31]], [[8112, 0.55], [8010, 0.4]]];
  path.branches = path.steps.find((s) => s.kind === "item1")!.options.map((o, i) => ({
    itemId: o.itemId,
    steps: path.steps.map((s) => (s.kind === "item2" ? { ...s, options: item2[i] } : s.kind === "boots" && i === 1 ? { ...s, options: [s.options[1], s.options[0], s.options[2]] } : s)),
    late: path.late,
    keystones: keys[i].map(([keystone, share]) => ({ keystone, share, games: Math.round(share * o.games) })),
  }));
  return path;
}

export const mockSnapshots: Record<string, Snapshot> = {
  disconnected: { ...emptySnapshot, bundle: base.bundle },
  idle: base,
  keyexpired: {
    ...base,
    plant: { state: "key", keyRejectedSince: Date.now() / 1000 - 5 * 3600, updatedTs: Date.now() / 1000 - 30, ownCrawledTs: Date.now() / 1000 - 5.2 * 3600, profileTs: Date.now() / 1000 - 5.2 * 3600 },
  },
  champselect: {
    ...base,
    phase: "ChampSelect",
    draftMs: 0.3,
    champSelect: {
      phase: "BAN_PICK",
      blueSide: true,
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
      bansLeft: false,
      onRift: true,
      myLocked: false,
      currentAction: { kind: "pick", isMine: true, isAlly: true },
    },
    draft: {
      build: mockBuild(false),
      difficulty: { level: "even", pp: 0.3, because: [{ championId: 222, championName: "Jinx", lane: false, pp: 0.3 }], unknown: 4 },
      scout: null,
      enemyRoles: [{ championId: 222, role: "BOTTOM", prob: 0.99 }],
      lanes: [
        { role: "TOP", ours: 25, theirs: 122, forecast: { gd15: -420, xpd15: -310, csd15: -9.5, ahead15: 0.36, games: 37 }, oursEcon: [1.2, -0.8], theirsEcon: [-0.6, 3.4] },
        { role: "JUNGLE", ours: 64, theirs: 0, forecast: null, oursEcon: [-2.4, 3.1], theirsEcon: null },
        { role: "MIDDLE", ours: 238, theirs: 0, forecast: null, oursEcon: [-1.5, 2.6], theirsEcon: null },
        { role: "BOTTOM", ours: 0, theirs: 222, forecast: null, oursEcon: null, theirsEcon: [-3.2, 1.1] },
        { role: "UTILITY", ours: 0, theirs: 0, forecast: null, oursEcon: null, theirsEcon: null },
      ],
      curve: { labels: ["<25", "25–30", "30–35", "35+"], ours: [0.56, 0.53, 0.48, 0.44], note: "Stronger early: try to end before 30 min" },
      comp: {
        ours: {
          members: [
            { championId: 25, role: "TOP", dmgClass: "AP", frontline: false, ranged: true, scalingPp: 0.8 },
            { championId: 64, role: "JUNGLE", dmgClass: "AD", frontline: false, ranged: false, scalingPp: -2.9 },
            { championId: 238, role: "MIDDLE", dmgClass: "AD", frontline: false, ranged: false, scalingPp: -0.7 },
          ],
          ad: 2, ap: 1, mixed: 0, frontline: 0, ranged: 1, scalingPp: -0.9, openRoles: ["BOTTOM", "UTILITY"],
        },
        theirs: {
          members: [{ championId: 222, role: "BOTTOM", dmgClass: "AD", frontline: false, ranged: true, scalingPp: 3.4 }],
          ad: 1, ap: 0, mixed: 0, frontline: 0, ranged: 1, scalingPp: 3.4, openRoles: ["TOP", "JUNGLE", "MIDDLE", "UTILITY"],
        },
        edge: [{ kind: "champions", pp: 1.4 }, { kind: "lanes", pp: 0 }, { kind: "matchups", pp: 0.3 }, { kind: "synergy", pp: 0.4 }, { kind: "comp", pp: -0.4 }],
        notes: ["Your team lacks range (45% likely to stay with 2 picks left): about -0.4 win-probability points."],
        needs: ["range"],
      },
      duo: {
        riotId: "Duo#EUW", role: "JUNGLE", championId: 64, locked: false,
        picks: [
          { championId: 64, championName: "Lee Sin", role: "JUNGLE", deltaWp: 1.9, sampleSize: 800, reason: "+1.1 duo comfort, +0.5 champion strength" },
          { championId: 254, championName: "Vi", role: "JUNGLE", deltaWp: 1.2, sampleSize: 610, reason: "+0.9 champion strength, +0.3 vs Jinx" },
          { championId: 121, championName: "Kha'Zix", role: "JUNGLE", deltaWp: 0.9, sampleSize: 500, reason: "+0.6 champion strength" },
          { championId: 141, championName: "Kayn", role: "JUNGLE", deltaWp: 0.7, sampleSize: 450, reason: "+0.4 duo comfort" },
          { championId: 234, championName: "Viego", role: "JUNGLE", deltaWp: 0.5, sampleSize: 400, reason: "+0.3 synergy with Zed" },
          { championId: 120, championName: "Hecarim", role: "JUNGLE", deltaWp: 0.3, sampleSize: 320, reason: "+0.3 champion strength" },
        ],
        pairs: [
          { meChampionId: 238, meRole: "MIDDLE", duoChampionId: 64, duoRole: "JUNGLE", deltaWp: 3.6, synergyPp: 0.4 },
          { meChampionId: 157, meRole: "MIDDLE", duoChampionId: 254, duoRole: "JUNGLE", deltaWp: 3.1, synergyPp: 0.6 },
        ],
        swap: null,
        loadout: null,
      },
      picks: [
        { championId: 157, championName: "Yasuo", role: "MIDDLE", deltaWp: 2.4, sampleSize: 420, reason: "+1.9 champion strength, +0.6 vs Jinx" },
        { championId: 238, championName: "Zed", role: "MIDDLE", deltaWp: 1.7, sampleSize: 330, reason: "+1.2 champion strength, +0.4 synergy with Lee Sin" },
        { championId: 51, championName: "Caitlyn", role: "MIDDLE", deltaWp: 1.0, sampleSize: 240, reason: "+1.4 champion strength, −0.4 blind-pick risk" },
        { championId: 103, championName: "Ahri", role: "MIDDLE", deltaWp: 0.9, sampleSize: 520, reason: "+0.7 champion strength, +0.2 vs Jinx" },
        { championId: 134, championName: "Syndra", role: "MIDDLE", deltaWp: 0.8, sampleSize: 410, reason: "+0.6 champion strength, +0.2 synergy with Lee Sin" },
        { championId: 61, championName: "Orianna", role: "MIDDLE", deltaWp: 0.7, sampleSize: 380, reason: "+0.9 champion strength, −0.2 vs Jinx" },
        { championId: 112, championName: "Viktor", role: "MIDDLE", deltaWp: 0.6, sampleSize: 350, reason: "+0.5 champion strength" },
        { championId: 517, championName: "Sylas", role: "MIDDLE", deltaWp: 0.5, sampleSize: 300, reason: "+0.4 synergy with Lee Sin" },
        { championId: 84, championName: "Akali", role: "MIDDLE", deltaWp: 0.4, sampleSize: 280, reason: "+0.6 comfort, −0.2 blind-pick risk" },
        { championId: 7, championName: "LeBlanc", role: "MIDDLE", deltaWp: 0.3, sampleSize: 190, reason: "+0.3 vs Jinx" },
        { championId: 3, championName: "Galio", role: "MIDDLE", deltaWp: 0.2, sampleSize: 160, reason: "+0.4 vs Jinx, −0.2 champion strength" },
        { championId: 1, championName: "Annie", role: "MIDDLE", deltaWp: 0.1, sampleSize: 140, reason: "+0.1 champion strength" },
      ],
      myPick: { championId: 238, championName: "Zed", role: "MIDDLE", deltaWp: 1.7, sampleSize: 330, reason: "+1.2 champion strength, +0.4 synergy with Lee Sin" },
      bans: [
        { championId: 25, championName: "Morgana", role: "UTILITY", deltaWp: 1.8, sampleSize: 900, reason: "+1.6 champion strength · picked 18%" },
        { championId: 122, championName: "Darius", role: "TOP", deltaWp: 1.4, sampleSize: 750, reason: "+1.2 champion strength · picked 12%" },
      ],
      loadout: {
        championId: 238, championName: "Zed", role: "MIDDLE", sampleSize: 183,
        picks: [
          { kind: "runes", label: "Electrocute (Sudden Impact, Grisly Mementos, Treasure Hunter) + Precision: Triumph, Last Stand · Adaptive force, Adaptive force, Health", option: "8100:8112,8143,8140,8135|8000:9111,8299|5008,5008,5011", wpa: 1.2, winRate: 0.54, games: 61, share: 0 },
          { kind: "spells", label: "Flash + Ignite", option: "4+14", wpa: 0.8, winRate: 0.53, games: 120, share: 0 },
          { kind: "start", label: "Long Sword + Health Potion ×2", option: "1036+2003x2", wpa: 0.1, winRate: 0.51, games: 140, share: 0 },
          { kind: "skill_max", label: "Q > E > W", option: "QEW", wpa: 0.4, winRate: 0.52, games: 150, share: 0 },
          { kind: "core_path", label: "Youmuu's Ghostblade → Opportunity → Serylda's Grudge", option: "3142>6701>6694", wpa: 1.5, winRate: 0.56, games: 35, share: 0 },
          { kind: "boots", label: "Ionian Boots of Lucidity", option: "3158", wpa: 0.3, winRate: 0.52, games: 90, share: 0 },
        ],
        runeOptions: [
          { kind: "runes", label: "Electrocute + Precision", option: "8100:8112,8143,8140,8135|8000:9111,8299|5008,5008,5011", wpa: 1.2, winRate: 0.54, games: 61, share: 0.62 },
          { kind: "runes", label: "Conqueror + Domination", option: "8000:8010,9111,9104,8299|8100:8143,8135|5008,5008,5011", wpa: 0.6, winRate: 0.53, games: 44, share: 0.27 },
          { kind: "runes", label: "First Strike + Domination", option: "8300:8369,8304,8345,8347|8100:8143,8135|5008,5008,5011", wpa: -0.4, winRate: 0.5, games: 25, share: 0.08 },
        ],
        spellOptions: [
          { kind: "spells", label: "Flash + Ignite", option: "4+14", wpa: 0.8, winRate: 0.53, games: 120, share: 0.81 },
          { kind: "spells", label: "Flash + Teleport", option: "4+12", wpa: -0.3, winRate: 0.5, games: 26, share: 0.17 },
        ],
      },
    },
  },
  ingame: {
    ...base,
    phase: "InProgress",
    live: {
      gameMode: "CLASSIC",
      onRift: true,
      gameTime: 812.3,
      myGold: 1234.5,
      iAmDead: true,
      allies: [
        { championName: "Zed", isAlly: true, isMe: true, isDuo: false, riotId: "TestMe#EUW", position: "middle", level: 9, kills: 4, deaths: 3, assists: 2, cs: 98,
          items: [{ itemID: 1036, displayName: "Long Sword", slot: 0, count: 1 }, { itemID: 3142, displayName: "Youmuu's Ghostblade", slot: 1, count: 1 }] },
        { championName: "Lee Sin", isAlly: true, isMe: false, isDuo: true, riotId: "TestDuo#EUW", position: "jungle", level: 8, kills: 2, deaths: 1, assists: 6, cs: 70, items: [] },
        { championName: "Morgana", isAlly: true, isMe: false, isDuo: false, riotId: "StrangerA#EUW", position: "top", level: 8, kills: 0, deaths: 0, assists: 1, cs: 80, items: [] },
      ],
      enemies: [
        { championName: "Jinx", isAlly: false, isMe: false, isDuo: false, riotId: "StrangerWithALongName#EUW", position: "bottom", level: 9, kills: 5, deaths: 1, assists: 0, cs: 120,
          items: [{ itemID: 6672, displayName: "Kraken Slayer", slot: 0, count: 1 }] },
        { championName: "Ahri", isAlly: false, isMe: false, isDuo: false, riotId: "StrangerC#EUW", position: "middle", level: 9, kills: 1, deaths: 2, assists: 3, cs: 101, items: [] },
        { championName: "Thresh", isAlly: false, isMe: false, isDuo: false, riotId: "StrangerD#EUW", position: "utility", level: 7, kills: 0, deaths: 2, assists: 5, cs: 10, items: [] },
      ],
    },
    liveAdvice: {
      winProb: 0.57,
      trend: Array.from({ length: 70 }, (_, i): [number, number] => [1.5 + i * 0.17, 0.5 + 0.1 * Math.sin(i / 9) + i * 0.001]),
      nextItems: [
        { itemId: 6694, itemName: "Serylda's Grudge", slot: 2, wpa: 1.5, wpaSe: 0.6, sampleSize: 350, reason: "legendary #2 · usually bought ~21 min" },
        { itemId: 6692, itemName: "Eclipse", slot: 2, wpa: 0.9, wpaSe: 0.8, sampleSize: 210, reason: "legendary #2 · usually bought ~20 min" },
        { itemId: 3158, itemName: "Ionian Boots of Lucidity", slot: 0, wpa: 0.3, wpaSe: 0.4, sampleSize: 900, reason: "boots · usually bought ~10 min" },
      ],
      build: mockBuild(true),
      focus: ["Deaths are stacking. Breathe, reset, play the next wave safe.", "Dead: good moment to check the next item."],
    },
  },
};
export function mockPlan(): GamePlan {
  const p = (key: string, label: string, from: number, to: number, stance: string, tone: "good" | "even" | "bad", why: string) => ({ key, label, from, to, stance, tone, why });
  return {
    champion: "Zed", role: "MIDDLE", against: ["Ahri"],
    phases: [
      p("first", "First levels", 0, 4, "Play safe", "bad", "41% of kills go your way vs Ahri · −50 gold by 4 min"),
      p("six", "Around level 6", 4, 8, "Bully", "good", "59% of kills go your way vs Ahri · +110 gold by 8 min"),
      p("end", "End of lane", 8, 14, "All-in", "good", "57% of kills go your way vs Ahri · +60 gold by 14 min"),
      p("mid", "Mid game", 14, 25, "Force it", "good", "your team wins 55% in games under 25 min, 46% after 30"),
      p("late", "Late game", 25, 0, "Careful", "bad", "your team wins 46% in games over 30 min, 55% before 25"),
    ],
    objectives: [{ name: "Dragon", at: 5, backBy: 4 }, { name: "Voidgrubs", at: 8, backBy: 7 }, { name: "Rift Herald", at: 15, backBy: 14 }, { name: "Baron", at: 20, backBy: 19 }],
    firstBack: { itemIds: [1036, 1036, 1001], name: "2× Long Sword + Boots", gold: 1000 },
    spike: { itemId: 3142, itemName: "Youmuu's Ghostblade", minute: 11.6, enemyMinute: 12.8 },
  };
}
export async function mockLiveTips(): Promise<TipsResult> {
  await new Promise((r) => setTimeout(r, 400));
  const t = (phase: string, topic: string, text: string) => ({ phase, topic, text });
  return {
    key: "mocklive", champion: "Zed", role: "MIDDLE", mode: "champ_select", error: null,
    tips: [
      t("first", "Lane", "Last-hit with Q from max range and give up the first two caster minions if Ahri walks up with charm ready."),
      t("first", "Lane", "Let the third wave come to you, then crash the cannon wave before your first back."),
      t("six", "Lane", "Trade right after her charm misses: W behind her, E, then Q through both shadows."),
      t("six", "Spike", "With level 6 and Ignite she dies from about 60% health once charm is down. Hold W for her first dash."),
      t("end", "Macro", "Shove mid with W and E, then move to the side lane that is pushed up. Don't stay for a second wave."),
      t("mid", "Teamfight", "Flank Jinx from the side Thresh isn't on, and wait for Morgana's shield on Lee Sin before you go in."),
      t("late", "Teamfight", "Stay out of the front-to-back fight. Look for Jinx alone before the objective."),
      t("", "Build", "Serylda's Grudge second when two of them buy armor."),
    ],
  };
}
// Three minutes in, before the first back.
{
  const g = mockSnapshots.ingame;
  const plan = mockBuild(false);
  const early = (steps: BuildPath["steps"]): BuildPath["steps"] =>
    steps.map((s) => ({ ...s, status: s.kind === "start" ? "done" : s.kind === "back" ? "current" : "next" }));
  mockSnapshots.early = {
    ...g,
    live: { ...g.live!, gameTime: 201, myGold: 940, iAmDead: false },
    liveAdvice: { ...g.liveAdvice!, winProb: 0.51, focus: [], build: { ...plan, live: true, steps: early(plan.steps), branches: plan.branches.map((b) => ({ ...b, steps: early(b.steps) })) } },
  };
}
// A mage heading for Archangel's Staff 2nd: the Tear comes on the first back.
{
  const g = mockSnapshots.early;
  const step = (kind: BuildPath["steps"][number]["kind"], options: BuildPath["steps"][number]["options"], target = 0): BuildPath["steps"][number] =>
    ({ kind, status: kind === "start" ? "done" : kind === "back" ? "current" : "next", components: [], goldLeft: 0, target, options });
  const steps = [
    step("start", [bo(1056, "Doran's Ring", 500, 0.2, 61000, true, false, [2003, 2003])]),
    step("back", [bo(1082, "Dark Seal", 350, 0.1, 5200), bo(3070, "Tear of the Goddess", 400, 0.5, 9100), bo(3070, "Tear of the Goddess + Amplifying Tome", 800, 0.7, 3100, false, false, [1052]), bo(3802, "Lost Chapter", 1200, 0.1, 15000)], 3070),
    step("item1", [bo(6657, "Rod of Ages", 2600, 0.5, 48000), bo(3118, "Malignance", 2700, -0.6, 21000)]),
    step("boots", [bo(3020, "Sorcerer's Shoes", 1100, 1.0, 40000)]),
    step("item2", [bo(3003, "Archangel's Staff", 2900, 3.2, 14000), bo(4645, "Shadowflame", 3200, 1.6, 9000)]),
  ];
  const build: BuildPath = { ...mockBuild(true), championId: 13, steps, branches: [],
    early: { itemId: 3070, itemName: "Tear of the Goddess", gold: 400, forItem: 3003, forName: "Archangel's Staff", share: null },
    vsParts: [{ itemId: 1033, itemName: "Null-Magic Mantle", gold: 400, vs: vsAhri(0.43, 0.07, 103) }, { itemId: 2420, itemName: "Seeker's Armguard", gold: 1600, vs: vsAhri(0.31, 0.12, 74) }] };
  mockSnapshots.tear = { ...g, liveAdvice: { ...g.liveAdvice!, build } };
}
// Kai'Sa: one evolve done, one within reach.
{
  const g = mockSnapshots.ingame;
  const steps: BuildPath["steps"] = [
    { kind: "start", status: "done", components: [], goldLeft: 0, target: 0, options: [bo(1055, "Doran's Blade", 500, 0.3, 61000, true)] },
    { kind: "item1", status: "done", components: [], goldLeft: 0, target: 0, options: [bo(6672, "Kraken Slayer", 3100, 2.1, 210000, true)] },
    { kind: "boots", status: "done", components: [], goldLeft: 0, target: 0, options: [bo(3006, "Berserker's Greaves", 1100, 0.7, 90000, true)] },
    { kind: "item2", status: "done", components: [], goldLeft: 0, target: 0, options: [bo(3124, "Guinsoo's Rageblade", 3000, 2.3, 191000, true)] },
    { kind: "item3", status: "current", goldLeft: 2900, target: 3115,
      components: [{ itemId: 3101, gold: 1200, owned: false, evolves: ["E"] }, { itemId: 1026, gold: 850, owned: false }, { itemId: 3108, gold: 850, owned: false }],
      options: [{ ...bo(3115, "Nashor's Tooth", 2900, 0.5, 44000), evolves: ["W", "E"] }, { ...bo(3302, "Terminus", 3000, 1.7, 100000), evolves: ["E"] }] },
  ];
  mockSnapshots.kaisa = {
    ...g,
    liveAdvice: { ...g.liveAdvice!, focus: [], build: { ...mockBuild(true), championId: 145, role: "BOTTOM", steps, late: [{ ...bo(3157, "Zhonya's Hourglass", 3250, 0.4, 4700), evolves: ["W"] }],
      evolve: [{ ability: "Q", stat: "AD", have: 103, need: 100 }, { ability: "W", stat: "AP", have: 30, need: 100 }, { ability: "E", stat: "AS", have: 77, need: 100 }] } },
  };
}
// Another map: no draft advice, builds or win chance.
mockSnapshots.aram = {
  ...base,
  phase: "InProgress",
  live: { ...mockSnapshots.ingame.live!, gameMode: "ARAM", onRift: false, iAmDead: false },
  liveAdvice: { winProb: null, trend: [], nextItems: [], build: null, focus: [] },
};
mockSnapshots.aramselect = {
  ...base,
  phase: "ChampSelect",
  champSelect: { ...mockSnapshots.champselect.champSelect!, onRift: false, myRole: "", myBans: [], theirBans: [], currentAction: null, phase: "FINALIZATION" },
};
mockSnapshots.postgame = {
  ...base,
  phase: "EndOfGame",
  lastGame: {
    view: { ...mockSnapshots.ingame.live!, gameTime: 1734, iAmDead: false },
    advice: { ...mockSnapshots.ingame.liveAdvice!, winProb: 0.81, nextItems: [], focus: [] },
    win: true,
    matchId: null,
    endedAt: Date.now() - 60_000,
  },
};

// The same draft with my champion locked in.
{
  const d = mockSnapshots.champselect;
  const cs = d.champSelect!;
  mockSnapshots.locked = {
    ...d,
    champSelect: {
      ...cs,
      myLocked: true,
      currentAction: { kind: "pick", isMine: false, isAlly: false },
      myTeam: cs.myTeam.map((p) => (p.isMe ? { ...p, championId: 238, hoverChampionId: 0 } : p)),
    },
  };
  // My ban turn: nobody has picked yet, so there is no loadout, build or comp to show.
  mockSnapshots.ban = {
    ...d,
    champSelect: {
      ...cs,
      myRole: "middle",
      currentAction: { kind: "ban", isMine: true, isAlly: true },
      myTeam: cs.myTeam.map((p) => ({ ...p, championId: 0, hoverChampionId: 0 })),
      theirTeam: cs.theirTeam.map((p) => ({ ...p, championId: 0 })),
      myBans: [],
      theirBans: [],
    },
    draft: {
      ...d.draft!,
      myPick: null, loadout: null, build: null, difficulty: null, comp: null, lanes: [], curve: null, enemyRoles: [],
      bans: [...d.draft!.bans,
        { championId: 84, championName: "Akali", role: "MIDDLE", deltaWp: 1.2, sampleSize: 640, reason: "+0.9 against you in lane · picked 11%" },
        { championId: 121, championName: "Kha'Zix", role: "JUNGLE", deltaWp: 1.0, sampleSize: 580, reason: "+0.8 champion strength · picked 9%" },
        { championId: 145, championName: "Kai'Sa", role: "BOTTOM", deltaWp: 0.8, sampleSize: 910, reason: "+0.5 champion strength · picked 21%" },
        { championId: 517, championName: "Sylas", role: "MIDDLE", deltaWp: 0.7, sampleSize: 420, reason: "+0.6 against you in lane · picked 8%" }],
      duo: { ...d.draft!.duo!, championId: 0, locked: false },
    },
  };
  // Everyone locked, the last thirty seconds: the fullest version of the screen.
  const L = mockSnapshots.locked;
  const foes = [122, 121, 103, 222, 412];
  const ours = [25, 64, 238, 51, 99];
  const LANES = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];
  mockSnapshots.full = {
    ...L,
    champSelect: {
      ...L.champSelect!,
      phase: "FINALIZATION",
      currentAction: null,
      myTeam: L.champSelect!.myTeam.map((p, i) => ({ ...p, championId: ours[i], hoverChampionId: 0 })),
      theirTeam: L.champSelect!.theirTeam.map((p, i) => ({ ...p, championId: foes[i] })),
      myBans: [86, 145, 157, 84, 517],
      theirBans: [254, 134, 112, 7, 61],
    },
    draft: {
      ...L.draft!,
      build: mockBuild(false, true),
      loadout: {
        ...L.draft!.loadout!,
        runeOptions: L.draft!.loadout!.runeOptions.map((o, i) => (i === 1 ? { ...o, vs: vsAhri(0.39, 0.24, 1260) } : o)),
        spellOptions: L.draft!.loadout!.spellOptions.map((o, i) => (i === 1 ? { ...o, vs: vsAhri(0.28, 0.16, 905) } : o)),
      },
      difficulty: { level: "hard", pp: -2.4, because: [{ championId: 103, championName: "Ahri", lane: true, pp: -1.7 }, { championId: 412, championName: "Thresh", lane: false, pp: -0.5 }], unknown: 0 },
      enemyRoles: foes.map((championId, i) => ({ championId, role: LANES[i], prob: i === 2 ? 0.81 : 0.97 })),
      lanes: LANES.map((role, i) => ({
        role, ours: ours[i], theirs: foes[i],
        forecast: { gd15: [-420, 130, 260, -90, 40][i], xpd15: 0, csd15: 1.2, ahead15: [0.36, 0.53, 0.58, 0.48, 0.51][i], games: [37, 410, 890, 0, 65][i] },
        oursEcon: i === 1 ? [-2.4, 3.1] : [0.5, 0.2], theirsEcon: i === 0 ? [-0.6, 3.4] : [0.1, 0.4],
      })),
      comp: {
        ...L.draft!.comp!,
        edge: [{ kind: "champions", pp: 4.2 }, { kind: "lanes", pp: -2.3 }, { kind: "matchups", pp: -0.8 }, { kind: "synergy", pp: 1.1 }, { kind: "comp", pp: 0 }],
        needs: [],
        notes: [],
        ours: { ad: 3, ap: 2, mixed: 0, frontline: 0, ranged: 3, scalingPp: -0.4, openRoles: [],
          members: ours.map((championId, i) => ({ championId, role: LANES[i], dmgClass: [0, 4].includes(i) ? "AP" : "AD", frontline: false, ranged: [0, 3, 4].includes(i), scalingPp: 0 })) },
        theirs: { ad: 3, ap: 2, mixed: 0, frontline: 2, ranged: 3, scalingPp: 1.1, openRoles: [],
          members: foes.map((championId, i) => ({ championId, role: LANES[i], dmgClass: [2, 4].includes(i) ? "AP" : "AD", frontline: [0, 4].includes(i), ranged: i > 1, scalingPp: 0 })) },
      },
      duo: { ...L.draft!.duo!, locked: true, pairs: [], picks: [], loadout: L.draft!.loadout && { ...L.draft!.loadout, championId: 64, championName: "Lee Sin", role: "JUNGLE" } },
      scout: {
        mix: { ad: 3, ap: 2, tank: 0, utility: 0 },
        enemies: foes.map((championId, i) => ({ championId, championName: mockChampions[championId], role: LANES[i], firstItemMin: [11.8, 10.9, 12.6, 13.9, 16.2][i], firstItemGames: 900 - i * 90, damage: [2, 4].includes(i) ? "AP" : "AD" })),
      },
    },
  };
}

export const mockSettings: Settings = {
  hotkey: "Ctrl+Shift+L",
  alwaysOnTop: true,
  startWithWindows: true,
  importOnLock: true,
  monitor: null,
  bundlePath: String.raw`\\10.11.4.1\SmartLoLData\bundles\ `.trim(),
  profilePath: String.raw`\\10.11.4.1\SmartLoLData\profiles\ `.trim(),
  dismissedAlertPatch: null,
  draftWeights: {
    comfort: 1, strength: 1, matchup: 1, synergy: 1, comp: 1, poolOnly: false,
    curve: {
      penaltyPp: 7.5, learnGames: 12, mainPp: 5, mainGames: 400, pointsPerGame: 1000,
      masteryWeight: 0.75, offRole: 0.4, recentPp: 1, resultsWeight: 0.5, resultsK: 50,
    },
  },
  accounts: { me: ["TestMe#EUW@euw1"], duo: [] },
  pool: { MIDDLE: [238, 157] },
};

export const mockMonitors: MonitorInfo[] = [
  { name: String.raw`\\.\DISPLAY1`, width: 2560, height: 1440, x: 0, y: 0, primary: true, current: false },
  { name: String.raw`\\.\DISPLAY2`, width: 1920, height: 1080, x: 2560, y: 0, primary: false, current: true },
];

// ---- M4 review mock --------------------------------------------------------

const MOCK_ME: [number, string, string][] = [
  [238, "Zed", "MIDDLE"], [157, "Yasuo", "MIDDLE"], [238, "Zed", "MIDDLE"], [166, "Akshan", "MIDDLE"],
  [103, "Ahri", "MIDDLE"], [238, "Zed", "MIDDLE"], [222, "Jinx", "BOTTOM"], [157, "Yasuo", "MIDDLE"],
  [166, "Akshan", "MIDDLE"], [238, "Zed", "MIDDLE"], [103, "Ahri", "MIDDLE"], [64, "Lee Sin", "JUNGLE"],
];
const mockGames: ReviewGame[] = MOCK_ME.map(([cid, cname, crole], i) => {
  const win = i % 3 !== 1;
  const len = 26 + i * 3;
  const wp: [number, number][] = Array.from({ length: len }, (_, m) => {
    const t = m / (len - 1);
    const drift = win ? 0.45 * t : -0.4 * t;
    return [m + 1, Math.min(0.98, Math.max(0.02, 0.5 + drift + 0.08 * Math.sin(m / 3 + i)))];
  });
  return {
    matchId: `MOCK_${i}`,
    startTs: Date.now() - (i < 3 ? (i + 1) * 45 * 60_000 : (i + 1) * 3_600_000 * 5),
    queue: i % 4 === 3 ? 440 : 420,
    durationS: len * 60 + 20,
    win,
    pPre: 0.47 + i * 0.03,
    instant: i === 0,
    players: [
      { owner: "me", championId: cid, championName: cname, role: crole, kills: 3 + ((i * 5) % 9), deaths: 2 + (i % 5), assists: 4 + ((i * 3) % 7), cs: 150 + ((i * 37) % 90) },
      ...(i < 3 && cid !== 64 ? [{ owner: "duo", championId: 64, championName: "Lee Sin", role: "JUNGLE", kills: 3, deaths: 3, assists: 9, cs: 140 }] : []),
    ],
    blue: i % 2 === 0,
    wp,
    pEnd: wp[wp.length - 1][1],
    swings: [
      { minute: 8, delta: 9.5, killsUs: 2, killsThem: 0, objectives: [{ kind: "grubs", ours: true, count: 3 }] },
      { minute: 15, delta: -12.1, killsUs: 0, killsThem: 3, objectives: [{ kind: "dragons", ours: false, count: 1 }] },
      { minute: 21, delta: 8.2, killsUs: 1, killsThem: 0, objectives: [{ kind: "towers", ours: true, count: 2 }] },
      { minute: 24, delta: win ? 14.0 : -15.3, killsUs: win ? 4 : 0, killsThem: win ? 1 : 4, objectives: [{ kind: "barons", ours: win, count: 1 }] },
    ],
    turn: 15,
    items: [
      { owner: "me", slot: 0, itemId: 3158, itemName: "Ionian Boots of Lucidity", minute: 9.1, wpa: 0.3, games: 900, bestItemId: 3047, bestItemName: "Plated Steelcaps", bestWpa: 0.9, bestGames: 410 },
      { owner: "me", slot: 1, itemId: 3142, itemName: "Youmuu's Ghostblade", minute: 11.4, wpa: 1.2, games: 700, bestItemId: 3142, bestItemName: "Youmuu's Ghostblade", bestWpa: 1.2, bestGames: 700 },
      { owner: "me", slot: 2, itemId: 6694, itemName: "Serylda's Grudge", minute: 20.3, wpa: null, games: 30, bestItemId: 6692, bestItemName: "Eclipse", bestWpa: 2.1, bestGames: 250 },
      { owner: "duo", slot: 1, itemId: 6692, itemName: "Eclipse", minute: 12.8, wpa: -0.4, games: 380, bestItemId: 3071, bestItemName: "Black Cleaver", bestWpa: 1.5, bestGames: 520 },
    ],
  };
});

const listItem = ({ matchId, startTs, queue, durationS, win, pPre, players, instant }: ReviewGame): ReviewListItem =>
  ({ matchId, startTs, queue, durationS, win, pPre, players, instant });

export const mockReview = {
  info: { available: true, builtTs: Math.floor(Date.now() / 1000) - 600, bundle: "16.23.sqlite", reviewDays: 45, games: mockGames.length, error: null } as ReviewInfo,
  list: mockGames.map(listItem),
  game: (id: string): ReviewGame | null => mockGames.find((g) => g.matchId === id) ?? null,
};

// M5 scout for the champ-select mock (enemy picks revealed).
mockSnapshots.champselect.draft!.scout = {
  enemies: [
    { championId: 222, championName: "Jinx", role: "BOTTOM", firstItemMin: 12.6, firstItemGames: 4100, damage: "AD" },
  ],
  mix: { ad: 1, ap: 0, tank: 0, utility: 0 },
};

// Deterministic pseudo-random trend so the mock looks stable between reloads.
const wobble = (seed: number, n: number, bias: number) =>
  Array.from({ length: n }, (_, i) => Math.round((bias + Math.sin(seed * 7.1 + i * 1.7) * 0.9) * 100) / 100);

export const mockRank: OwnerRank[] = [
  { owner: "me", riotId: "TestMe#EUW", solo: { queue: "solo", tier: "EMERALD", division: "II", lp: 24, wins: 85, losses: 86 } },
  { owner: "duo", riotId: "TestDuo#EUW", solo: { queue: "solo", tier: "PLATINUM", division: "I", lp: 50, wins: 40, losses: 36 } },
];

export function mockComfortRows(role: string): ComfortRow[] {
  const rows: [number, string, number, number, number][] = role === "MIDDLE"
    ? [[238, "Zed", 48, 210000, 9], [157, "Yasuo", 22, 90000, 6], [103, "Ahri", 12, 40000, 2], [166, "Akshan", 6, 15000, 3]]
    : [[64, "Lee Sin", 30, 120000, 4], [222, "Jinx", 8, 30000, 1]];
  return rows.map(([id, name, g, m, r]) => ({
    championId: id, championName: name, roleGames: g, allGames: g + 5, mastery: m, recentGames: r,
    experience: g, comfortPp: g / 10, resultsPp: 0,
  }));
}

export function mockForm(owner: "me" | "duo", limit: number): FormReport {
  const n = Math.min(limit, 24);
  const m = (key: string, label: string, unit: FormMetric["unit"], mine: number, typical: number, z: number, lower = false, seed = 1): FormMetric => ({
    key, label, unit, lowerIsBetter: lower, games: n, mine, typical, z,
    percentile: Math.round(100 / (1 + Math.exp(-1.7 * z))), trend: wobble(seed, n, z),
    trendTs: Array.from({ length: n }, (_, i) => Date.now() - (n - i) * 86_400_000),
  });
  const metrics = [
    m("cs10", "CS at 10", "", 71.4, 66.8, 0.45, false, 1),
    m("gd15", "Gold diff at 15", "g", -120, 40, -0.2, false, 2),
    m("xpd15", "XP diff at 15", "", 85, 30, 0.1, false, 3),
    m("csd15", "CS diff at 15", "", 3.1, 1.2, 0.18, false, 4),
    m("deaths14", "Deaths before 14", "", 1.9, 1.2, -0.62, true, 5),
    m("vision_pm", "Vision per minute", "", 0.71, 0.86, -0.38, false, 6),
    m("kp", "Kill participation", "%", 0.56, 0.52, 0.22, false, 7),
    m("dmg_pm", "Damage per minute", "", 812, 742, 0.3, false, 8),
    m("item1_min", "First item", "min", 10.9, 11.4, 0.25, true, 9),
  ];
  return {
    owner, games: n, wins: Math.round(n * 0.54), metrics, focus: ["deaths14", "vision_pm", "gd15"], strengths: ["cs10", "dmg_pm", "item1_min"], note: null,
    champions: [
      { championId: 238, championName: "Zed", role: "MIDDLE", games: 9, wins: 6, z: { cs10: 0.8, deaths14: -0.9, vision_pm: -0.5 }, overall: 0.31 },
      { championId: 157, championName: "Yasuo", role: "MIDDLE", games: 6, wins: 2, z: { cs10: 0.1, deaths14: -1.1, gd15: -0.6 }, overall: -0.42 },
      { championId: 64, championName: "Lee Sin", role: "JUNGLE", games: 5, wins: 3, z: { cs10: -0.2, vision_pm: 0.4 }, overall: 0.05 },
    ],
  };
}

export function mockDuo(days: number): DuoReport {
  const now = Date.now();
  const scale = days === 0 || days >= 365 ? 1 : days >= 90 ? 0.6 : 0.25;
  const n = (x: number) => Math.max(1, Math.round(x * scale));
  const pair = (c1: number, n1: string, r1: string, c2: number, n2: string, r2: string, g: number, w: number,
    score: number, syn: number | null, tag: DuoPair["tag"] = null): DuoPair => ({
    meChampionId: c1, meChampionName: n1, meRole: r1, duoChampionId: c2, duoChampionName: n2, duoRole: r2,
    games: n(g), wins: Math.min(n(g), n(w)), scorePp: score, synergyPp: syn, lastTs: now - g * 3.6e6, tag,
  });
  const together = { games: n(142), wins: n(79) };
  return {
    days: days || null,
    together,
    meSolo: { games: n(316), wins: n(158) },
    duoSolo: { games: n(295), wins: n(141) },
    opposed: 0,
    liftPp: 5.6,
    roles: [
      { meRole: "MIDDLE", duoRole: "JUNGLE", games: n(88), wins: n(52), scorePp: 2.9 },
      { meRole: "TOP", duoRole: "JUNGLE", games: n(31), wins: n(16), scorePp: -1.2 },
      { meRole: "MIDDLE", duoRole: "UTILITY", games: n(15), wins: n(7), scorePp: -2.1 },
      { meRole: "BOTTOM", duoRole: "UTILITY", games: n(8), wins: n(4), scorePp: -0.9 },
    ],
    pairs: [
      pair(910, "Hwei", "MIDDLE", 64, "Lee Sin", "JUNGLE", 24, 16, 5.1, 0.8, "best"),
      pair(8, "Vladimir", "MIDDLE", 64, "Lee Sin", "JUNGLE", 17, 10, 1.6, 0.3),
      pair(910, "Hwei", "MIDDLE", 59, "Jarvan IV", "JUNGLE", 12, 7, 0.9, 1.4),
      pair(41, "Gangplank", "TOP", 64, "Lee Sin", "JUNGLE", 11, 5, -2.4, -0.2),
      pair(8, "Vladimir", "MIDDLE", 254, "Vi", "JUNGLE", 9, 3, -6.3, 0.1, "weakest"),
      pair(99, "Lux", "MIDDLE", 412, "Thresh", "UTILITY", 7, 3, -1.9, null),
      pair(41, "Gangplank", "TOP", 59, "Jarvan IV", "JUNGLE", 5, 3, 0.6, 0.5),
    ],
    queues: [
      { queue: 420, games: n(118), wins: n(66) },
      { queue: 400, games: n(19), wins: n(10) },
      { queue: 700, games: n(5), wins: n(3) },
    ],
    recent: Array.from({ length: 20 }, (_, i) => Math.sin(i * 2.3) > -0.25),
    firstTs: now - 400 * 864e5,
    lastTs: now - 2 * 864e5,
    note: null,
  };
}

const MOCK_NAMES: Record<number, string> = {
  910: "Hwei", 8: "Vladimir", 103: "Ahri", 134: "Syndra", 61: "Orianna", 157: "Yasuo", 238: "Zed", 7: "LeBlanc",
  112: "Viktor", 245: "Ekko",
};

/** Browser-preview matchup: Hwei mid into the chosen (or most-faced) opponent. */
export function mockMatchup(t: MatchupTarget): MatchupReport {
  const now = Date.now();
  const day = 864e5;
  const me = t.me || 910;
  const enemy = t.enemy || 134;
  const name = (id: number) => MOCK_NAMES[id] ?? `Champion ${id}`;
  const rec = (games: number, wins: number, gd15: number | null, k = 0.4, d = 0.5): MyRecord => ({
    games, wins, gd15, laneKills: gd15 === null ? null : k, laneDeaths: gd15 === null ? null : d,
    timelineGames: gd15 === null ? 0 : Math.max(1, games - 1),
  });
  const tilt = (enemy % 7) - 3; // a different shape per opponent
  const curve = [2, 4, 6, 8, 10, 12, 14, 16, 18, 20].map((m, i) => ({
    minute: m, gd: Math.round(tilt * 25 * i - 40 + (i > 5 ? 60 * (i - 5) : 0)), games: 48,
  }));
  const curveUsual = curve.map((p, i) => ({ ...p, gd: Math.round(15 * i), games: 2100 }));
  const fight: Fight = {
    games: 48, killFirst: 0.31, deathFirst: 0.37, soloKills: 0.22, soloDeaths: 0.34, firstBlood: 0.09,
    firstBloodDied: 0.13,
  };
  const fightUsual: Fight = {
    games: 2100, killFirst: 0.34, deathFirst: 0.3, soloKills: 0.27, soloDeaths: 0.25, firstBlood: 0.1,
    firstBloodDied: 0.1,
  };
  const faced = [
    [134, 9, 4, -180], [103, 7, 5, 120], [61, 6, 3, 40], [157, 5, 3, 260], [238, 4, 1, -420], [7, 3, 2, null],
    [112, 2, 2, 310],
  ].map(([id, g, w, gd], i) => ({
    enemyId: id as number, enemyName: name(id as number), record: rec(g as number, w as number, gd as number | null),
    lastTs: now - (i * 6 + 2) * day,
  }));
  const pool = [910, 8, 103, 134, 61, 157, 238, 7, 112, 245];
  const counts = (ids: Record<number, number>) =>
    pool.map((id) => ({ id, name: name(id), games: ids[id] ?? 0 })).sort((a, b) => b.games - a.games || a.name.localeCompare(b.name));
  return {
    role: t.role || "MIDDLE", me, meName: name(me), enemy, enemyName: name(enemy),
    winChance: 0.47, counterPp: -1.8,
    forecast: { gd15: -140, xpd15: -95, csd15: -3.2, ahead15: 0.43, games: 48 },
    curve, curveUsual, fight, fightUsual, laneEndMin: 14,
    record: rec(9, 4, -180, 0.38, 0.63), recordWith: rec(7, 3, -210, 0.33, 0.67),
    recent: [true, false, false, true, true, false].map((win, i) => ({
      matchId: `EUW1_70${i}`, startTs: now - (i * 9 + 2) * day, championId: i === 3 ? 8 : me,
      championName: name(i === 3 ? 8 : me), win, gd15: i === 4 ? null : [-320, -610, 150, 40, 0, -90][i],
      laneKills: i === 4 ? null : [0, 0, 1, 1, 0, 0][i], laneDeaths: i === 4 ? null : [1, 2, 0, 0, 0, 1][i],
    })),
    faced, myChampions: counts({ 910: 31, 8: 12, 103: 4 }),
    enemyChampions: counts(Object.fromEntries(faced.map((f) => [f.enemyId, f.record.games]))),
    note: null,
  };
}

// Icon keys built from the names (Data Dragon keys are the name without spaces/punctuation,
// close enough for previewing).
export function mockIcons(): IconMap {
  const byId: Record<string, string> = {};
  const byName: Record<string, string> = {};
  for (const [id, name] of Object.entries(mockChampions)) {
    const key = ({ "Kai'Sa": "Kaisa", LeBlanc: "Leblanc", "Kha'Zix": "Khazix" } as Record<string, string>)[name] ?? name.replace(/[^A-Za-z]/g, "");
    byId[id] = key;
    byName[name.toLowerCase()] = key;
  }
  const S = "perk-images/Styles/";
  const runes: Record<string, string> = {
    8100: `${S}7200_Domination.png`, 8000: `${S}7201_Precision.png`,
    8112: `${S}Domination/Electrocute/Electrocute.png`,
    8128: `${S}Domination/DarkHarvest/DarkHarvest.png`,
    9923: `${S}Domination/HailOfBlades/HailOfBlades.png`,
    8126: `${S}Domination/CheapShot/CheapShot.png`,
    8139: `${S}Domination/TasteOfBlood/GreenTerror_TasteOfBlood.png`,
    8143: `${S}Domination/SuddenImpact/SuddenImpact.png`,
    8137: `${S}Domination/SixthSense/SixthSense.png`,
    8140: `${S}Domination/GrislyMementos/GrislyMementos.png`,
    8141: `${S}Domination/DeepWard/DeepWard.png`,
    8135: `${S}Domination/TreasureHunter/TreasureHunter.png`,
    8105: `${S}Domination/RelentlessHunter/RelentlessHunter.png`,
    8106: `${S}Domination/UltimateHunter/UltimateHunter.png`,
    8005: `${S}Precision/PressTheAttack/PressTheAttack.png`,
    8008: `${S}Precision/LethalTempo/LethalTempoTemp.png`,
    8021: `${S}Precision/FleetFootwork/FleetFootwork.png`,
    8010: `${S}Precision/Conqueror/Conqueror.png`,
    9101: `${S}Precision/AbsorbLife/AbsorbLife.png`,
    9111: `${S}Precision/Triumph.png`,
    8009: `${S}Precision/PresenceOfMind/PresenceOfMind.png`,
    9104: `${S}Precision/LegendAlacrity/LegendAlacrity.png`,
    9105: `${S}Precision/LegendHaste/LegendHaste.png`,
    9103: `${S}Precision/LegendBloodline/LegendBloodline.png`,
    8014: `${S}Precision/CoupDeGrace/CoupDeGrace.png`,
    8017: `${S}Precision/CutDown/CutDown.png`,
    8299: `${S}Sorcery/LastStand/LastStand.png`,
  };

  const runeTrees = [
    { id: 8100, slots: [[8112,8128,9923],[8126,8139,8143],[8137,8140,8141],[8135,8105,8106]] },
    { id: 8000, slots: [[8005,8008,8021,8010],[9101,9111,8009],[9104,9105,9103],[8014,8017,8299]] },
  ];
  return { version: "16.23.1", byId, byName, runes, runeTrees };
}

// The game was patched, the statistics are not there yet.
mockSnapshots.oldpatch = {
  ...mockSnapshots.full,
  bundle: { source: "mock (browser preview)", patch: "16.24", isMock: false, games: 1586552, builtTs: 1798371576, hasProfile: true },
  gamePatch: "17.1",
};
mockSnapshots.oldpatchidle = { ...mockSnapshots.oldpatch, champSelect: null, draft: null, phase: "Lobby" };
