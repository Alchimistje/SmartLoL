<script lang="ts">
  // Text for skimming: champion names (ours blue, theirs red), numbers and draft key terms stand out;
  // the rest is dimmed. Only re-styles the text, never changes it.
  let { text, ours = [], theirs = [] }: { text: string; ours?: string[]; theirs?: string[] } = $props();

  const TERMS = [
    "frontline", "front line", "tank", "tanky", "engage", "hard engage", "disengage", "peel", "poke", "burst",
    "pick", "catch", "split push", "splitpush", "teamfight", "teamfights", "fights", "scales", "scaling",
    "late", "early", "dragon", "dragons", "baron", "herald", "plates", "towers", "vision", "objectives",
    "AP damage", "AD damage", "AP", "AD", "true damage", "magic damage", "healing", "shields", "anti-heal",
    "level 6", "level 3", "first item", "two items", "power spike", "all-in", "roam", "dive", "kite",
  ];
  const esc = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

  type Part = { t: string; k: "" | "ally" | "enemy" | "num" | "key" };
  const parts = $derived.by<Part[]>(() => {
    const names = [...ours, ...theirs].filter((n) => n.length > 1).sort((a, b) => b.length - a.length);
    const alts = [
      ...(names.length ? [`(?<name>${names.map(esc).join("|")})`] : []),
      // +3.4, -1.1, 58%, 2.8k, 420 g, pp values
      String.raw`(?<num>[+\-−]?\d+(?:[.,]\d+)?\s?(?:%|pp|k|g\b)?)`,
      `(?<key>\\b(?:${[...TERMS].sort((a, b) => b.length - a.length).map(esc).join("|")})\\b)`,
    ];
    const re = new RegExp(alts.join("|"), "gi");
    const out: Part[] = [];
    let last = 0;
    for (const m of text.matchAll(re)) {
      const i = m.index ?? 0;
      if (i > last) out.push({ t: text.slice(last, i), k: "" });
      const g = m.groups ?? {};
      let k: Part["k"] = "key";
      if (g.name) k = ours.some((n) => n.toLowerCase() === g.name.toLowerCase()) ? "ally" : "enemy";
      else if (g.num) k = "num";
      out.push({ t: m[0], k });
      last = i + m[0].length;
    }
    if (last < text.length) out.push({ t: text.slice(last), k: "" });
    return out;
  });
</script>

<span class="hl">{#each parts as p, i (i)}{#if p.k}<b class={p.k}>{p.t}</b>{:else}{p.t}{/if}{/each}</span>

<style>
  .hl {
    color: color-mix(in srgb, var(--text) 72%, transparent);
  }
  b {
    font-weight: 650;
    color: var(--text);
  }
  b.ally {
    color: var(--ally);
  }
  b.enemy {
    color: var(--enemy);
  }
  b.num {
    font-variant-numeric: tabular-nums;
  }
</style>
