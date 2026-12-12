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
