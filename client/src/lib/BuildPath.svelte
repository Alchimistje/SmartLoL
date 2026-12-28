<script lang="ts">
  // Coachless-style branching build: each step is a "pick one" set, best first.
  // In game the current step is the focal point; done steps fade, later ones wait.
  import type { BuildOption, BuildPath, BuildStep } from "./types";
  import { goFor, itemIconUrl, pickedBranch } from "./backend.svelte";
  import GameIcon from "./GameIcon.svelte";
  import VsBadge from "./VsBadge.svelte";

  // `gold`: what I have now (in game), to point at the best first back I can afford.
  let { path, gold: purse = 0 }: { path: BuildPath; gold?: number } = $props();

  // The 1st item I clicked decides what follows; without a click it is the one my parts go into, else the best.
  const going = $derived(path.steps.find((s) => s.kind === "item1")?.target);
  const branch = $derived(pickedBranch(path) ?? path.branches.find((b) => b.itemId === going) ?? path.branches[0]);
  const steps = $derived(branch?.steps ?? path.steps);
  const late = $derived(branch?.late ?? path.late);
  const early = $derived(branch ? branch.early : path.early);
  const canPick = $derived(path.branches.length > 1);
  function isTop(s: BuildStep, o: BuildOption, i: number): boolean {
    if (s.status === "done") return false;
    if (s.kind === "back") {
      if (!path.live) return false;
      const can = s.options.filter((x) => x.gold <= purse);
      const withPart = can.filter((x) => x.itemId === s.target || x.extraIds.includes(s.target));
      const from = withPart.length ? withPart : can;
      return from.includes(o) && !from.some((x) => x.gold > o.gold);
    }
    return s.kind === "item1" && branch ? o.itemId === branch.itemId : s.target ? o.itemId === s.target : i === 0;
  }

  const LABEL: Record<string, string> = { start: "Start", back: "1st back", item1: "1st", boots: "Boots", item2: "2nd", item3: "3rd" };
  const maxGames = $derived(Math.max(1, ...steps.flatMap((s) => s.options.map((o) => o.games)), ...late.map((o) => o.games)));
  const vs = $derived(steps.flatMap((s) => s.options).find((o) => o.vs)?.vs);
  const bars = (g: number) => Math.max(1, Math.ceil((4 * Math.log10(1 + g)) / Math.log10(1 + maxGames)));
  const wpa = (v: number) => `${v >= 0 ? "+" : ""}${v.toFixed(2)}`;
  const pct = (v: number) => `${Math.round(100 * v)}%`;
  const gold = (g: number) => (g >= 1000 ? `${(g / 1000).toFixed(g % 1000 ? 1 : 0)}k` : `${Math.round(g)}`);
  /** The gain is smaller than its own margin of error: shown grey. */
  const unsure = (o: BuildOption) => Math.abs(o.wpa) < o.wpaSe;
  const split = (o: BuildOption) =>
    [["behind", o.behind], ["even", o.even], ["ahead", o.ahead]]
      .filter((x): x is [string, number] => x[1] != null)
      .map(([k, v]) => `${k} ${wpa(v)}`)
      .join(" · ");
  const tip = (o: BuildOption) =>
    `${o.itemName}\n${wpa(o.wpa)} WPA ±${o.wpaSe.toFixed(1)} · ${o.games.toLocaleString()} games · ${Math.round(o.gold)}g${o.vsComp ? `\nscored vs ${path.vsComp}` : ""}${o.winMore ? `\nmostly bought when already ahead (${Math.round(100 * (o.avgP ?? 0))}% win chance before buying)` : ""}${split(o) ? `\nbought while ${split(o)}` : ""}${o.games > 0 && unsure(o) ? "\ntoo close to call: within the margin of error" : ""}${o.evolves?.length ? `\nevolves ${o.evolves.join(" and ")}` : ""}${o.owned ? "\nbought" : ""}`;
</script>

{#snippet face(o: BuildOption, size: number)}
    <div class="ic">
      <GameIcon src={itemIconUrl(o.itemId)} {size} title={o.itemName} />
      {#each o.extraIds as x, i (i)}<GameIcon src={itemIconUrl(x)} size={Math.round(size * 0.5)} title={o.itemName} />{/each}
      {#if o.owned}<span class="check" aria-label="bought">✓</span>{/if}
      {#if o.vsComp}<span class="vs" aria-label="scored vs this comp">◆</span>{/if}
      {#if o.evolves?.length}<span class="evo" aria-label="evolves {o.evolves.join(' and ')}">{o.evolves.join("")}</span>{/if}
      {#if o.winMore}<span class="more" aria-label="mostly bought when ahead">▲</span>{/if}
      {#if o.vs}<VsBadge vs={o.vs} />{/if}
    </div>
    <span class="g"><span class="coin"></span>{gold(o.gold)}</span>
    {#if o.games > 0}
      <span class="w" class:neg={o.wpa < 0} class:unsure={unsure(o)}>{wpa(o.wpa)}</span>
      <span class="bar" aria-label="{o.games} games">{#each [1, 2, 3, 4] as k (k)}<i class:on={k <= bars(o.games)}></i>{/each}</span>
    {/if}
{/snippet}
{#snippet tile(o: BuildOption, best: boolean, size: number, pick = false)}
  {#if pick}
    <button class="opt" class:best class:owned={o.owned} role="radio" aria-checked={best} title={tip(o)} onclick={() => goFor(path.championId, o.itemId)}>{@render face(o, size)}</button>
  {:else}
    <div class="opt" class:best class:owned={o.owned} title={tip(o)}>{@render face(o, size)}</div>
  {/if}
{/snippet}

<div class="wrap" class:planned={!path.live}>
{#if path.evolve?.length}
  <ul class="evolve" aria-label="Evolves" title="From items and levels; runes don't count. Stats that an item builds up over time are not included.">
    {#each path.evolve as e (e.ability)}
      {@const full = e.have >= e.need}
      <li class:full>
        <b>{e.ability}</b>
        <span class="track"><i style:width="{Math.min(100, (100 * e.have) / e.need)}%"></i></span>
        <span class="amount">{full ? "evolved" : `${Math.floor(e.have)}/${e.need}${e.stat === "AS" ? "% attack speed" : ` ${e.stat}`}`}</span>
      </li>
    {/each}
  </ul>
{/if}
{#if early}
  <p class="early" title={early.share == null ? `${early.itemName} charges up over the game: buy it on your first back, not when you start ${early.forName}.` : `${pct(early.share)} of players with ${early.forName} here buy ${early.itemName} before finishing the item before it.`}>
    <span>Buy early</span>
    <GameIcon src={itemIconUrl(early.itemId)} size={24} title={early.itemName} />
    <span class="g"><span class="coin"></span>{gold(early.gold)}</span>
    <span class="for">for</span>
    <GameIcon src={itemIconUrl(early.forItem)} size={24} title={early.forName} />
    <span class="for">{early.forName}</span>
  </p>
{/if}
{#if path.vsParts?.length}
  <p class="early" aria-label="Early parts against {path.vsParts[0].vs.championName}">
    <span>Against</span>
    <VsBadge vs={path.vsParts[0].vs} size={20} corner={false} />
    {#each path.vsParts as p (p.itemId)}
      <span class="vp" title={`${p.itemName}: ${pct(p.vs.share)} buy it in the first 10 minutes against ${p.vs.championName}, ${pct(p.vs.usualShare)} against others (${p.vs.games.toLocaleString()} games)\nWhat players choose here, not a higher win rate`}>
        <GameIcon src={itemIconUrl(p.itemId)} size={24} title={p.itemName} />
        <span class="g"><span class="coin"></span>{gold(p.gold)}</span>
        <span class="for">{pct(p.vs.share)} buy it, usually {pct(p.vs.usualShare)}</span>
      </span>
    {/each}
  </p>
{/if}
<div class="path">
  {#each steps as s, si (s.kind)}
    {@const pick = canPick && s.kind === "item1"}
    {#if si > 0}<span class="arrow" aria-hidden="true">›</span>{/if}
    <section class="step {path.live ? s.status : 'plan'}" class:start={s.kind === "start" || s.kind === "back"}>
      <header>
        {#if s.status === "done"}<span class="done">✓</span>{/if}
        <span class="lbl">{LABEL[s.kind]}</span>
      </header>
      <div class="tiles" role={pick ? "radiogroup" : undefined} aria-label={pick ? "1st item: click one to see its build" : undefined}>
        {#each s.options as o, i (i)}
          {@render tile(o, isTop(s, o, i), path.live && s.status === "current" ? 44 : 34, pick)}
        {/each}
      </div>
      {#if s.status === "current" && path.live && s.components.length}
        <div class="parts" title="Components of the marked item">
          {#each s.components as c, i (i)}
            <span class="part" class:have={c.owned}>
              <GameIcon src={itemIconUrl(c.itemId)} size={22} title={`${Math.round(c.gold)}g${c.owned ? " · have" : ""}${c.evolves?.length ? ` · evolves ${c.evolves.join(" and ")}` : ""}`} />
              {#if c.owned}<span class="check sm">✓</span>{/if}
              {#if c.evolves?.length}<span class="evo">{c.evolves.join("")}</span>{/if}
            </span>
          {/each}
          <span class="left" title="Gold still needed for the marked item"><span class="coin"></span>{Math.round(s.goldLeft)}</span>
        </div>
      {/if}
    </section>
  {/each}
</div>

{#if late.length}
  <section class="late">
    <header><span class="lbl">Late</span></header>
    <div class="tiles">
      {#each late as o, i (i)}{@render tile(o, false, 30)}{/each}
    </div>
  </section>
{/if}
{#if canPick}<p class="n hint">Click a 1st item to see its own {path.live ? "" : "runes, "}first back and later items.</p>{/if}
{#if vs}<div class="n vs-key"><VsBadge {vs} size={14} corner={false} /> picked more vs {vs.championName}</div>{/if}
</div>

<style>
  .vs-key {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: var(--s2);
  }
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
  .opt {
    display: grid;
    justify-items: center;
    gap: 1px;
    font-family: var(--font-num);
    font-size: 11px;
    line-height: 1.2;
    padding: 2px;
    border-radius: 6px;
  }
  button.opt {
    background: none;
    border: 0;
    color: inherit;
    font-weight: 400;
    text-align: left;
    outline: 1px solid var(--line);
  }
  button.opt:hover:not(.best) {
    outline-color: var(--muted);
  }
  button.opt:focus-visible {
    outline: 2px solid var(--gold);
  }
  .hint {
    margin: var(--s2) 0 0;
  }
  .opt.best,
  button.opt.best {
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
  .more {
    position: absolute;
    bottom: -3px;
    right: -3px;
    padding: 0 2px;
    border-radius: 3px;
    background: var(--panel);
    color: var(--text);
    font-size: 9px;
    line-height: 11px;
  }
  .vp {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .early {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin: 0 0 var(--s2);
    font-size: var(--fs-sm);
  }
  .early .g {
    font-family: var(--font-num);
  }
  .for {
    color: var(--muted);
  }
  .evolve {
    list-style: none;
    margin: 0 0 var(--s2);
    padding: 0;
    display: flex;
    gap: var(--s4);
    font-size: var(--fs-xs);
  }
  .evolve li {
    flex: 1;
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: center;
    column-gap: 6px;
  }
  .track {
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
  }
  .track i {
    display: block;
    height: 100%;
    background: var(--text);
  }
  .amount {
    grid-column: 2;
    color: var(--muted);
    font-family: var(--font-num);
  }
  .full b,
  .full .amount {
    color: var(--good);
  }
  .full .track i {
    background: var(--good);
  }
  .evo {
    position: absolute;
    bottom: -3px;
    left: -3px;
    padding: 0 3px;
    border-radius: 3px;
    background: var(--good);
    color: var(--bg);
    font: 700 10px/12px var(--font-num);
    z-index: 1;
  }
  .part .evo {
    left: 0;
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
  .w.unsure {
    color: var(--muted);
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
    margin-right: 3px;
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
  @container (max-width: 300px) {
    .planned .coin {
      display: none;
    }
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
      grid-template-columns: 42px 1fr;
      align-items: center;
      column-gap: var(--s1);
    }
    .step header,
    .late header {
      margin: 0;
      text-align: center;
      flex-direction: column;
    }
    .parts {
      grid-column: 1 / -1;
    }
    /* Before the game every step is equal: plain rows, with the numbers beside the icon. */
    .step.plan {
      background: none;
      border: 0;
      border-radius: 0;
      padding: 0;
    }
    .planned .path {
      gap: var(--s1);
    }
    .planned .late {
      background: none;
      border: 0;
      padding: 0;
      margin-top: var(--s1);
    }
    .planned .tiles {
      display: grid;
      grid-template-columns: repeat(3, minmax(0, 1fr));
      gap: var(--s1);
    }
    /* Starters carry a potion beside the item, so they need more width each. */
    .planned .start .tiles {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
    .planned .opt {
      grid-template-columns: auto 1fr;
      justify-items: start;
      align-content: center;
      column-gap: 6px;
      padding: 3px;
    }
    .planned .ic {
      grid-row: 1 / span 3;
    }
  }
</style>
