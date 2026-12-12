<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import { onMount } from "svelte";
  import type { ReviewGame, ReviewInfo, ReviewListItem } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import { itemIconUrl, onReviewChanged, reviewGame, reviewInfo, reviewList, reviewSummary } from "./backend.svelte";

  let { initial = null }: { initial?: string | null } = $props();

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
    if (initial) open(initial);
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
  <div class="status">
    <button onclick={() => (game = null)}>← Games</button>
    <span class:win={g.win} class:loss={!g.win} class="res">{g.win ? "Win" : "Loss"}</span>
    <span class="n">{Math.round(g.durationS / 60)} min · {g.blue ? "blue" : "red"} side · {ago(g.startTs)}</span>
  </div>

  <Panel title="Draft vs result">
    <div class="tiles">
      <div class="tile"><span class="label">Draft predicted</span><span class="value">{pct(g.pPre)}</span></div>
      <div class="tile"><span class="label">Result</span><span class="value" class:win={g.win} class:loss={!g.win}>{g.win ? "Won" : "Lost"}</span></div>
      <div class="tile"><span class="label">Model at end</span><span class="value">{pct(g.pEnd)}</span></div>
    </div>
    <ul class="rows players">
      {#each g.players as p (p.owner)}
        <li class="row">
          <ChampIcon id={p.championId} />
          <div>
            <div class="name">{p.championName}<span class="chip" class:me={p.owner === "me"} class:duo={p.owner !== "me"}>{who(p.owner)}</span></div>
            <div class="sub"><RoleIcon role={p.role} size={13} /></div>
          </div>
          <div class="end">
            <span class="num kda">{p.kills}/{p.deaths}/{p.assists}</span>
            <span class="n">{p.cs} cs</span>
          </div>
        </li>
      {/each}
    </ul>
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
      <ul class="rows swings">
        {#each g.swings as s (s.minute)}
          <li class="row">
            <span class="minute num">{s.minute}′</span>
            <div>
              <div>kills {s.killsUs}–{s.killsThem}</div>
              {#if s.objectives.length}<div class="sub">{objText(s)}</div>{/if}
            </div>
            <div class="end"><span class="val" class:neg={s.delta < 0}>{pp(s.delta)}</span><span class="n">pp</span></div>
          </li>
        {/each}
      </ul>
    {/if}
  </Panel>

  <Panel title="Items vs best by WPA">
    {#if g.items.length}
      <ul class="rows">
        {#each g.items as it (it.owner + it.slot)}
          <li class="row item">
            <div class="slot">
              <span>{slotName(it.slot)}</span>
              <span class="n">{Math.round(it.minute)} min{g.players.length > 1 ? ` · ${who(it.owner)}` : ""}</span>
            </div>
            <div class="pair">
              <GameIcon src={itemIconUrl(it.itemId)} size={36} title={it.itemName} />
              <div class="choice">
                <div class="name">{it.itemName}</div>
                <div class="n">{it.wpa == null ? `too few games (n=${it.games})` : `${pp(it.wpa)} · n=${it.games}`}</div>
              </div>
            </div>
            <div class="end best-col">
              {#if it.bestItemId == null}
                <span class="n">no option ≥ 50 games</span>
              {:else if it.bestItemId === it.itemId}
                <span class="best">✓ best</span>
              {:else}
                <span class="alt">
                  <GameIcon src={itemIconUrl(it.bestItemId)} size={28} title={it.bestItemName ?? ""} />
                  <span class="val" class:neg={(it.bestWpa ?? 0) < 0}>{pp(it.bestWpa)}</span>
                </span>
                <span class="n">{it.bestItemName} · n={it.bestGames}</span>
              {/if}
            </div>
          </li>
        {/each}
      </ul>
      <Info text="WPA in percentage points of win probability for that slot · right = best option" />
    {:else}
      <div class="muted">No completed items recorded.</div>
    {/if}
  </Panel>

  <Panel title="Focus points">
    {#if focus}
      <ul class="focus">
        {#each focus as f, i (i)}<li>{f}</li>{/each}
      </ul>
      <div class="n">Claude Haiku · from the numbers above only</div>
    {:else}
      <button class="primary" onclick={summarize} disabled={focusBusy}>{focusBusy ? "Asking Haiku…" : "Summarize with Haiku"}</button>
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
      <ul class="rows list">
        {#each games as l (l.matchId)}
          <li><button class="row game" class:win={l.win} class:loss={!l.win} onclick={() => open(l.matchId)}>
            <span class="champs">
              {#each l.players as p (p.owner)}<ChampIcon id={p.championId} size={l.players.length > 1 ? 32 : 40} />{/each}
            </span>
            <div>
              <div class="name"><span class="res">{l.win ? "Win" : "Loss"}</span> · {l.players.map((p) => p.championName).join(" + ")}</div>
              <div class="sub num">{l.players.map((p) => `${p.kills}/${p.deaths}/${p.assists}`).join(" · ")} · {ago(l.startTs)}</div>
            </div>
            <div class="end" title="draft predicted">
              <span class="num pre">{pct(l.pPre)}</span>
              <span class="n">draft</span>
            </div>
          </button></li>
        {/each}
      </ul>
    {/if}
    {#if info?.available}
      <div class="n foot">{info.games} games · last {info.reviewDays} days · data built {ago(info.builtTs * 1000)}{info.error ? ` · ${info.error}` : ""}</div>
    {/if}
  </Panel>
{/if}

<style>
  .status {
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: 0 var(--s1) var(--s3);
  }
  .res {
    font-weight: 700;
  }
  .status .res {
    font-size: var(--fs-lg);
  }
  .win .res,
  .res.win,
  .value.win {
    color: var(--good);
  }
  .loss .res,
  .res.loss,
  .value.loss {
    color: var(--enemy);
  }
  .tile .label {
    white-space: nowrap;
  }
  .players {
    margin-top: var(--s2);
  }
  .kda {
    font-weight: 600;
  }
  svg {
    width: 100%;
    height: auto;
    display: block;
    margin-bottom: var(--s1);
  }
  svg path {
    fill: none;
    stroke: var(--gold);
    stroke-width: 2;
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
    font-size: 10px;
  }
  .swings {
    margin-top: var(--s2);
  }
  .minute {
    font-weight: 700;
    min-width: 2.5em;
  }
  .item {
    grid-template-columns: 64px minmax(0, 1fr) auto;
  }
  .slot {
    display: flex;
    flex-direction: column;
    font-weight: 600;
    font-size: var(--fs-sm);
    line-height: 1.3;
  }
  .pair {
    display: flex;
    align-items: center;
    gap: var(--s2);
    min-width: 0;
  }
  .choice {
    min-width: 0;
  }
  .choice .name {
    font-size: var(--fs-sm);
  }
  .best-col {
    max-width: 120px;
  }
  .best-col .n {
    white-space: normal;
    text-align: right;
  }
  .alt {
    display: flex;
    align-items: center;
    gap: var(--s1);
  }
  .alt .val {
    font-size: var(--fs-md);
  }
  .best {
    color: var(--good);
    font-weight: 700;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list .game {
    width: 100%;
    background: transparent;
    border: none;
    border-radius: 8px;
    padding: var(--s2);
    font: inherit;
    font-weight: 400;
    text-align: left;
    cursor: pointer;
  }
  .list .game:hover,
  .list .game:focus {
    background: color-mix(in srgb, var(--gold) 8%, transparent);
    outline: none;
  }
  .champs {
    display: flex;
    gap: 2px;
    width: 66px;
  }
  .game.win {
    box-shadow: inset 3px 0 0 var(--good);
  }
  .game.loss {
    box-shadow: inset 3px 0 0 var(--enemy);
  }
  .pre {
    font-size: var(--fs-lg);
    font-weight: 700;
  }
  .focus {
    margin: 0 0 var(--s2);
    padding-left: var(--s4);
  }
  .focus li {
    margin-bottom: var(--s2);
  }
  .note {
    margin-top: var(--s2);
  }
</style>
