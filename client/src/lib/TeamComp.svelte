<script lang="ts">
  import type { CompLine, CompRead, TeamCompView } from "./types";
  import { compRead } from "./backend.svelte";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";

  /** `trigger` changes when the champions in the draft change; the Haiku read refreshes after a pause. */
  let { comp, trigger, placeholder = false }: { comp: CompRead; trigger: string; placeholder?: boolean } = $props();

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

  const ROLE: Record<string, string> = { TOP: "Top", JUNGLE: "Jgl", MIDDLE: "Mid", BOTTOM: "Bot", UTILITY: "Sup" };
  const sgn = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;
</script>

{#snippet side(title: string, t: TeamCompView)}
  <div class="side">
    <div class="side-h">{title}</div>
    <div class="counts">
      <span class="c ad" title="AD damage">AD {t.ad}</span>
      <span class="c ap" title="AP damage">AP {t.ap}</span>
      {#if t.mixed}<span class="c mixed" title="Mixed damage">Mix {t.mixed}</span>{/if}
      <span class="c" title="Frontline: takes a big share of the team's damage">Front {t.frontline}</span>
      <span class="c" title="Ranged champions">Ranged {t.ranged}</span>
    </div>
    <ul class="members">
      {#each t.members as m (m.championId)}
        <li>
          <ChampIcon id={m.championId} size={26} />
          <span class="r">{ROLE[m.role] ?? m.role}</span>
          <span class="tag {m.dmgClass.toLowerCase()}">{m.dmgClass}</span>
          {#if m.frontline}<span class="tag">front</span>{/if}
          {#if m.ranged}<span class="tag">ranged</span>{/if}
          <span class="scal" class:neg={m.scalingPp < 0} title="Win rate in long games minus short games">{sgn(m.scalingPp)}</span>
        </li>
      {/each}
      {#each t.openRoles as r (r)}
        <li class="open"><span class="r">{ROLE[r] ?? r}</span><span class="n">open</span></li>
      {/each}
    </ul>
    {#if t.members.length}<div class="n">scaling avg {sgn(t.scalingPp)} pp</div>{/if}
  </div>
{/snippet}

<Panel title="Team comp" {placeholder}>
  {#snippet aside()}
    {#if comp.needs.length}<span class="needs">Needs: {comp.needs.join(", ")}</span>{/if}
  {/snippet}
  <div class="sides">
    {@render side("Your team", comp.ours)}
    {@render side("Enemy team", comp.theirs)}
  </div>
  {#if comp.notes.length}
    <ul class="notes">
      {#each comp.notes as n, i (i)}<li>{n}</li>{/each}
    </ul>
  {/if}
  {#if lines.length}
    <dl class="read" class:stale={loading}>
      {#each lines as l, i (i)}
        {#if l.label}<dt>{l.label}</dt>{/if}
        <dd class:full={!l.label}>{l.text}</dd>
      {/each}
    </dl>
  {/if}
  {#if loading}
    <div class="muted">{lines.length ? "Updating the comp read…" : "Haiku is reading both comps…"}</div>
  {:else if error}
    <div class="muted">{error}</div>
  {/if}
  <div class="n foot">counts and scaling from this patch's games · comp effects measured on top of champion strength · read by Claude Haiku</div>
</Panel>

<style>
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--s3);
  }
  .side-h {
    font-weight: 700;
    margin-bottom: var(--s1);
  }
  .counts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: var(--s2);
  }
  .c {
    font-size: var(--fs-sm);
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--line);
  }
  .c.ad,
  .tag.ad {
    color: #f0a35e;
  }
  .c.ap,
  .tag.ap {
    color: #7fb2ff;
  }
  .tag.mixed {
    color: #c9a6ff;
  }
  .members {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 3px;
  }
  .members li {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-sm);
  }
  .members li.open {
    opacity: 0.55;
    padding-left: 32px;
  }
  .r {
    width: 28px;
    color: var(--muted);
  }
  .tag {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--muted);
  }
  .scal {
    margin-left: auto;
    font-variant-numeric: tabular-nums;
    color: #6fd08c;
  }
  .scal.neg {
    color: #e07a7a;
  }
  .needs {
    color: var(--gold);
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .notes {
    margin: var(--s3) 0 0;
    padding-left: 1.1em;
    display: grid;
    gap: 4px;
  }
  .read {
    margin: var(--s3) 0 0;
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 6px var(--s3);
  }
  .read dt {
    font-weight: 700;
    color: var(--gold);
  }
  .read dd {
    margin: 0;
    line-height: 1.4;
  }
  .read dd.full {
    grid-column: 1 / -1;
  }
  .stale {
    opacity: 0.6;
  }
  .foot {
    margin-top: var(--s2);
  }
</style>
