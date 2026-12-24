// The time, updated twice a minute, for "5 min ago" texts that must keep counting while nothing else changes.
class Clock {
  now = $state(Date.now());
}
export const clock = new Clock();
setInterval(() => (clock.now = Date.now()), 30_000);

/** Calendar days since `ms`: a game from last night is "yesterday", even eight hours later. */
export function daysAgo(ms: number): number {
  const day = (t: number) => new Date(t).setHours(0, 0, 0, 0);
  return Math.round((day(clock.now) - day(ms)) / 864e5);
}
