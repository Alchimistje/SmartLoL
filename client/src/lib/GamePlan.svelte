<script lang="ts">
  // What to do in this phase of the game: the stance the matchup allows, what to go back for, and
  // the tips for it. The plan comes from champions and lanes only (Rust `plan.rs`); from the running
  // game this uses the clock, to open the right phase, and my own next purchase from the build.
  import type { BuildPath, GamePlan, LiveGameView, TipsResult } from "./types";
  import { itemIconUrl, pickedBranch } from "./backend.svelte";
  import GameIcon from "./GameIcon.svelte";
  import Info from "./Info.svelte";
  import Panel from "./Panel.svelte";

  let { game, plan, tips, build, loading = false }: {
    game: LiveGameView;
    plan: GamePlan | null;
    tips: TipsResult | null;
    build: BuildPath | null;
    loading?: boolean;
  } = $props();

  const minute = $derived(game.gameTime / 60);
  const phases = $derived(plan?.phases ?? []);
  const now = $derived(phases.filter((p) => minute >= p.from).at(-1) ?? phases[0]);
  // A phase I clicked stays open until the game moves on to the next one.
  let looking = $state<{ key: string; during: string } | null>(null);
  const shown = $derived((looking?.during === now?.key && phases.find((p) => p.key === looking?.key)) || now);
  const isNow = $derived(shown?.key === now?.key);

  const all = $derived(tips?.tips ?? []);
  const forPhase = $derived(all.filter((t) => t.phase && t.phase === shown?.key));
  // Tips for the whole game (or written before phases existed) stay below those of the phase.
  const always = $derived(all.filter((t) => !t.phase || !phases.some((p) => p.key === t.phase)));

  /** More gold than this is not one back. */
  const ONE_BACK = 1500;
  const g = (x: number) => Math.round(x).toLocaleString("en-US");
  /** My next purchase: the first back, then whatever finishes the current item. */
  const buy = $derived.by(() => {
    const branch = build ? (pickedBranch(build) ?? build.branches[0]) : undefined;
    const steps = branch?.steps ?? build?.steps ?? [];
    const cur = steps.find((s) => s.status === "current");
    if (!cur || cur.kind === "start") {
      const f = plan?.firstBack;
      return f && (!cur || minute < 4) ? { ids: f.itemIds, name: f.name, need: f.gold } : null;
    }
    if (cur.kind === "back") {
      const o = cur.options.find((x) => x.itemId === cur.target) ?? cur.options.reduce((a, b) => (b.wpa > a.wpa ? b : a), cur.options[0]);
      return o ? { ids: [o.itemId, ...o.extraIds], name: o.itemName, need: o.gold } : null;
    }
    const o = cur.options.find((x) => x.itemId === cur.target) ?? cur.options[0];
    if (!o) return null;
    const left = cur.goldLeft || o.gold;
    // Nobody saves 2,600 for one back: first the biggest part still missing.
    const part = left > ONE_BACK ? cur.components.filter((c) => !c.owned && c.gold < left).sort((a, b) => b.gold - a.gold)[0] : undefined;
    return part
      ? { ids: [part.itemId, o.itemId], name: `part of ${o.itemName}`, need: part.gold }
      : { ids: [o.itemId], name: `finishes ${o.itemName}`, need: left };
  });
  const enough = $derived(!!buy && game.myGold >= buy.need);

  const objectives = $derived(
    (plan?.objectives ?? []).filter((o) => shown && o.at > shown.from && (!shown.to || o.backBy <= shown.to) && minute < o.at),
  );
  const min = (x: number) => `${Math.round(x)}`;
  const spike = $derived.by(() => {
    const s = plan?.spike;
    if (!s?.minute || !shown || s.minute < shown.from || (shown.to && s.minute >= shown.to)) return null;
    if (build?.steps.find((x) => x.kind === "item1")?.status === "done") return null;
    return s;
  });
</script>

<Panel title="Game plan" owner="me">
  {#snippet aside()}
    {#if plan?.against.length}<span class="n">vs {plan.against.join(" + ")}</span>{/if}
    <Info text="From this patch's games with these champions and lanes, fixed when the game loads. It doesn't react to how the game is going. Objective times are the first spawns." />
  {/snippet}

  {#if shown}
    <div class="strip" role="tablist" aria-label="Phases of the game">
      {#each phases as p (p.key)}
        <button role="tab" class={p.tone} class:now={p.key === now?.key} class:past={!!p.to && minute >= p.to} aria-selected={p.key === shown.key}
          title="{p.label}: {p.why}" onclick={() => (looking = now && p.key !== now.key ? { key: p.key, during: now.key } : null)}>
          <span class="t num">{p.to ? `${p.from}–${p.to}` : `${p.from}+`}</span>
          <span class="s">{p.stance}</span>
        </button>
      {/each}
    </div>

    <div class="head">
      <span class="stance {shown.tone}">{shown.stance}</span>
      <span class="when">{shown.label}{#if !isNow}<button class="link" onclick={() => (looking = null)}>back to now</button>{/if}</span>
    </div>
    <p class="why">{shown.why}</p>
  {/if}

  {#if (isNow && buy) || spike || objectives.length}
    <ul class="backs">
      {#if isNow && buy}
        <li>
          <span class="ico">{#each buy.ids.slice(0, 3) as id, i (i)}<GameIcon src={itemIconUrl(id)} size={24} title={buy.name} />{/each}</span>
          <span><b>Back with {g(buy.need)} g</b> <span class="muted">{buy.name}</span></span>
          <span class="end num" class:ok={enough}>{enough ? "✓ enough" : `${g(buy.need - game.myGold)} to go`}</span>
        </li>
      {/if}
      {#each objectives as o (o.name)}
        <li>
          <span class="ico"><span class="pit" aria-hidden="true"></span></span>
          <span><b>{o.name} at {o.at}:00</b> <span class="muted">shop before it, not after</span></span>
          <span class="end num">back by {o.backBy}:00</span>
        </li>
      {/each}
      {#if spike}
        <li>
          <span class="ico"><GameIcon src={itemIconUrl(spike.itemId)} size={24} title={spike.itemName} /></span>
          <span><b>1st item spike</b> <span class="muted">{spike.itemName}</span></span>
          <span class="end num">usually {min(spike.minute!)} min{#if spike.enemyMinute}, theirs {min(spike.enemyMinute)}{/if}</span>
        </li>
      {/if}
    </ul>
  {/if}

  {#if forPhase.length || always.length}
    <ul class="tips">
      {#each [...forPhase, ...always] as t, i (i)}
        <li class:side={!t.phase}>{#if t.topic}<span class="topic">{t.topic}</span>{/if}<span>{t.text}</span></li>
      {/each}
    </ul>
  {:else if loading}
    <p class="muted">Writing the tips for this draft…</p>
  {/if}
  {#if !shown && !all.length && !loading}<p class="muted">No plan: the statistics don't know this lane yet.</p>{/if}
</Panel>

<style>
  .strip {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 3px;
    margin-bottom: var(--s3);
  }
  .strip button {
    --tone: var(--muted);
    display: grid;
    gap: 1px;
    justify-items: start;
    padding: 5px 6px 6px;
    border: 0;
    border-top: 3px solid color-mix(in srgb, var(--tone) 45%, transparent);
    border-radius: 0 0 5px 5px;
    background: transparent;
    color: var(--muted);
    text-align: left;
    cursor: pointer;
    min-width: 0;
  }
  .good {
    --tone: var(--good) !important;
  }
  .bad {
    --tone: var(--enemy) !important;
  }
  .even {
    --tone: var(--muted) !important;
  }
  .strip button.now {
    border-top-color: var(--tone);
  }
  .strip button[aria-selected="true"] {
    background: var(--panel-2);
    color: var(--text);
  }
  .strip button.past:not([aria-selected="true"]) {
    opacity: 0.5;
  }
  .strip button:focus-visible {
    outline: 2px solid var(--gold);
    outline-offset: 1px;
  }
  .strip .t {
    font-size: var(--fs-xs);
  }
  .strip .s {
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 1.2;
    overflow-wrap: anywhere;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--s3);
  }
  .stance {
    font-size: var(--fs-xxl);
    font-weight: 800;
    line-height: 1.1;
    color: var(--tone);
  }
  .stance.even {
    color: var(--text);
  }
  .when {
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .link {
    margin-left: var(--s2);
    padding: 0;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: var(--fs-sm);
    text-decoration: underline;
    cursor: pointer;
  }
  .why {
    margin: 2px 0 var(--s3);
    color: var(--muted);
    font-size: var(--fs-sm);
  }
  .backs,
  .tips {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .backs {
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    padding: var(--s1) 0;
    margin-bottom: var(--s3);
  }
  .backs li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--s2);
    padding: var(--s1) 0;
    font-size: var(--fs-sm);
    line-height: 1.3;
  }
  .ico {
    display: flex;
    gap: 2px;
    min-width: 24px;
    justify-content: center;
  }
  .pit {
    width: 10px;
    height: 10px;
    border: 2px solid var(--gold);
    transform: rotate(45deg);
  }
  .end {
    text-align: right;
    font-weight: 600;
    white-space: nowrap;
  }
  .end.ok {
    color: var(--good);
  }
  .tips {
    display: grid;
    gap: var(--s2);
  }
  .tips li {
    display: grid;
    grid-template-columns: 72px minmax(0, 1fr);
    gap: var(--s2);
    font-size: var(--fs-md);
    line-height: 1.4;
  }
  .tips li.side {
    font-size: var(--fs-sm);
    color: color-mix(in srgb, var(--text) 75%, transparent);
  }
  .topic {
    color: var(--gold);
    font-weight: 600;
  }
</style>
