<script lang="ts">
  // Coachless-style branching build: each step is a "pick one" set, best first.
  // In game the current step is the focal point; done steps fade, later ones wait.
  import type { BuildOption, BuildPath } from "./types";
  import { itemIconUrl } from "./backend.svelte";
  import GameIcon from "./GameIcon.svelte";

  let { path }: { path: BuildPath } = $props();

  const LABEL: Record<string, string> = { start: "Start", item1: "1st", boots: "Boots", item2: "2nd", item3: "3rd" };
  const maxGames = $derived(Math.max(1, ...path.steps.flatMap((s) => s.options.map((o) => o.games)), ...path.late.map((o) => o.games)));
  const bars = (g: number) => Math.max(1, Math.ceil((4 * Math.log10(1 + g)) / Math.log10(1 + maxGames)));
  const wpa = (v: number) => `${v >= 0 ? "+" : ""}${v.toFixed(2)}`;
  const gold = (g: number) => (g >= 1000 ? `${(g / 1000).toFixed(g % 1000 ? 1 : 0)}k` : `${Math.round(g)}`);
  const tip = (o: BuildOption) =>
    `${o.itemName}\n${wpa(o.wpa)} WPA ±${o.wpaSe.toFixed(1)} · ${o.games.toLocaleString()} games · ${Math.round(o.gold)}g${o.vsComp ? `\nscored vs ${path.vsComp}` : ""}${o.owned ? "\nbought" : ""}`;
</script>

{#snippet tile(o: BuildOption, best: boolean, size: number)}
  <div class="tile" class:best class:owned={o.owned} title={tip(o)}>
    <div class="ic">
      <GameIcon src={itemIconUrl(o.itemId)} {size} title={o.itemName} />
      {#each o.extraIds as x, i (i)}<GameIcon src={itemIconUrl(x)} size={Math.round(size * 0.5)} title={o.itemName} />{/each}
      {#if o.owned}<span class="check" aria-label="bought">✓</span>{/if}
      {#if o.vsComp}<span class="vs" aria-label="scored vs this comp">◆</span>{/if}
    </div>
    <span class="g"><span class="coin"></span>{gold(o.gold)}</span>
    {#if o.games > 0}
      <span class="w" class:neg={o.wpa < 0}>{wpa(o.wpa)}</span>
      <span class="bar" aria-label="{o.games} games">{#each [1, 2, 3, 4] as k (k)}<i class:on={k <= bars(o.games)}></i>{/each}</span>
    {/if}
  </div>
{/snippet}

<div class="wrap"><div class="path">
  {#each path.steps as s, si (s.kind)}
    {#if si > 0}<span class="arrow" aria-hidden="true">›</span>{/if}
    <section class="step {s.status}">
      <header>
        {#if s.status === "done"}<span class="done">✓</span>{/if}
        <span class="lbl">{LABEL[s.kind]}</span>
      </header>
      <div class="tiles">
        {#each s.options as o, i (o.itemId)}
          {@render tile(o, i === 0 && s.status !== "done", s.status === "current" ? 44 : 34)}
        {/each}
      </div>
      {#if s.status === "current" && path.live && s.components.length}
        <div class="parts" title="Components of the top pick">
          {#each s.components as c, i (i)}
            <span class="part" class:have={c.owned}>
              <GameIcon src={itemIconUrl(c.itemId)} size={22} title={`${Math.round(c.gold)}g${c.owned ? " · have" : ""}`} />
              {#if c.owned}<span class="check sm">✓</span>{/if}
            </span>
          {/each}
          <span class="left" title="Gold still needed for the top pick"><span class="coin"></span>{Math.round(s.goldLeft)}</span>
        </div>
      {/if}
    </section>
  {/each}
</div>

{#if path.late.length}
  <section class="late">
    <header><span class="lbl">Late</span></header>
    <div class="tiles">
      {#each path.late as o (o.itemId)}{@render tile(o, false, 30)}{/each}
    </div>
  </section>
{/if}
</div>

<style>
  .wrap {
    container-type: inline-size;
  }
  .path {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--s2);
  }
  .arrow {
    color: var(--muted);
    align-self: center;
    font-size: var(--fs-lg);
  }
  .step,
  .late {
    background: var(--panel-2);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: var(--s2);
  }
  .late {
    margin-top: var(--s2);
  }
  .step.done {
    opacity: 0.45;
  }
  .step.next {
    opacity: 0.8;
  }
  .step.current {
    border-color: var(--me);
    box-shadow: 0 0 0 1px color-mix(in srgb, var(--me) 40%, transparent);
  }
  header {
    display: flex;
    gap: var(--s1);
    align-items: center;
    margin-bottom: var(--s1);
  }
  .lbl {
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .current .lbl {
    color: var(--me);
  }
  .done {
    color: var(--good);
    font-size: var(--fs-xs);
  }
  .tiles {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
  }
  .tile {
    display: grid;
    justify-items: center;
    gap: 1px;
    font-family: var(--font-num);
    font-size: 11px;
    line-height: 1.2;
    padding: 2px;
    border-radius: 6px;
  }
  .tile.best {
    background: color-mix(in srgb, var(--me) 10%, transparent);
    outline: 1px solid color-mix(in srgb, var(--me) 55%, transparent);
  }
  .ic {
    position: relative;
    display: flex;
    align-items: flex-end;
    gap: 2px;
  }
  .check {
    position: absolute;
    top: -4px;
    left: -4px;
    background: var(--good);
    color: var(--bg);
    border-radius: 50%;
    width: 14px;
    height: 14px;
    font-size: 10px;
    display: grid;
    place-items: center;
    font-weight: 700;
  }
  .check.sm {
    width: 11px;
    height: 11px;
    font-size: 8px;
  }
  .vs {
    position: absolute;
    top: -4px;
    right: -4px;
    color: var(--gold);
    font-size: 9px;
  }
  .g {
    color: var(--muted);
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .coin {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--gold);
    display: inline-block;
  }
  .w {
    color: var(--good);
    font-weight: 600;
  }
  .w.neg {
    color: var(--enemy);
  }
  .bar {
    display: flex;
    gap: 1px;
  }
  .bar i {
    width: 5px;
    height: 2px;
    background: var(--line);
  }
  .bar i.on {
    background: var(--muted);
  }
  .parts {
    display: flex;
    align-items: center;
    gap: var(--s1);
    margin-top: var(--s2);
    padding-top: var(--s2);
    border-top: 1px solid var(--line);
  }
  .part {
    position: relative;
  }
  .part:not(.have) {
    opacity: 0.85;
  }
  .left {
    margin-left: auto;
    font-family: var(--font-num);
    font-size: var(--fs-sm);
    color: var(--gold);
    display: flex;
    align-items: center;
    gap: 3px;
  }
  /* Narrow column (draft sidebar): one row per step, label left. */
  @container (max-width: 560px) {
    .path {
      flex-direction: column;
      align-items: stretch;
    }
    .arrow {
      display: none;
    }
    .step,
    .late {
      display: grid;
      grid-template-columns: 44px 1fr;
      align-items: center;
      column-gap: var(--s2);
    }
    .step header,
    .late header {
      margin: 0;
      flex-direction: column;
    }
    .parts {
      grid-column: 1 / -1;
    }
  }
</style>
