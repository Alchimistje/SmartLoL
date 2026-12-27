/** "16.24" or Riot's public "26.24" (the same patch) as a number that sorts. */
function order(patch: string): number | null {
  const m = /^(\d+)\.(\d+)/.exec(patch);
  if (!m) return null;
  const major = Number(m[1]);
  return (major > 25 ? major - 10 : major) * 100 + Number(m[2]);
}

/** Whether the statistics are from an earlier patch than the installed game. */
export function isOlder(stats: string, game: string | null | undefined): boolean {
  const a = order(stats);
  const b = game ? order(game) : null;
  return a !== null && b !== null && a < b;
}
