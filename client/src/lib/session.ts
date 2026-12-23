import type { ReviewListItem } from "./types";

/** Games belong to one session when the break between them is shorter than this. */
const BREAK_MS = 60 * 60_000;
const STOP_AFTER = 3;

export interface SessionAdvice {
  /** Last game: closing the note holds until the next one. */
  id: string;
  title: string;
  text: string;
  /** Results this session, oldest first. */
  games: boolean[];
  wins: number;
}

/** What to suggest after the games just played (`list` newest first); null = nothing. */
export function sessionAdvice(list: ReviewListItem[], now: number): SessionAdvice | null {
  const played: ReviewListItem[] = [];
  let next = now;
  for (const g of [...list].sort((a, b) => b.startTs - a.startTs)) {
    if (!g.players.some((p) => p.owner === "me")) continue;
    if (next - (g.startTs + g.durationS * 1000) > BREAK_MS) break;
    played.unshift(g);
    next = g.startTs;
  }
  const n = played.length;
  if (!n) return null;
  const games = played.map((g) => g.win);
  const base = { id: played[n - 1].matchId, games, wins: games.filter(Boolean).length };
  if (n >= STOP_AFTER)
    return { ...base, title: `${n} games this session`, text: "A good place to stop. Review them tomorrow with a fresh head." };
  if (n >= 2 && !games[n - 1] && !games[n - 2])
    return { ...base, title: "Two losses in a row", text: "Take ten minutes away from the screen before the next one." };
  return null;
}
