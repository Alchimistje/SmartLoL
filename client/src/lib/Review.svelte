<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import { onMount } from "svelte";
  import type { ReviewGame } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import { itemIconUrl, onReviewChanged, reviewGame, reviewSummary } from "./backend.svelte";

  // One reviewed game; the list of games lives on Home.
  let { matchId, onback }: { matchId: string; onback: () => void } = $props();

  let game = $state<ReviewGame | null>(null);
  let missing = $state(false);
  let focus = $state<string[] | null>(null);
  let focusNote = $state("");
  let focusBusy = $state(false);

  async function load() {
    const g = await reviewGame(matchId).catch(() => null);
    // New data without this game (it aged out while open): keep what's on screen.
    if (g) game = g;
    missing = !game;
  }
  onMount(() => {
    load();
    // The plant's version, with items, follows a game reviewed right after it ended.
    return onReviewChanged(load);
  });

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

  // My own answers per lost moment, kept on this PC: noticing the pattern matters more than the score.
  const MARKS = "review.marks";
  const QUESTIONS = ["Could have played it better", "Should have been there"];
  type Marks = Record<string, Record<string, boolean[]>>;
  const readMarks = (): Marks => {
    try {
      return JSON.parse(localStorage.getItem(MARKS) ?? "{}") ?? {};
    } catch {
      return {};
    }
  };
  let marks = $state<Marks>(readMarks());
  const marked = (minute: number, q: number) => !!marks[matchId]?.[minute]?.[q];
  function toggleMark(minute: number, q: number) {
    const all = readMarks();
    const row = [...(all[matchId]?.[minute] ?? [false, false])];
    row[q] = !row[q];
    all[matchId] = { ...all[matchId], [minute]: row };
    marks = all;
    try {
      localStorage.setItem(MARKS, JSON.stringify(all));
    } catch {
      /* storage full: the marks hold until the app closes */
    }
  }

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
    <button onclick={onback}>← Home</button>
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
          <li class="row" class:turn={s.minute === g.turn}>
            <span class="minute num">{s.minute}′</span>
            <div>
              {#if s.minute === g.turn}<div class="start">Start here: the first moment it went wrong</div>{/if}
              <div>kills {s.killsUs}–{s.killsThem}</div>
              {#if s.objectives.length}<div class="sub">{objText(s)}</div>{/if}
              {#if s.delta < 0}
                <div class="ask">
                  {#each QUESTIONS as q, i (i)}
                    <button class:on={marked(s.minute, i)} aria-pressed={marked(s.minute, i)} onclick={() => toggleMark(s.minute, i)}>{q}</button>
                  {/each}
                </div>
              {/if}
            </div>
            <div class="end"><span class="val" class:neg={s.delta < 0}>{pp(s.delta)}</span><span class="n">pp</span></div>
          </li>
        {/each}
      </ul>
    {/if}
  </Panel>

  <Panel title="Items vs best by WPA">
    {#if g.instant}
      <div class="muted">Your items and their WPA show up here once the plant has this game.</div>
    {:else if g.items.length}
      <ul class="rows">
        {#each g.items as it, i (i)}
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
{:else if !missing}
  <p class="muted">Loading…</p>
{:else}
  <div class="status"><button onclick={onback}>← Home</button></div>
  <p class="muted">This game is not in the review data (yet).</p>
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
  .res.win,
  .value.win {
    color: var(--good);
  }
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
    max-width: 640px;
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
  .turn {
    margin: 0 calc(-1 * var(--s2));
    padding-inline: var(--s2);
    background: var(--panel-2);
    border-radius: 8px;
  }
  .start {
    font-weight: 700;
    color: var(--gold);
  }
  .ask {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1);
    margin-top: var(--s1);
  }
  .ask button {
    padding: 1px var(--s2);
    font-size: var(--fs-xs);
    font-weight: 400;
    color: var(--muted);
    background: transparent;
  }
  .ask button.on {
    color: var(--text);
    border-color: var(--gold);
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
