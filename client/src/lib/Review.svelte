<script lang="ts">
  import { onMount } from "svelte";
  import type { ReviewGame, ReviewInfo, ReviewListItem } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import { onReviewChanged, reviewGame, reviewInfo, reviewList, reviewSummary } from "./backend.svelte";

  let info = $state<ReviewInfo | null>(null);
  let games = $state<ReviewListItem[]>([]);
  let game = $state<ReviewGame | null>(null);
  let focus = $state<string[] | null>(null);
  let focusNote = $state("");
  let focusBusy = $state(false);

  async function refresh() {
    info = await reviewInfo();
    games = await reviewList(30);
  }

  onMount(() => {
    refresh();
    onReviewChanged(refresh);
  });

  async function open(id: string) {
    focus = null;
    focusNote = "";
    game = await reviewGame(id);
  }

  async function summarize() {
    if (!game) return;
    focusBusy = true;
    focusNote = "";
    try {
      focus = await reviewSummary(game.matchId);
    } catch (e) {
      focusNote = `Numbers only: ${e instanceof Error ? e.message : String(e)}`;
    } finally {
      focusBusy = false;
    }
  }

  const pct = (p: number | null | undefined) => (p == null ? "–" : `${Math.round(p * 100)}%`);
  const pp = (x: number | null | undefined) => (x == null ? "–" : `${x >= 0 ? "+" : ""}${x.toFixed(1)}`);
  const ago = (ms: number) => {
    const h = (Date.now() - ms) / 3_600_000;
    if (h < 1) return `${Math.max(1, Math.round(h * 60))} min ago`;
    if (h < 48) return `${Math.round(h)} h ago`;
    return `${Math.round(h / 24)} d ago`;
  };
  const who = (o: string) => (o === "me" ? "you" : "duo");
  const slotName = (s: number) => (s === 0 ? "Boots" : `Item ${s}`);
  const role = (r: string) => r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");

  // WP chart: x = minute, y = my team's win probability.
  const W = 320;
  const H = 120;
  const chart = $derived.by(() => {
    if (!game || game.wp.length < 2) return null;
    const maxM = Math.max(10, game.wp[game.wp.length - 1][0]);
    const x = (m: number) => (m / maxM) * W;
    const y = (p: number) => (1 - p) * H;
    const path = game.wp.map(([m, p], i) => `${i ? "L" : "M"}${x(m).toFixed(1)},${y(p).toFixed(1)}`).join(" ");
    const marks = game.swings.map((s) => ({ ...s, x: x(s.minute) }));
    const ticks = Array.from({ length: Math.floor(maxM / 10) }, (_, i) => (i + 1) * 10).map((m) => ({ m, x: x(m) }));
    return { path, marks, ticks };
  });

  const objText = (s: ReviewGame["swings"][number]) =>
    s.objectives.map((o) => `${o.ours ? "us" : "them"}: ${o.kind}${o.count > 1 ? ` ×${o.count}` : ""}`).join(", ");
</script>

{#if game}
  {@const g = game}
  <div class="bar">
    <button onclick={() => (game = null)}>← Games</button>
    <span class:win={g.win} class:loss={!g.win} class="res">{g.win ? "Win" : "Loss"}</span>
    <span class="muted">{Math.round(g.durationS / 60)} min · {g.blue ? "blue" : "red"} side · {ago(g.startTs)}</span>
  </div>

  <Panel title="Draft vs result">
    <div class="draft">
      <div><span class="big num">{pct(g.pPre)}</span><span class="n">draft predicted</span></div>
      <div><span class="big num" class:win={g.win} class:loss={!g.win}>{g.win ? "Won" : "Lost"}</span><span class="n">result</span></div>
      <div><span class="big num">{pct(g.pEnd)}</span><span class="n">model at the end</span></div>
    </div>
    {#each g.players as p (p.owner)}
      <div class="player"><b>{who(p.owner)}</b> <ChampIcon id={p.championId} />{p.championName} {role(p.role)} · <span class="num">{p.kills}/{p.deaths}/{p.assists}</span> · {p.cs} cs</div>
    {/each}
  </Panel>

  <Panel title="Win probability">
    {#if chart}
      <svg viewBox="-2 -4 {W + 4} {H + 18}" aria-label="win probability per minute">
        <line class="mid" x1="0" x2={W} y1={H / 2} y2={H / 2} />
        <line class="axis" x1="0" x2={W} y1={H} y2={H} />
        {#each chart.ticks as t (t.m)}
          <text x={t.x} y={H + 12} text-anchor="middle">{t.m}'</text>
        {/each}
        {#each chart.marks as s (s.minute)}
          <line class="swing" class:up={s.delta >= 0} x1={s.x} x2={s.x} y1="0" y2={H} />
        {/each}
        <path d={chart.path} />
      </svg>
      <div class="n">your team · 50% dashed · bars = biggest swings</div>
    {:else}
      <div class="muted">No timeline for this game.</div>
    {/if}
    {#if g.swings.length}
      <table class="swings">
        <tbody>
          {#each g.swings as s (s.minute)}
            <tr>
              <td class="num">{s.minute}'</td>
              <td class="num" class:win={s.delta >= 0} class:loss={s.delta < 0}>{pp(s.delta)} pp</td>
              <td class="num">kills {s.killsUs}–{s.killsThem}</td>
              <td class="obj">{objText(s)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </Panel>

  <Panel title="Items vs best by WPA">
    {#if g.items.length}
      <table class="items">
        <tbody>
          {#each g.items as it (it.owner + it.slot)}
            <tr>
              <td class="slot">{#if g.players.length > 1}<span class="who">{who(it.owner)}</span>{/if}{slotName(it.slot)}<br /><span class="n">at {Math.round(it.minute)} min</span></td>
              <td>
                {it.itemName}
                <span class="n">{it.wpa == null ? `too few games (n=${it.games})` : `${pp(it.wpa)} · n=${it.games}`}</span>
              </td>
              <td>
                {#if it.bestItemId == null}
                  <span class="n">no option ≥ 50 games</span>
                {:else if it.bestItemId === it.itemId}
                  <span class="best">= best</span>
                {:else}
                  {it.bestItemName} <span class="n">{pp(it.bestWpa)} · n={it.bestGames}</span>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
      <div class="n">WPA in percentage points of win probability for that slot</div>
    {:else}
      <div class="muted">No completed items recorded.</div>
    {/if}
  </Panel>

  <Panel title="Focus points">
    {#if focus}
      <ul>
        {#each focus as f, i (i)}<li>{f}</li>{/each}
      </ul>
      <div class="n">Claude Haiku · from the numbers above only</div>
    {:else}
      <button onclick={summarize} disabled={focusBusy}>{focusBusy ? "Asking Haiku…" : "Summarize with Haiku"}</button>
      {#if focusNote}<div class="muted note">{focusNote}</div>{/if}
    {/if}
  </Panel>
{:else}
  <Panel title="Recent games">
    {#if info?.error && !info.available}
      <div class="muted">{info.error}</div>
    {:else if games.length === 0}
      <div class="muted">No own or duo games in the review data yet.</div>
    {:else}
      <table class="list">
        <tbody>
          {#each games as l (l.matchId)}
            <tr onclick={() => open(l.matchId)} tabindex="0" onkeydown={(e) => e.key === "Enter" && open(l.matchId)}>
              <td class="res" class:win={l.win} class:loss={!l.win}>{l.win ? "W" : "L"}</td>
              <td>
                {#each l.players as p, i (p.owner)}{i ? " + " : ""}<ChampIcon id={p.championId} size={16} />{p.championName}{/each}
                <span class="n">{l.players.map((p) => `${p.kills}/${p.deaths}/${p.assists}`).join(" · ")}</span>
              </td>
              <td class="num" title="draft predicted">{pct(l.pPre)}</td>
              <td class="n when">{ago(l.startTs)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    {#if info?.available}
      <div class="n">{info.games} games · last {info.reviewDays} days · data built {ago(info.builtTs * 1000)}{info.error ? ` · ${info.error}` : ""}</div>
    {/if}
  </Panel>
{/if}

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .res {
    font-weight: 700;
  }
  .win {
    color: var(--good);
  }
  .loss {
    color: var(--enemy);
  }
  .draft {
    display: flex;
    justify-content: space-between;
    margin-bottom: 6px;
  }
  .draft div {
    display: flex;
    flex-direction: column;
    align-items: center;
  }
  .big {
    font-size: 20px;
    font-weight: 600;
  }
  .player b {
    color: var(--me);
    font-weight: 600;
    text-transform: uppercase;
    font-size: 10px;
    margin-right: 4px;
  }
  svg {
    width: 100%;
    height: auto;
    display: block;
  }
  svg path {
    fill: none;
    stroke: var(--gold);
    stroke-width: 1.8;
  }
  svg .mid {
    stroke: var(--line);
    stroke-dasharray: 3 3;
  }
  svg .axis {
    stroke: var(--line);
  }
  svg .swing {
    stroke: var(--enemy);
    stroke-width: 5;
    opacity: 0.3;
  }
  svg .swing.up {
    stroke: var(--good);
  }
  svg text {
    fill: var(--muted);
    font-size: 9px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    margin-top: 6px;
  }
  td {
    padding: 2px 3px;
    vertical-align: top;
  }
  td.num {
    white-space: nowrap;
    text-align: right;
    width: 1%;
  }
  td.obj {
    color: var(--muted);
  }
  table.items td {
    border-top: 1px solid var(--line);
  }
  td.slot {
    white-space: nowrap;
    color: var(--muted);
    width: 1%;
  }
  .who {
    color: var(--me);
    font-size: 10px;
    text-transform: uppercase;
    margin-right: 4px;
  }
  .best {
    color: var(--good);
  }
  table.list tr {
    cursor: pointer;
  }
  table.list tr:hover,
  table.list tr:focus {
    background: color-mix(in srgb, var(--gold) 10%, transparent);
    outline: none;
  }
  td.res {
    width: 1%;
  }
  td.when {
    white-space: nowrap;
    text-align: right;
    width: 1%;
  }
  ul {
    margin: 0;
    padding-left: 18px;
  }
  li {
    margin-bottom: 4px;
  }
  .note {
    margin-top: 6px;
  }
</style>
