<script lang="ts">
  import { untrack } from "svelte";
  import Info from "./Info.svelte";
  import type { CompLine, CompRead, EdgePart, TeamCompView } from "./types";
  import { LANES } from "./roles";
  import { compRead, champName, draftUi } from "./backend.svelte";
  import Panel from "./Panel.svelte";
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
    // Back from another screen with the same draft: this is still the right one.
    const seen = untrack(() => draftUi.comp);
    if (seen?.for === t) {
      lines = seen.lines;
      loading = false;
      error = null;
      return;
    }
    const timer = setTimeout(async () => {
      loading = true;
      error = null;
      try {
        const r = await compRead();
        if (my !== seq) return;
        if (r.lines.length) draftUi.comp = { for: t, lines: r.lines };
        // A failed update keeps the last read on screen, with the reason under it.
        if (r.lines.length || !r.error) lines = r.lines;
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
  // Who is behind each bar, on hover (the portraits themselves are in the strip above).
  type Member = TeamCompView["members"][number];
  const names = (t: TeamCompView, f: (m: Member) => boolean) => t.members.filter(f).map((m) => champName(m.championId)).join(", ") || "nobody";
  const dmgWho = (t: TeamCompView) =>
    [...new Set(t.members.map((m) => m.dmgClass))].map((c) => `${c}: ${names(t, (m) => m.dmgClass === c)}`).join("\n");
  /** The AI read opens with the win conditions and the main gap; the rest is one click away. */
  const LEAD = 3;
  let more = $state(false);
  const sgn = (x: number) => `${x >= 0 ? "+" : "−"}${Math.abs(x).toFixed(1)}`;

  // Ordered by how much each part usually decides (1.1M games); a bar grows towards the side it helps.
  const PART: Record<EdgePart["kind"], { label: string; tip: string }> = {
    champions: { label: "Champions", tip: "How strong the picked champions are this patch. Usually the biggest part of a draft." },
    lanes: { label: "Lanes", tip: "Each champion against its own lane opponent" },
    matchups: { label: "Other matchups", tip: "Each champion against the other four enemies" },
    synergy: { label: "Synergy", tip: "How well the champions on each side go together" },
    comp: { label: "Damage and range", tip: "No AP, short on AD, or too few or too many ranged champions" },
  };
  const CAP = 10; // points that fill half the bar
  const total = $derived(comp.edge.reduce((s, e) => s + e.pp, 0));
  const known = $derived(comp.ours.members.length > 0 && comp.theirs.members.length > 0);
  const at = (t: TeamCompView, l: string) => t.members.find((m) => m.role === l);
</script>

{#snippet strip(t: TeamCompView)}
  <span class="pips" title={t.members.length ? dmgWho(t) : undefined}>{#each LANES as l (l)}<i class={at(t, l)?.dmgClass.toLowerCase() ?? ""}></i>{/each}</span>
{/snippet}

<Panel title="Draft balance">
  {#snippet aside()}
    {#if known}<span class="total" class:neg={total < 0} title="All parts together, in win-chance points">{sgn(total)} {total < 0 ? "for them" : "for us"}</span>{/if}
    <Info text="Win-chance points from this patch's games, biggest usual cause first. Champion strength decides most, then the lanes. Having no frontline costs 0.2 points, so it isn't listed. The written read is by Claude Haiku." />
  {/snippet}
  <ul class="edge">
    {#each comp.edge as e (e.kind)}
      {@const w = (Math.min(Math.abs(e.pp), CAP) / CAP) * 50}
      <li title={PART[e.kind].tip}>
        <span class="lbl">{PART[e.kind].label}</span>
        <span class="track"><span class="fill" class:us={e.pp >= 0} style="width:{w}%; {e.pp >= 0 ? 'right:50%' : 'left:50%'}"></span></span>
        <span class="num pts" class:neg={e.pp < 0} class:zero={Math.abs(e.pp) < 0.05}>{Math.abs(e.pp) < 0.05 ? "0" : sgn(e.pp)}</span>
      </li>
    {/each}
  </ul>
  <div class="dmg">
    <span class="lbl">Damage type</span>
    {@render strip(comp.ours)}
    {@render strip(comp.theirs)}
    <span class="n key"><i class="ad"></i>AD <i class="ap"></i>AP</span>
  </div>

  {#if comp.notes.length}
    <ul class="notes">
      {#each comp.notes as n, i (i)}<li><Highlight text={n} ours={ourNames} theirs={theirNames} /></li>{/each}
    </ul>
  {/if}
  {#if lines.length}
    <dl class="read" class:stale={loading}>
      {#each more ? lines : lines.slice(0, LEAD) as l, i (i)}
        {#if l.label}<dt>{l.label}</dt>{/if}
        <dd class:full={!l.label}><Highlight text={l.text} ours={ourNames} theirs={theirNames} /></dd>
      {/each}
    </dl>
    {#if lines.length > LEAD}
      <button class="more" aria-expanded={more} onclick={() => (more = !more)}>{more ? "Show less" : `Show ${lines.length - LEAD} more`}</button>
    {/if}
  {/if}
  {#if loading}
    <div class="muted">{lines.length ? "Updating the comp read…" : "Haiku is reading both comps…"}</div>
  {:else if error}
    <div class="muted">{error}</div>
  {/if}
</Panel>

<style>
  .edge {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 7px;
  }
  .edge li,
  .dmg {
    display: grid;
    grid-template-columns: 112px minmax(0, 1fr) 40px;
    align-items: center;
    gap: var(--s3);
  }
  .lbl {
    font-size: var(--fs-sm);
    color: var(--muted);
  }
  /* The first two parts decide most drafts. */
  .edge li:nth-child(-n + 2) .lbl {
    color: var(--text);
  }
  .track {
    position: relative;
    height: 8px;
    border-radius: 2px;
    background: var(--panel-2);
  }
  .track::after {
    content: "";
    position: absolute;
    left: 50%;
    top: -2px;
    bottom: -2px;
    width: 1px;
    background: var(--muted);
  }
  .fill {
    position: absolute;
    top: 0;
    bottom: 0;
    background: var(--enemy);
    border-radius: 2px;
  }
  .fill.us {
    background: var(--ally);
  }
  .pts,
  .total {
    color: var(--ally);
    font-weight: 600;
    font-size: var(--fs-sm);
    text-align: right;
  }
  .pts.neg,
  .total.neg {
    color: var(--enemy);
  }
  .pts.zero {
    color: var(--muted);
    font-weight: 400;
  }
  .dmg {
    grid-template-columns: 112px minmax(0, 1fr) minmax(0, 1fr) auto;
    margin-top: var(--s3);
  }
  .pips {
    display: flex;
    gap: 3px;
  }
  .pips i,
  .key i {
    background: var(--panel-2);
  }
  .pips i {
    flex: 1;
    height: 8px;
    border-radius: 2px;
  }
  .key {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .key i {
    width: 8px;
    height: 8px;
    border-radius: 2px;
  }
  .key i.ap {
    margin-left: 4px;
  }
  .pips i.ad,
  .key i.ad {
    background: var(--ad);
  }
  .pips i.ap,
  .key i.ap {
    background: var(--ap);
  }
  .pips i.mixed {
    background: var(--mixed);
  }
  .notes {
    margin: var(--s3) 0 0;
    padding-left: 1.1em;
    display: grid;
    gap: 4px;
    font-size: var(--fs-sm);
  }
  .read {
    margin: var(--s3) 0 0;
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
  .more {
    margin-top: var(--s2);
    padding: 0;
    background: none;
    border: 0;
    color: var(--muted);
    font-size: var(--fs-xs);
  }
  .more:hover {
    color: var(--text);
  }
  .stale {
    opacity: 0.6;
  }
</style>
