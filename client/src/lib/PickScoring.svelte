<script lang="ts">
  import { onMount } from "svelte";
  import type { ComfortCurve, ComfortRow, Settings } from "./types";
  import { changeSettings, comfortPp, comfortPreview, getSettings } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import DraftWeightsControl from "./DraftWeights.svelte";

  // Live tuning of the comfort curve: every change is saved (debounced) and the draft
  // suggestions recompute; the preview shows what it does to my own champions.
  const DEFAULT: ComfortCurve = {
    penaltyPp: 7.5, learnGames: 12, mainPp: 5, mainGames: 400, pointsPerGame: 1000,
    masteryWeight: 0.75, offRole: 0.4, recentPp: 1, resultsWeight: 0.5, resultsK: 50,
  };
  type Key = keyof ComfortCurve;
  const SLIDERS: { key: Key; label: string; min: number; max: number; step: number; unit: string; tip: string }[] = [
    { key: "penaltyPp", label: "Never played", min: 0, max: 15, step: 0.5, unit: "pp", tip: "Win-% cost of a champion you've never played" },
    { key: "learnGames", label: "Learning games", min: 3, max: 40, step: 1, unit: "games", tip: "Games until two-thirds of that cost is gone" },
    { key: "mainPp", label: "Main bonus", min: 0, max: 10, step: 0.5, unit: "pp", tip: "Bonus at full experience; it climbs slowly (log-shaped)" },
    { key: "mainGames", label: "Full main at", min: 100, max: 1000, step: 50, unit: "games", tip: "Experience where the main bonus tops out" },
    { key: "pointsPerGame", label: "Mastery per game", min: 400, max: 3000, step: 100, unit: "pts", tip: "Mastery points that count as one game" },
    { key: "masteryWeight", label: "Mastery counts", min: 0, max: 1.5, step: 0.05, unit: "×", tip: "Mastery includes normals, ARAM and all roles" },
    { key: "offRole", label: "Other roles count", min: 0, max: 1, step: 0.05, unit: "×", tip: "Games on the champion in other roles" },
    { key: "recentPp", label: "Recent play", min: 0, max: 3, step: 0.25, unit: "pp", tip: "Bonus for champions played in the last 30 days (full at ~10 games)" },
    { key: "resultsWeight", label: "Your results", min: 0, max: 1.5, step: 0.05, unit: "×", tip: "Weight of your win rate on the champion vs your average" },
    { key: "resultsK", label: "Trust results after", min: 10, max: 200, step: 10, unit: "games", tip: "Pseudo-games pulling your results to your average" },
  ];
  const ROLES = [["TOP", "Top"], ["JUNGLE", "Jungle"], ["MIDDLE", "Mid"], ["BOTTOM", "Bot"], ["UTILITY", "Support"]];

  let settings = $state<Settings | null>(null);
  let role = $state("MIDDLE");
  let rows = $state<ComfortRow[]>([]);
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;
  let error = $state("");

  onMount(async () => {
    settings = await getSettings();
    settings.draftWeights.curve ??= { ...DEFAULT };
  });

  const curve = $derived(settings?.draftWeights.curve ?? DEFAULT);
  const changed = $derived((Object.keys(DEFAULT) as Key[]).some((k) => curve[k] !== DEFAULT[k]));

  // Preview follows the curve and role immediately (not saved yet).
  $effect(() => {
    const c = $state.snapshot(curve);
    const r = role;
    const my = ++seq;
    comfortPreview(c, r).then((x) => {
      if (my === seq) rows = x;
    }).catch(() => {});
  });

  function save() {
    clearTimeout(saveTimer);
    // What's on screen stays the source: the saved copy could be older than a slider still moving.
    saveTimer = setTimeout(() => {
      if (!settings) return;
      const curve = $state.snapshot(settings.draftWeights.curve);
      changeSettings((cur) => (cur.draftWeights = { ...cur.draftWeights, curve }))
        .then(() => (error = ""), (e) => (error = String(e)));
    }, 250);
  }
  function set(k: Key, v: number) {
    if (!settings) return;
    settings.draftWeights.curve = { ...curve, [k]: v };
    save();
  }
  function reset() {
    if (!settings) return;
    settings.draftWeights.curve = { ...DEFAULT };
    save();
  }

  // Curve plot: experience 0..max(mainGames, 400) games, comfort in pp.
  const PW = 360;
  const PH = 120;
  const xMax = $derived(Math.max(400, curve.mainGames));
  const yMin = $derived(-Math.max(curve.penaltyPp, 1));
  const yMax = $derived(Math.max(curve.mainPp + curve.recentPp, 1));
  const px = (x: number) => (Math.min(x, xMax) / xMax) * PW;
  const py = (y: number) => PH - ((y - yMin) / (yMax - yMin)) * PH;
  const path = $derived.by(() => {
    const pts: string[] = [];
    for (let i = 0; i <= 120; i++) {
      const x = (xMax * i * i) / (120 * 120); // denser near 0, where the curve bends
      pts.push(`${i ? "L" : "M"}${px(x).toFixed(1)},${py(comfortPp(curve, x)).toFixed(1)}`);
    }
    return pts.join(" ");
  });
  const fmtNum = (v: number, unit: string) =>
    unit === "×" ? `${v.toFixed(2)}×` : unit === "pp" ? `${v.toFixed(1)}` : `${Math.round(v)}`;
  const sgn = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;
  const k = (m: number) => (m >= 1000 ? `${Math.round(m / 1000)}k` : `${m}`);
</script>

<Panel title="Pick scoring">
  <p class="n intro">How much each part counts when picks are ranked. Changes apply to the draft right away.</p>
  <DraftWeightsControl inline />
</Panel>

<Panel title="Comfort curve">
  {#snippet aside()}
    {#if changed}<button class="link" onclick={reset}>Reset</button>{/if}
  {/snippet}
  {#if settings}
    <div class="tune">
      <div class="sliders">
        {#each SLIDERS as s (s.key)}
          <label class="sl" title={s.tip}>
            <span class="lbl">{s.label}</span>
            <input type="range" min={s.min} max={s.max} step={s.step} value={curve[s.key]}
              oninput={(e) => set(s.key, Number(e.currentTarget.value))} />
            <span class="v num">{fmtNum(curve[s.key], s.unit)}<span class="u">{s.unit === "×" ? "" : s.unit}</span></span>
          </label>
        {/each}
      </div>

      <figure class="plot">
        <svg viewBox="-34 -8 {PW + 44} {PH + 30}" role="img" aria-label="Comfort by experience">
          <line x1="0" x2={PW} y1={py(0)} y2={py(0)} class="zero" />
          {#each [yMin, yMax] as t (t)}
            <text x="-6" y={py(t) + 4} class="ax" text-anchor="end">{sgn(t)}</text>
          {/each}
          <text x="-6" y={py(0) + 4} class="ax" text-anchor="end">0</text>
          {#each [0, xMax / 4, xMax / 2, xMax] as t (t)}
            <text x={px(t)} y={PH + 16} class="ax" text-anchor="middle">{Math.round(t)}</text>
          {/each}
          <path d={path} class="curve" />
          {#each rows.slice(0, 8) as r (r.championId)}
            <circle cx={px(r.experience)} cy={py(r.comfortPp)} r="3.5" class="dot"><title>{r.championName}: {sgn(r.comfortPp)} pp</title></circle>
          {/each}
        </svg>
        <figcaption class="n">comfort (pp) by experience (games); dots are your top champions</figcaption>
      </figure>
    </div>

    <div class="prev-h">
      <span>Your champions as</span>
      <select bind:value={role}>
        {#each ROLES as [v, l] (v)}<option value={v}>{l}</option>{/each}
      </select>
    </div>
    <table class="prev">
      <thead>
        <tr><th></th><th>Champion</th><th class="r">Role</th><th class="r">All</th><th class="r">Mastery</th><th class="r">Exp.</th><th class="r">Comfort</th><th class="r">Results</th></tr>
      </thead>
      <tbody>
        {#each rows.slice(0, 14) as r (r.championId)}
          <tr>
            <td><ChampIcon id={r.championId} size={22} /></td>
            <td>{r.championName}{#if r.recentGames}<span class="n"> · {r.recentGames} recent</span>{/if}</td>
            <td class="r num">{r.roleGames}</td>
            <td class="r num">{r.allGames}</td>
            <td class="r num">{k(r.mastery)}</td>
            <td class="r num">{Math.round(r.experience)}</td>
            <td class="r"><span class="val" class:neg={r.comfortPp < 0}>{sgn(r.comfortPp)}</span></td>
            <td class="r"><span class="val" class:neg={r.resultsPp < 0}>{r.resultsPp ? sgn(r.resultsPp) : "–"}</span></td>
          </tr>
        {/each}
        <tr class="never">
          <td></td><td>Never played</td><td class="r num">0</td><td class="r num">0</td><td class="r num">0</td><td class="r num">0</td>
          <td class="r"><span class="val neg">{sgn(comfortPp(curve, 0))}</span></td><td class="r">–</td>
        </tr>
      </tbody>
    </table>
    {#if error}<p class="err">{error}</p>{/if}
    {#if !rows.length}<p class="muted">No profile loaded: comfort needs your profile from the plant.</p>{/if}
  {/if}
</Panel>

<style>
  .intro {
    margin-bottom: var(--s3);
  }
  .tune {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 280px), 1fr));
    gap: var(--s5);
    align-items: start;
  }
  .sliders {
    display: grid;
    gap: 6px;
  }
  .sl {
    display: grid;
    grid-template-columns: 128px 1fr 64px;
    align-items: center;
    gap: var(--s2);
    font-size: var(--fs-sm);
  }
  .lbl {
    color: var(--muted);
  }
  input[type="range"] {
    width: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    accent-color: var(--gold);
  }
  .v {
    text-align: right;
  }
  .u {
    color: var(--muted);
    font-size: var(--fs-xs);
    margin-left: 2px;
  }
  .plot {
    margin: 0;
  }
  svg {
    width: 100%;
    height: auto;
    display: block;
  }
  .zero {
    stroke: var(--line);
    stroke-dasharray: 3 3;
  }
  .ax {
    fill: var(--muted);
    font-size: 10px;
    font-family: var(--font-num);
  }
  .curve {
    fill: none;
    stroke: var(--gold);
    stroke-width: 2;
  }
  .dot {
    fill: var(--me);
    stroke: var(--bg);
    stroke-width: 1;
  }
  .prev-h {
    display: flex;
    align-items: center;
    gap: var(--s2);
    margin: var(--s4) 0 var(--s2);
    font-size: var(--fs-sm);
  }
  .prev-h select {
    width: auto;
    padding: 2px var(--s2);
  }
  .prev {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }
  .prev th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: var(--fs-xs);
    padding: 0 6px 4px;
  }
  .prev td {
    padding: 3px 6px;
    border-top: 1px solid var(--line);
  }
  .prev .r {
    text-align: right;
  }
  .prev td:first-child {
    width: 28px;
    padding-left: 0;
  }
  .never td {
    color: var(--muted);
  }
  .link {
    background: transparent;
    border-color: transparent;
    color: var(--gold);
    padding: 0 4px;
  }
</style>
