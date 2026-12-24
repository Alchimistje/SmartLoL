<script lang="ts">
  import RoleIcon from "./RoleIcon.svelte";
  import type { DuoRecord, DuoReport } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { duoReport } from "./backend.svelte";
  import { daysAgo } from "./clock.svelte";

  // Duo stats: our record together, per role combination and per champion pair.
  // Only my and my duo's own games are used.
  let days = $state(0);
  let rep = $state<DuoReport | null>(null);
  let failed = $state("");
  let seq = 0;

  async function load() {
    const my = ++seq;
    try {
      const r = await duoReport(days);
      if (my !== seq) return;
      rep = r;
      failed = "";
    } catch (e) {
      if (my === seq) failed = String(e);
    }
  }
  $effect(() => {
    void days;
    load();
  });

  const wr = (r: DuoRecord) => (r.games ? Math.round((r.wins / r.games) * 100) : 0);
  const wl = (r: DuoRecord) => `${r.wins}–${r.games - r.wins}`;
  const role = (r: string) =>
    r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");
  const sgn = (x: number) => `${x > 0 ? "+" : x < 0 ? "−" : ""}${Math.abs(x).toFixed(1)}`;
  const QUEUES: Record<number, string> = {
    420: "Ranked Solo/Duo",
    440: "Ranked Flex",
    400: "Normal Draft",
    430: "Normal Blind",
    490: "Quickplay",
    700: "Clash",
  };
  const date = (ms: number) => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" });
  const ago = (ms: number) => {
    const d = daysAgo(ms);
    return d <= 0 ? "today" : d === 1 ? "yesterday" : d < 60 ? `${d} days ago` : date(ms);
  };
  // Score bar: ±10 points fills half the bar.
  const barW = (pp: number) => Math.min(50, (Math.abs(pp) / 10) * 50);
  const together = $derived(rep ? wr(rep.together) : 0);
  // Pair synergy is shrunk hard early in a patch; hide the column until it says something.
  const showSyn = $derived((rep?.pairs ?? []).some((p) => p.synergyPp !== null && Math.abs(p.synergyPp) >= 0.5));
</script>

<div class="cols">
<Panel title="Duo">
  {#snippet aside()}
    <select bind:value={days} aria-label="Period">
      <option value={30}>last 30 days</option>
      <option value={90}>last 90 days</option>
      <option value={365}>last year</option>
      <option value={0}>all stored games</option>
    </select>
  {/snippet}
  {#if !rep}
    <p class="muted">{failed || "Loading…"}</p>
  {:else if rep.note}
    <p class="muted">{rep.note}</p>
  {:else}
    <div class="top">
      <div class="headline">
        <span class="num big">{wl(rep.together)}</span>
        <span class="wr num">{together}%</span>
        <span class="n">in {rep.together.games} games together, {date(rep.firstTs)} to {date(rep.lastTs)}</span>
      </div>
      <div class="recent" aria-label="Last {rep.recent.length} games together, oldest first">
        {#each rep.recent as w, i (i)}<span class="dot" class:w title={w ? "Win" : "Loss"}></span>{/each}
        <span class="n">last {rep.recent.length}, newest right</span>
      </div>
    </div>
    <div class="split">
      <div>
        <span class="k">You without your duo</span>
        <span class="num">{wr(rep.meSolo)}%</span>
        <span class="n">{wl(rep.meSolo)}</span>
      </div>
      <div>
        <span class="k">Your duo without you</span>
        <span class="num">{wr(rep.duoSolo)}%</span>
        <span class="n">{wl(rep.duoSolo)}</span>
      </div>
      {#if rep.queues.length}
        <div>
          <span class="k">Queues together</span>
          <span class="q">
            {#each rep.queues as q (q.queue)}
              <span>{QUEUES[q.queue] ?? `Queue ${q.queue}`} <span class="n num">{q.wins}–{q.games - q.wins}</span></span>
            {/each}
          </span>
        </div>
      {/if}
    </div>
    {#if rep.liftPp !== null}
      <p class="lift">
        {#if Math.abs(rep.liftPp) < 1}
          You win about as often with your duo as without.
        {:else}
          You win <strong>{Math.abs(rep.liftPp).toFixed(1)} points {rep.liftPp > 0 ? "more" : "less"}</strong> often with your duo than without.
        {/if}
        <span class="n">Queues and opponents differ between the two, so treat this as a rough guide.</span>
      </p>
    {/if}
    {#if rep.opposed}<p class="n">{rep.opposed} game{rep.opposed === 1 ? "" : "s"} on opposite teams left out.</p>{/if}
  {/if}
</Panel>

{#if rep && !rep.note}
    <Panel title="Role combinations">
      <table>
        <thead>
          <tr><th>You</th><th>Duo</th><th class="r">Games</th><th class="r">W–L</th><th class="r">Win %</th><th class="bar-h">vs your average</th></tr>
        </thead>
        <tbody>
          {#each rep.roles as c (c.meRole + c.duoRole)}
            <tr>
              <td><RoleIcon role={c.meRole} /></td>
              <td><RoleIcon role={c.duoRole} /></td>
              <td class="r num">{c.games}</td>
              <td class="r num">{c.wins}–{c.games - c.wins}</td>
              <td class="r num">{wr(c)}%</td>
              <td>
                <span class="sbar" title="{sgn(c.scorePp)} points after adjusting for sample size">
                  <span class="mid"></span>
                  <span class="fill" class:good={c.scorePp >= 0} class:bad={c.scorePp < 0}
                    style="left:{c.scorePp >= 0 ? 50 : 50 - barW(c.scorePp)}%;width:{barW(c.scorePp)}%"></span>
                </span>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </Panel>
{/if}
</div>

{#if rep && !rep.note}
    <Panel title="Champion pairs">
      {#snippet aside()}<span class="n">most played first</span>{/snippet}
      <table class="pairs">
        <thead>
          <tr>
            <th colspan="2">You</th><th colspan="2">Duo</th>
            <th class="r">Games</th><th class="r">W–L</th><th class="r" title="Win rate after adjusting for sample size, compared with your average together">vs avg</th>
            {#if showSyn}<th class="r wide" title="How this pair does in general this patch, around your elo">In general</th>{/if}<th class="wide">Last</th><th></th>
          </tr>
        </thead>
        <tbody>
          {#each rep.pairs as p (p.meChampionId + p.meRole + p.duoChampionId + p.duoRole)}
            <tr>
              <td class="ic"><ChampIcon id={p.meChampionId} size={24} /></td>
              <td title={p.meChampionName}><span class="nm">{p.meChampionName}</span><span class="n rl"><RoleIcon role={p.meRole} size={13} /></span></td>
              <td class="ic"><ChampIcon id={p.duoChampionId} size={24} /></td>
              <td title={p.duoChampionName}><span class="nm">{p.duoChampionName}</span><span class="n rl"><RoleIcon role={p.duoRole} size={13} /></span></td>
              <td class="r num">{p.games}</td>
              <td class="r num">{p.wins}–{p.games - p.wins}</td>
              <td class="r num" class:good={p.scorePp >= 1} class:bad={p.scorePp <= -1}>{sgn(p.scorePp)}</td>
              {#if showSyn}<td class="r num n wide">{p.synergyPp === null ? "–" : sgn(p.synergyPp)}</td>{/if}
              <td class="n wide">{ago(p.lastTs)}</td>
              <td>
                {#if p.tag === "best"}<span class="tag good">Best</span>{:else if p.tag === "weakest"}<span class="tag bad">Weakest</span>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      <p class="n legend">
        vs avg: your win rate on the pair minus your {together}% together, pulled towards {together}% when there are few games.
        {#if showSyn}In general: the pair's synergy for all players this patch.{/if}
      </p>
    </Panel>
{/if}

<style>
  select {
    width: auto;
    padding: 2px var(--s2);
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3) var(--s5, 24px);
    margin-bottom: var(--s3);
  }
  .headline {
    display: flex;
    align-items: baseline;
    gap: var(--s3);
  }
  .big {
    white-space: nowrap;
    font-size: var(--fs-xl);
    font-weight: 700;
  }
  .wr {
    font-size: var(--fs-lg, 1.1rem);
    color: var(--gold);
    font-weight: 600;
  }
  .recent {
    display: flex;
    align-items: center;
    gap: 3px;
  }
  .recent .n {
    margin-left: var(--s2);
  }
  .dot {
    width: 9px;
    height: 16px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--enemy) 65%, transparent);
  }
  .dot.w {
    background: color-mix(in srgb, var(--good) 75%, transparent);
  }
  .split {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s3) 40px;
    padding: var(--s3) 0;
    border-top: 1px solid var(--line);
  }
  .split > div {
    display: flex;
    align-items: baseline;
    gap: var(--s2);
  }
  .k {
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .q {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0 var(--s3);
    font-size: var(--fs-sm);
  }
  .lift {
    margin: var(--s2) 0 0;
    line-height: 1.5;
  }
  .lift strong {
    color: var(--gold);
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(380px, 1fr) minmax(380px, 1fr);
    gap: 0 var(--s5, 24px);
    align-items: start;
  }
  @media (max-width: 900px) {
    .cols {
      grid-template-columns: 1fr;
    }
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: var(--fs-sm);
  }
  th {
    text-align: left;
    font-weight: 500;
    color: var(--muted);
    font-size: var(--fs-xs);
    padding: 0 6px 4px;
    white-space: nowrap;
  }
  td {
    padding: 3px 6px;
    border-top: 1px solid var(--line);
    white-space: nowrap;
  }
  .r {
    text-align: right;
  }
  .ic {
    width: 28px;
    padding-right: 0;
  }
  .bar-h {
    width: 35%;
  }
  .sbar {
    position: relative;
    display: block;
    height: 6px;
    border-radius: 3px;
    background: color-mix(in srgb, var(--muted) 18%, transparent);
  }
  .sbar .mid {
    position: absolute;
    left: 50%;
    top: -3px;
    bottom: -3px;
    width: 1px;
    background: var(--muted);
  }
  .sbar .fill {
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
  td.good {
    color: var(--good);
  }
  td.bad {
    color: var(--enemy);
  }
  .tag {
    display: inline-block;
    padding: 0 6px;
    border-radius: 4px;
    font-size: var(--fs-xs);
    color: var(--bg);
  }
  .rl {
    margin-left: 6px;
  }
  /* Narrow window: the last date goes first, then the names (the portraits stay). */
  @media (max-width: 640px) {
    .wide {
      display: none;
    }
  }
  @media (max-width: 520px) {
    .nm {
      display: none;
    }
    .rl {
      margin-left: 0;
    }
  }
  .legend {
    margin-top: var(--s2);
    white-space: normal;
  }
</style>
