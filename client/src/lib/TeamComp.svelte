<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { CompLine, CompRead, TeamCompView } from "./types";
  import { compRead, champName } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";
  import Highlight from "./Highlight.svelte";

  /** `trigger` changes when the champions in the draft change; the Haiku read refreshes after a pause. */
  let { comp, trigger }: { comp: CompRead; trigger: string } = $props();

  let lines = $state<CompLine[]>([]);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let seq = 0;

  $effect(() => {
    const t = trigger;
    if (!t) return;
    const my = ++seq;
    const timer = setTimeout(async () => {
      loading = true;
      error = null;
      try {
        const r = await compRead();
        if (my !== seq) return;
        lines = r.lines;
        error = r.error;
      } catch (e) {
        if (my === seq) error = String(e);
      } finally {
        if (my === seq) loading = false;
      }
    }, 1500);
    return () => clearTimeout(timer);
  });

  const ourNames = $derived(comp.ours.members.map((m) => champName(m.championId)));
  const theirNames = $derived(comp.theirs.members.map((m) => champName(m.championId)));
  const ROLE: Record<string, string> = { TOP: "Top", JUNGLE: "Jgl", MIDDLE: "Mid", BOTTOM: "Bot", UTILITY: "Sup" };
  const sgn = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;
  // Five pips per side; filled ones carry a class (ad/ap/mixed/on), the rest stay empty.
  const pips = (fill: [string, number][]) => {
    const out: string[] = [];
    for (const [cls, n] of fill) for (let i = 0; i < n; i++) out.push(cls);
    while (out.length < 5) out.push("");
    return out.slice(0, 5);
  };
  const dmg = (t: TeamCompView) => pips([["ad", t.ad], ["ap", t.ap], ["mixed", t.mixed]]);
  const ROWS: { label: string; tip: string; get: (t: TeamCompView) => string[] }[] = [
    { label: "Damage", tip: "AD, AP and mixed damage dealers", get: dmg },
    { label: "Frontline", tip: "Champions that soak a big share of damage", get: (t) => pips([["on", t.frontline]]) },
    { label: "Ranged", tip: "Ranged champions (attack range 300+)", get: (t) => pips([["on", t.ranged]]) },
  ];
</script>

{#snippet bar(cells: string[], mirror: boolean)}
  <span class="pips" class:mirror>{#each cells as c, i (i)}<i class={c}></i>{/each}</span>
{/snippet}

{#snippet members(t: TeamCompView, mirror: boolean)}
  <ul class="mem" class:mirror>
    {#each t.members as m (m.championId)}
      <li title="{ROLE[m.role] ?? m.role} · {m.dmgClass}{m.frontline ? ' · frontline' : ''}{m.ranged ? ' · ranged' : ''} · scaling {sgn(m.scalingPp)} pp">
        <ChampIcon id={m.championId} size={30} />
        <span class="dc {m.dmgClass.toLowerCase()}">{m.dmgClass}</span>
      </li>
    {/each}
    {#each t.openRoles as r (r)}
      <li class="open" title="Open: {ROLE[r] ?? r}"><span class="slot"><RoleIcon role={r} size={16} /></span><span class="dc">open</span></li>
    {/each}
  </ul>
{/snippet}

<Panel title="Team comp">
  {#snippet aside()}
    {#if comp.needs.length}<span class="needs">We need {comp.needs.join(", ")}</span>{/if}
  {/snippet}
  <div class="vs">
    <div class="head ours">Your team</div>
    <div></div>
    <div class="head theirs">Enemy team</div>

    {@render members(comp.ours, true)}
    <div></div>
    {@render members(comp.theirs, false)}

    {#each ROWS as r (r.label)}
      {@render bar(r.get(comp.ours), true)}
      <div class="lbl" title={r.tip}>{r.label}</div>
      {@render bar(r.get(comp.theirs), false)}
    {/each}

    <span class="num sc ours" class:neg={comp.ours.scalingPp < 0}>{comp.ours.members.length ? sgn(comp.ours.scalingPp) : "–"}</span>
    <div class="lbl" title="Average win rate in long games minus short games, pp">Scaling</div>
    <span class="num sc" class:neg={comp.theirs.scalingPp < 0}>{comp.theirs.members.length ? sgn(comp.theirs.scalingPp) : "–"}</span>
  </div>

  {#if comp.notes.length}
    <ul class="notes">
      {#each comp.notes as n, i (i)}<li><Highlight text={n} ours={ourNames} theirs={theirNames} /></li>{/each}
    </ul>
  {/if}
  {#if lines.length}
    <dl class="read" class:stale={loading}>
      {#each lines as l, i (i)}
        {#if l.label}<dt>{l.label}</dt>{/if}
        <dd class:full={!l.label}><Highlight text={l.text} ours={ourNames} theirs={theirNames} /></dd>
      {/each}
    </dl>
  {/if}
  {#if loading}
    <div class="muted">{lines.length ? "Updating the comp read…" : "Haiku is reading both comps…"}</div>
  {:else if error}
    <div class="muted">{error}</div>
  {/if}
  <Info text="Counts and scaling come from this patch's games. Comp effects are measured on top of champion strength; the written read is by Claude Haiku." />
</Panel>

<style>
  .vs {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    gap: 6px var(--s4);
  }
  .head {
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .head.ours {
    text-align: right;
    color: var(--ally);
  }
  .head.theirs {
    color: var(--enemy);
  }
  .lbl {
    font-size: var(--fs-xs);
    color: var(--muted);
    text-align: center;
    min-width: 64px;
  }
  .mem {
    list-style: none;
    margin: 0 0 var(--s2);
    padding: 0;
    display: flex;
    gap: 4px;
  }
  .mem.mirror {
    flex-direction: row-reverse;
  }
  .mem li {
    display: flex;
    flex-direction: column;
    align-items: center;
    width: 32px;
  }
  .slot {
    width: 30px;
    height: 30px;
    border: 1px dashed var(--line);
    border-radius: 6px;
    display: grid;
    place-items: center;
    font-size: 10px;
    color: var(--muted);
  }
  .dc {
    font-size: 10px;
    color: var(--muted);
    line-height: 1.4;
  }
  .dc.ad {
    color: var(--ad);
  }
  .dc.ap {
    color: var(--ap);
  }
  .dc.mixed {
    color: var(--mixed);
  }
  .pips {
    display: flex;
    gap: 3px;
  }
  .pips.mirror {
    flex-direction: row-reverse;
  }
  .pips i {
    flex: 1;
    max-width: 30px;
    height: 8px;
    border-radius: 2px;
    background: var(--panel-2);
  }
  .pips i.on {
    background: var(--text);
    opacity: 0.75;
  }
  .pips i.ad {
    background: var(--ad);
  }
  .pips i.ap {
    background: var(--ap);
  }
  .pips i.mixed {
    background: var(--mixed);
  }
  .sc {
    font-size: var(--fs-md);
    color: var(--good);
  }
  .sc.ours {
    text-align: right;
  }
  .sc.neg {
    color: var(--enemy);
  }
  .needs {
    color: var(--gold);
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .notes {
    margin: var(--s4) 0 0;
    padding-left: 1.1em;
    display: grid;
    gap: 4px;
    font-size: var(--fs-sm);
  }
  .read {
    margin: var(--s4) 0 0;
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px var(--s3);
    font-size: var(--fs-sm);
  }
  .read dt {
    font-weight: 600;
    color: var(--gold);
  }
  .read dd {
    margin: 0;
    line-height: 1.45;
  }
  .read dd.full {
    grid-column: 1 / -1;
  }
  .stale {
    opacity: 0.6;
  }
  .foot {
    margin-top: var(--s3);
  }
</style>
