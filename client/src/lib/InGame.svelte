<script lang="ts">
  import type { LiveAdvice, LiveGameView, LivePlayerView } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { store } from "./backend.svelte";

  let { game, advice }: { game: LiveGameView; advice: LiveAdvice | null } = $props();
  const isMock = $derived(store.snap.bundle?.isMock ?? true);

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const s = Math.floor(t % 60);
    return `${m}:${String(s).padStart(2, "0")}`;
  };
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;

  // Sparkline: x = game minute (at least 10 min wide), y = win probability 0..1.
  const W = 300;
  const H = 44;
  const trendPath = $derived.by(() => {
    const t = advice?.trend ?? [];
    if (t.length < 2) return "";
    const x0 = t[0][0];
    const span = Math.max(10, t[t.length - 1][0] - x0);
    return t
      .map(([m, p], i) => `${i ? "L" : "M"}${(((m - x0) / span) * W).toFixed(1)},${((1 - p) * H).toFixed(1)}`)
      .join(" ");
  });
  const winPct = $derived(advice?.winProb != null ? Math.round(advice.winProb * 100) : null);
</script>

{#snippet team(players: LivePlayerView[], label: string)}
  <h2>{label}</h2>
  <table>
    <tbody>
      {#each players as p, i (i)}
        <tr class:me={p.isMe} class:duo={p.isDuo}>
          <td class="champ"><ChampIcon name={p.championName} />{p.championName}{#if p.isMe}<span class="who">you</span>{:else if p.isDuo}<span class="who">duo</span>{/if}</td>
          <td class="num">{p.level}</td>
          <td class="num kda">{p.kills}/{p.deaths}/{p.assists}</td>
          <td class="num">{p.cs}</td>
          <td class="items" title={p.items.map((i) => i.displayName).join(", ")}>{p.items.length}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/snippet}

<div class="bar">
  <span>{game.gameMode} · {clock(game.gameTime)}</span>
  <span class="num">{Math.floor(game.myGold)} g</span>
</div>

<Panel title="Win probability" placeholder={isMock}>
  {#if winPct != null}
    <div class="wp">
      <span class="big num" class:ahead={winPct >= 50} class:behind={winPct < 50}>{winPct}%</span>
      <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-label="win probability trend">
        <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="mid" />
        {#if trendPath}<path d={trendPath} />{/if}
      </svg>
    </div>
    <div class="n">your team · in-game model, updates every few seconds</div>
  {:else}
    <div class="muted">Needs a bundle with the in-game model.</div>
  {/if}
</Panel>

<Panel title="Next items" placeholder={isMock} highlight={game.iAmDead}>
  {#if advice?.nextItems.length}
    <ol>
      {#each advice.nextItems as it, i (i)}
        <li>
          {it.itemName}{#if it.slot === 0}<span class="who">boots</span>{/if}
          <b class="num" class:neg={it.wpa < 0}>{pct(it.wpa)} ±{it.wpaSe.toFixed(1)}</b>
          <span class="n">n={it.sampleSize} · {it.reason}</span>
        </li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestion yet.</div>
  {/if}
</Panel>

<Panel title="Focus">
  {#if advice?.focus.length}
    {#each advice.focus as f, i (i)}<p>{f}</p>{/each}
  {:else}
    <div class="muted">All good. Keep breathing.</div>
  {/if}
</Panel>

<Panel title="Scoreboard">
  {@render team(game.allies, "Allies")}
  {@render team(game.enemies, "Enemies")}
  <div class="n">level · K/D/A · CS · items</div>
</Panel>

<style>
  .bar {
    display: flex;
    justify-content: space-between;
    margin-bottom: 8px;
    color: var(--gold);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    margin-bottom: 6px;
  }
  td {
    padding: 2px 3px;
    white-space: nowrap;
  }
  td.num,
  td.items {
    text-align: right;
    width: 1%;
    color: var(--muted);
  }
  td.kda {
    color: var(--text);
  }
  tr.me {
    background: color-mix(in srgb, var(--me) 14%, transparent);
  }
  tr.duo {
    background: color-mix(in srgb, var(--duo) 14%, transparent);
  }
  .who {
    margin-left: 6px;
    font-size: 10px;
    text-transform: uppercase;
  }
  tr.me .who {
    color: var(--me);
  }
  tr.duo .who {
    color: var(--duo);
  }
  ol {
    margin: 0;
    padding-left: 18px;
  }
  b.num {
    color: var(--good);
    font-weight: 600;
  }
  b.num.neg {
    color: var(--enemy);
  }
  li .who {
    color: var(--muted);
  }
  .wp {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .big {
    font-size: 26px;
    font-weight: 600;
    min-width: 3.2em;
  }
  .big.ahead {
    color: var(--good);
  }
  .big.behind {
    color: var(--enemy);
  }
  svg {
    flex: 1;
    height: 44px;
    min-width: 0;
  }
  svg .mid {
    stroke: var(--line);
    stroke-dasharray: 3 3;
    vector-effect: non-scaling-stroke;
  }
  svg path {
    fill: none;
    stroke: var(--gold);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  p {
    margin: 0 0 4px;
  }
</style>
