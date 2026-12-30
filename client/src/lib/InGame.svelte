<script lang="ts">
  import { onMount, untrack } from "svelte";
  import type { GamePlan as Plan, LiveAdvice, LiveGameView, LivePlayerView, MatchupReport, PostGame, ReviewListItem } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import GameIcon from "./GameIcon.svelte";
  import BuildKey from "./BuildKey.svelte";
  import BuildPath from "./BuildPath.svelte";
  import GamePlan from "./GamePlan.svelte";
  import { dismissLastGame, gamePlan, itemIconUrl, keepPlan, lastPlan, liveTips, matchupNav, matchupReport, onReviewChanged, reviewList, store } from "./backend.svelte";

  // `ended` turns this into the post-game screen: final scoreboard, how the win chance
  // moved, the game plan, and a link to the full review once the plant has the match.
  let { game, advice, ended = null, onReview }: {
    game: LiveGameView;
    advice: LiveAdvice | null;
    ended?: PostGame | null;
    onReview?: (matchId: string) => void;
  } = $props();

  let reviewed = $state<ReviewListItem | null>(null);
  async function findReview() {
    const e = ended;
    if (!e) return;
    const list = await reviewList(10).catch(() => []);
    // By match id when the client gave it, else by end time (within 10 minutes).
    reviewed = list.find((l) => l.matchId === e.matchId)
      ?? (e.matchId ? undefined : list.find((l) => Math.abs(l.startTs + l.durationS * 1000 - e.endedAt) < 600_000))
      ?? null;
  }
  onMount(() => {
    if (!ended) return;
    findReview();
    return onReviewChanged(findReview);
  });
  const isMock = $derived(store.snap.bundle?.isMock ?? true);

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const s = Math.floor(t % 60);
    return `${m}:${String(s).padStart(2, "0")}`;
  };
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;

  // Sparkline: x = game minute (at least 10 min wide), y = win probability 0..1.
  const W = 300;
  const H = 56;
  const trendPath = $derived.by(() => {
    const t = advice?.trend ?? [];
    if (t.length < 2) return "";
    const x0 = t[0][0];
    const span = Math.max(10, t[t.length - 1][0] - x0);
    return t
      .map(([m, p], i) => `${i ? "L" : "M"}${(((m - x0) / span) * W).toFixed(1)},${((1 - p) * H).toFixed(1)}`)
      .join(" ");
  });
  // The game plan from champ select, if it was for the champion I'm playing (and recent).
  const plan = $derived.by(() => {
    const r = lastPlan.result;
    const me = game.allies.find((p) => p.isMe);
    if (!r || !me || !game.onRift || Date.now() - lastPlan.at > 3 * 3600_000) return null;
    return r.champion.toLowerCase() === me.championName.toLowerCase() ? r : null;
  });
  // The plan per phase, and tips written for the final lanes: once per game, while it loads. Later
  // (SmartLoL opened mid-game) only when there are no tips yet.
  const TIPS_UNTIL_S = 180;
  const roster = $derived(ended || !game.onRift ? "" : [...game.allies, ...game.enemies].map((p) => `${p.championName}/${p.position}`).join("|"));
  let phases = $state<Plan | null>(null);
  let writing = $state(false);
  $effect(() => {
    const key = roster;
    phases = null;
    if (!key) return;
    gamePlan().then((p) => { if (key === roster) phases = p; }).catch(() => {});
    if (untrack(() => plan && game.gameTime > TIPS_UNTIL_S)) return;
    writing = true;
    liveTips()
      .then((r) => { if (key === roster && r.tips.length) keepPlan(r); })
      .catch(() => {})
      .finally(() => { if (key === roster) writing = false; });
  });
  const winPct = $derived(advice?.winProb != null ? Math.round(advice.winProb * 100) : null);

  // My lane matchup (champions only): my champion vs the enemy in my position.
  const norm = (n: string) => n.toLowerCase().replace(/[^a-z]/g, "");
  const champId = (name: string) => {
    const k = norm(name);
    const hit = Object.entries(store.champions).find(([, n]) => norm(n) === k);
    return hit ? Number(hit[0]) : 0;
  };
  const lane = $derived.by(() => {
    const me = game.allies.find((p) => p.isMe);
    if (!me?.position || !game.onRift) return null;
    const foe = game.enemies.find((p) => p.position === me.position);
    const t = { role: me.position, me: champId(me.championName), enemy: foe ? champId(foe.championName) : 0 };
    return t.me && t.enemy ? t : null;
  });
  const laneKey = $derived(lane ? `${lane.role}|${lane.me}|${lane.enemy}` : "");
  let mu = $state<MatchupReport | null>(null);
  $effect(() => {
    // Only when the lane itself changes, not on every update of the game.
    const key = laneKey;
    mu = null;
    const t = untrack(() => lane);
    if (ended || !key || !t) return;
    matchupReport(t).then((r) => { if (key === laneKey) mu = r; }).catch(() => {});
  });
  const gold = (x: number) => `${x >= 0 ? "+" : ""}${Math.round(x)}`;
</script>

{#snippet team(players: LivePlayerView[], label: string)}
  <h3>{label}</h3>
  <ul class="rows">
    {#each players as p, i (i)}
      <li class="row player" class:mine={p.isMe} class:mate={p.isDuo}>
        <ChampIcon name={p.championName} size={36} />
        <div>
          <div class="name">
            {p.championName}<span class="n lvl">lvl {p.level}</span>
            {#if p.isMe}<span class="chip me">you</span>{:else if p.isDuo}<span class="chip duo">duo</span>{/if}
          </div>
          {#if p.riotId && !p.isMe}<div class="n who" title={p.riotId}>{p.riotId.split("#")[0]}</div>{/if}
          <div class="icons items">
            {#each p.items as it, j (j)}<GameIcon src={itemIconUrl(it.itemID)} size={20} title={it.displayName} />{/each}
          </div>
        </div>
        <div class="end">
          <span class="num kda">{p.kills}/{p.deaths}/{p.assists}</span>
          <span class="n">{p.cs} cs</span>
        </div>
      </li>
    {/each}
  </ul>
{/snippet}

{#if ended}
  <div class="status">
    <span class="result" class:win={ended.win === true} class:loss={ended.win === false}>
      {ended.win === true ? "Victory" : ended.win === false ? "Defeat" : "Game over"}
    </span>
    <span class="clock num">{clock(game.gameTime)}</span>
    <span class="muted">{game.gameMode}</span>
    <span class="acts">
      {#if reviewed && onReview}
        <button class="primary" onclick={() => onReview(reviewed!.matchId)}>Review</button>
      {:else if game.onRift}
        <span class="n">Review as soon as the League client has the game</span>
      {/if}
      <button onclick={dismissLastGame}>Close</button>
    </span>
  </div>
{:else}
  <div class="status">
    <span class="clock num">{clock(game.gameTime)}</span>
    <span class="muted">{game.gameMode}</span>
    {#if winPct != null}<span class="n wpmini" title="your team's win chance, in-game model">win <b class:ahead={winPct >= 50} class:behind={winPct < 50}>{winPct}%</b></span>{/if}
    <span class="gold num">{Math.floor(game.myGold)} g</span>
  </div>
{/if}

{#if ended && game.onRift}
<Panel title="How your win chance moved" placeholder={isMock}>
  {#if winPct != null}
    <div class="wp">
      <span class="big num" class:ahead={winPct >= 50} class:behind={winPct < 50}>{winPct}%</span>
      <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-label="win probability trend">
        <line x1="0" x2={W} y1={H / 2} y2={H / 2} class="mid" />
        {#if trendPath}<path d={trendPath} />{/if}
      </svg>
    </div>
    <div class="n">{ended ? "your team · last reading before the end" : "your team · in-game model, updates every few seconds"}</div>
  {:else}
    <div class="muted">Needs a bundle with the in-game model.</div>
  {/if}
</Panel>
{/if}

{#if !ended && game.onRift}
<GamePlan {game} plan={phases} tips={plan} build={advice?.build ?? null} loading={writing} />
{/if}

{#if !ended && !game.onRift}
<Panel title="Build" owner="me">
  <div class="muted">Builds and win chances come from Summoner's Rift games, so there are none for this mode.</div>
</Panel>
{:else if !ended && advice?.build}
<Panel title="Build" owner="me" placeholder={isMock} highlight={game.iAmDead}>
  {#snippet aside()}<BuildKey path={advice.build} />{/snippet}
  <BuildPath path={advice.build} gold={game.myGold} />
</Panel>
{:else if !ended}
<Panel title="Next items" owner="me" placeholder={isMock} highlight={game.iAmDead}>
  {#if advice?.nextItems.length}
    <ol class="rows">
      {#each advice.nextItems as it, i (i)}
        <li class="row">
          <GameIcon src={itemIconUrl(it.itemId)} size={40} title={it.itemName} />
          <div>
            <div class="name">{it.itemName}{#if it.slot === 0}<span class="chip">boots</span>{/if}</div>
            <div class="sub">{it.reason}</div>
          </div>
          <div class="end">
            <span class="val" class:neg={it.wpa < 0}>{pct(it.wpa)}</span>
            <span class="n">±{it.wpaSe.toFixed(1)} · n={it.sampleSize}</span>
          </div>
        </li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestion yet.</div>
  {/if}
</Panel>
{/if}

{#if !ended && lane}
<Panel title="Matchup" owner="me">
  {#snippet aside()}<button class="link" onclick={() => (matchupNav.target = lane)}>details</button>{/snippet}
  <div class="mu">
    <ChampIcon id={lane.me} size={30} /><span class="vs">vs</span><ChampIcon id={lane.enemy} size={30} />
    {#if mu}
      <div class="mu-stats">
        {#if mu.winChance != null}<span><b class:ahead={mu.winChance >= 0.5} class:behind={mu.winChance < 0.5}>{Math.round(mu.winChance * 100)}%</b> <span class="n">lane win chance</span></span>{/if}
        {#if mu.forecast}<span><b class:ahead={mu.forecast.gd15 >= 0} class:behind={mu.forecast.gd15 < 0}>{gold(mu.forecast.gd15)} g</b> <span class="n">at 15 (ahead {Math.round(mu.forecast.ahead15 * 100)}%)</span></span>{/if}
        {#if mu.record.games}<span><b>{mu.record.wins}–{mu.record.games - mu.record.wins}</b> <span class="n">your record</span></span>{/if}
      </div>
    {/if}
  </div>
  {#if mu?.note}<div class="n">{mu.note}</div>{/if}
</Panel>
{/if}

{#if ended && plan}
  <Panel title="Game plan">
    {#snippet aside()}<span class="n">from champ select</span>{/snippet}
    <ul class="plan">
      {#each plan.tips as t, i (i)}
        <li>{#if t.topic}<span class="topic">{t.topic}</span>{/if}<span>{t.text}</span></li>
      {/each}
    </ul>
  </Panel>
{/if}

{#if !ended && game.onRift && advice?.focus.length}
<Panel title="Focus" owner="me">
  {#each advice.focus as f, i (i)}<p class="focus">{f}</p>{/each}
</Panel>
{/if}

{#if ended || !game.onRift}
<Panel title="Scoreboard">
  {@render team(game.allies, "Allies")}
  {@render team(game.enemies, "Enemies")}
</Panel>
{/if}

<style>
  .wpmini b {
    font-size: var(--fs-md);
  }
  .ahead {
    color: var(--ally, #5fb3e5);
  }
  .behind {
    color: var(--enemy);
  }
  .mu {
    display: flex;
    align-items: center;
    gap: var(--s2);
    flex-wrap: wrap;
  }
  .mu .vs {
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .mu-stats {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2) var(--s4);
    margin-left: var(--s2);
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    color: var(--muted);
    text-decoration: underline;
    cursor: pointer;
    font-size: var(--fs-xs);
  }
  .plan {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: var(--s3);
  }
  .plan li {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr);
    gap: var(--s2);
    font-size: var(--fs-md);
    line-height: 1.45;
  }
  .plan .topic {
    color: var(--gold);
    font-weight: 600;
  }
  .status {
    display: flex;
    align-items: baseline;
    gap: var(--s3);
    padding: var(--s1) var(--s1) var(--s3);
  }
  .result {
    font-size: var(--fs-xl);
    font-weight: 800;
  }
  .result.win {
    color: var(--good);
  }
  .result.loss {
    color: var(--enemy);
  }
  .acts {
    margin-left: auto;
    display: flex;
    gap: var(--s2);
    align-items: center;
  }
  .clock {
    font-size: var(--fs-xl);
    font-weight: 700;
  }
  .gold {
    margin-left: auto;
    font-size: var(--fs-lg);
    font-weight: 700;
    color: var(--gold);
  }
  h3:first-child {
    margin-top: 0;
  }
  .player {
    padding: 6px var(--s1);
  }
  .player.mine {
    background: color-mix(in srgb, var(--me) 12%, transparent);
    border-radius: 8px;
  }
  .player.mate {
    background: color-mix(in srgb, var(--duo) 12%, transparent);
    border-radius: 8px;
  }
  .lvl {
    margin-left: var(--s2);
    font-weight: 400;
  }
  .who {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .items {
    margin-top: 2px;
    min-height: 20px;
    gap: 2px;
  }
  .kda {
    font-weight: 600;
  }
  .wp {
    display: flex;
    align-items: center;
    gap: var(--s4);
    margin-bottom: var(--s1);
  }
  .big {
    font-size: var(--fs-xxl);
    font-weight: 800;
    min-width: 3em;
  }
  .big.ahead {
    color: var(--good);
  }
  .big.behind {
    color: var(--enemy);
  }
  svg {
    flex: 1;
    height: 56px;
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
    stroke-width: 2;
    vector-effect: non-scaling-stroke;
  }
  .focus {
    font-size: var(--fs-md);
  }
  .focus:last-child {
    margin: 0;
  }
</style>
