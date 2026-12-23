// The focus point I carry over several games (metric key + when I chose it). Local to this PC.
const KEY = "focus.goal";

function read(): { key: string; since: number } {
  try {
    const g = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (g && typeof g.key === "string" && typeof g.since === "number") return g;
  } catch {
    /* unreadable: start without one */
  }
  return { key: "", since: 0 };
}

export const goal = $state(read());

export function setGoal(key: string) {
  goal.key = key;
  goal.since = Date.now();
  try {
    localStorage.setItem(KEY, JSON.stringify({ key, since: goal.since }));
  } catch {
    /* storage unavailable: holds until the app closes */
  }
}
