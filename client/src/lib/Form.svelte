<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import { onMount } from "svelte";
  import type { FormMetric, FormReport } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { formReport, onReviewChanged } from "./backend.svelte";

  // Account analysis: my last games against the benchmark for the same champion and
  // role (weighted towards my elo). Scores are in standard deviations, + = better.
  let owner = $state<"me" | "duo">("me");
  let limit = $state(20);
  let rep = $state<FormReport | null>(null);
  let seq = 0;

  async function load() {
    const my = ++seq;
    const r = await formReport(owner, limit);
    if (my === seq) rep = r;
  }
  $effect(() => {
    void owner;
    void limit;
    load();
  });
  onMount(() => {
    onReviewChanged(load);
  });

  const SIGNED = new Set(["gd15", "xpd15", "csd15"]);
  function fmt(m: Pick<FormMetric, "key" | "unit">, v: number): string {
    if (m.unit === "%") return `${Math.round(v * 100)}%`;
    if (m.unit === "min") return `${Math.floor(v)}:${String(Math.round((v % 1) * 60)).padStart(2, "0")}`;
    const digits = Math.abs(v) < 10 && !Number.isInteger(v) ? (Math.abs(v) < 2 ? 2 : 1) : 0;
    const s = v.toFixed(digits);
    return SIGNED.has(m.key) && v > 0 ? `+${s}` : s;
  }
  const byKey = $derived(new Map((rep?.metrics ?? []).map((m) => [m.key, m])));
  const focus = $derived((rep?.focus ?? []).map((k) => byKey.get(k)).filter((m): m is FormMetric => !!m));

  function focusLine(m: FormMetric): string {
    const worse = Math.round(100 - m.percentile);
    const dir = m.lowerIsBetter ? "higher" : "lower";
    return `${fmt(m, m.mine)} against ${fmt(m, m.typical)} on the same champions: ${dir} than ${worse}% of comparable games.`;
  }

  // Sparkline of the 5-game rolling score, ±2 SD tall.
  const SW = 120;
  const SH = 28;
  function spark(t: number[]): string {
    if (t.length < 2) return "";
    const k = 5;
    const roll = t.map((_, i) => {
      const w = t.slice(Math.max(0, i - k + 1), i + 1);
      return w.reduce((a, b) => a + b, 0) / w.length;
    });
    return roll
      .map((z, i) => {
        const x = (i / (roll.length - 1)) * SW;
        const y = SH / 2 - (Math.max(-2, Math.min(2, z)) / 2) * (SH / 2 - 2);
        return `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join(" ");
  }
  const role = (r: string) =>
    r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");
  const sgn = (z: number) => `${z >= 0 ? "+" : ""}${z.toFixed(1)}`;
  const label = (k: string) => byKey.get(k)?.label ?? k;
  function bestWorst(z: Record<string, number>): [string, number][] {
    const e = Object.entries(z).sort((a, b) => b[1] - a[1]);
    return e.length < 2 ? e : [e[0], e[e.length - 1]];
  }
</script>

<Panel title="Form">
  {#snippet aside()}
    <div class="seg" role="group" aria-label="Player">
      <button class:on={owner === "me"} onclick={() => (owner = "me")}>You</button>
      <button class:on={owner === "duo"} onclick={() => (owner = "duo")}>Duo</button>
    </div>
    <select bind:value={limit} aria-label="Games">
      {#each [10, 20, 50, 100] as n (n)}<option value={n}>last {n}</option>{/each}
    </select>
  {/snippet}
  {#if !rep}
    <p class="muted">Loading…</p>
  {:else if rep.note}
    <p class="muted">{rep.note}</p>
  {:else}
    <p class="summary">
      <span class="num big">{rep.wins}–{rep.games - rep.wins}</span>
      <span class="n">in the last {rep.games} games with timeline data, compared with the same champion and role around your elo</span>
    </p>
    {#if focus.length}
      <div class="focus">
        {#each focus as m (m.key)}
          <div class="f">
            <span class="fl">{m.label}</span>
            <span>{focusLine(m)}</span>
          </div>
        {/each}
      </div>
    {:else}
      <p class="n">Nothing stands out below the benchmark.</p>
    {/if}
  {/if}
</Panel>

{#if rep && !rep.note}
  <Panel title="Against the benchmark">
    {#snippet aside()}<span class="n">bar = percentile, line = 5-game trend</span>{/snippet}
    <ul class="metrics">
      {#each rep.metrics as m (m.key)}
        {@const good = m.percentile >= 50}
        <li class:focused={rep.focus.includes(m.key)}>
          <span class="ml">{m.label}</span>
          <span class="mv num">{fmt(m, m.mine)}</span>
          <span class="mt num n">{fmt(m, m.typical)}</span>
          <span class="bar" title="better than {Math.round(m.percentile)}% of comparable games">
            <span class="mid"></span>
            <span class="fill" class:good class:bad={!good}
              style="left:{Math.min(50, m.percentile)}%;width:{Math.abs(m.percentile - 50)}%"></span>
          </span>
          <span class="pc num" class:good class:bad={!good}>{Math.round(m.percentile)}</span>
          <svg class="spark" viewBox="0 0 {SW} {SH}" preserveAspectRatio="none" aria-label="{m.label} trend">
            <line x1="0" x2={SW} y1={SH / 2} y2={SH / 2} class="zero" />
            <path d={spark(m.trend)} />
          </svg>
        </li>
      {/each}
    </ul>
    <p class="n legend">You · typical · percentile (50 = typical). {rep.metrics.find((m) => m.games < rep!.games) ? "Lane numbers need a timeline; some games lack one." : ""}</p>
  </Panel>

  <Panel title="By champion">
    <table class="champs">
      <thead>
        <tr><th></th><th>Champion</th><th class="r">Games</th><th class="r">W–L</th><th class="r">Score</th><th>Best</th><th>Weakest</th></tr>
      </thead>
      <tbody>
        {#each rep.champions as c (c.championId + c.role)}
          {@const bw = bestWorst(c.z)}
          <tr>
            <td><ChampIcon id={c.championId} size={24} /></td>
            <td>{c.championName}<span class="n"> <RoleIcon role={c.role} size={13} /></span></td>
            <td class="r num">{c.games}</td>
            <td class="r num">{c.wins}–{c.games - c.wins}</td>
            <td class="r"><span class="val" class:neg={c.overall < 0}>{sgn(c.overall)}</span></td>
            <td>{#if bw[0]}<span class="tag good">{label(bw[0][0])}</span>{/if}</td>
            <td>{#if bw[1] && bw[1][1] < 0}<span class="tag bad">{label(bw[1][0])}</span>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <Info text="Score: average over the metrics, in standard deviations from the benchmark." />
  </Panel>
{/if}

<style>
  .seg {
    display: inline-flex;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }
  .seg button {
    border: 0;
    border-radius: 0;
    padding: 2px var(--s3);
    background: transparent;
  }
  .seg button.on {
    background: color-mix(in srgb, var(--gold) 22%, transparent);
    color: var(--gold);
  }
  select {
    width: auto;
    padding: 2px var(--s2);
  }
  .summary {
    display: flex;
    align-items: baseline;
    gap: var(--s3);
    margin: 0 0 var(--s3);
  }
  .big {
    flex-shrink: 0;
    white-space: nowrap;
    font-size: var(--fs-xl);
    font-weight: 700;
  }
  .focus {
    display: grid;
    gap: var(--s2);
  }
  .f {
    display: grid;
    grid-template-columns: 150px minmax(0, 1fr);
    gap: var(--s3);
    font-size: var(--fs-md);
    line-height: 1.45;
  }
  .fl {
    color: var(--gold);
    font-weight: 600;
  }
  .metrics {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .metrics li {
    display: grid;
    grid-template-columns: minmax(110px, 1.4fr) 52px 52px minmax(60px, 2fr) 26px minmax(60px, 1.2fr);
    align-items: center;
    gap: var(--s3);
    padding: 6px 0;
    border-top: 1px solid var(--line);
    font-size: var(--fs-sm);
  }
  .metrics li:first-child {
    border-top: 0;
  }
  .metrics li.focused .ml {
    color: var(--gold);
  }
  .mv,
  .mt,
  .pc {
    text-align: right;
  }
  .mv {
    font-weight: 600;
  }
  .bar {
    position: relative;
    height: 6px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--muted) 18%, transparent);
  }
  .bar .mid {
    position: absolute;
    left: 50%;
    top: -3px;
    bottom: -3px;
    width: 1px;
    background: var(--muted);
  }
  .bar .fill {
    position: absolute;
    top: 0;
    bottom: 0;
    border-radius: 3px;
  }
  .fill.good,
  .tag.good {
    background: color-mix(in srgb, var(--good) 70%, transparent);
  }
  .fill.bad,
  .tag.bad {
    background: color-mix(in srgb, var(--enemy) 70%, transparent);
  }
  .pc.good {
    color: var(--good);
  }
  .pc.bad {
    color: var(--enemy);
  }
  .spark {
    width: 100%;
    height: 28px;
  }
  .spark path {
    vector-effect: non-scaling-stroke;
    fill: none;
    stroke: var(--gold);
    stroke-width: 1.5;
  }
  .spark .zero {
    stroke: var(--line);
    stroke-dasharray: 2 3;
  }
  .legend {
    margin-top: var(--s2);
  }
  .champs {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }
  .champs th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: var(--fs-xs);
    padding: 0 6px 4px;
  }
  .champs td {
    padding: 3px 6px;
    border-top: 1px solid var(--line);
  }
  .champs .r {
    text-align: right;
  }
  .champs td:first-child {
    width: 30px;
    padding-left: 0;
  }
  .tag {
    display: inline-block;
    padding: 0 6px;
    border-radius: 4px;
    font-size: var(--fs-xs);
    color: var(--bg);
  }
</style>
