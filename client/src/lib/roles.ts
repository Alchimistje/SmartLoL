// Lane names and normalising (LCU "utility"/"bottom", Riot "UTILITY", short "sup"/"bot"...).
export type Lane = "TOP" | "JUNGLE" | "MIDDLE" | "BOTTOM" | "UTILITY";

const ALIAS: Record<string, Lane> = {
  top: "TOP",
  jungle: "JUNGLE",
  jgl: "JUNGLE",
  jg: "JUNGLE",
  middle: "MIDDLE",
  mid: "MIDDLE",
  bottom: "BOTTOM",
  bot: "BOTTOM",
  adc: "BOTTOM",
  utility: "UTILITY",
  support: "UTILITY",
  sup: "UTILITY",
};

export const LANE_NAME: Record<Lane, string> = {
  TOP: "Top",
  JUNGLE: "Jungle",
  MIDDLE: "Mid",
  BOTTOM: "Bot",
  UTILITY: "Support",
};

export function lane(r: string | null | undefined): Lane | null {
  return r ? (ALIAS[r.toLowerCase()] ?? null) : null;
}

export function laneName(r: string | null | undefined): string {
  const l = lane(r);
  return l ? LANE_NAME[l] : (r ?? "");
}

export const LANES: Lane[] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];

/** Put a list in lane order: top, jungle, mid, bot, support. Entries without a known lane fill the
 *  places left over, in the order they came. */
export function byLane<T>(list: T[], roleOf: (x: T) => string | null | undefined): T[] {
  const n = Math.max(LANES.length, list.length);
  const out: (T | undefined)[] = Array(n).fill(undefined);
  const rest: T[] = [];
  for (const x of list) {
    const l = lane(roleOf(x));
    const i = l ? LANES.indexOf(l) : -1;
    if (i >= 0 && out[i] === undefined) out[i] = x;
    else rest.push(x);
  }
  for (let i = 0; i < n && rest.length; i++) if (out[i] === undefined) out[i] = rest.shift();
  return out.filter((x): x is T => x !== undefined);
}
