<script lang="ts">
  import type { ChampSelectView, DraftAdvice, SlotView } from "./types";
  import { champName } from "./backend.svelte";
  import Panel from "./Panel.svelte";

  let { cs, draft }: { cs: ChampSelectView; draft: DraftAdvice | null } = $props();

  const ROLE: Record<string, string> = {
    top: "Top", jungle: "Jgl", middle: "Mid", bottom: "Bot", utility: "Sup",
  };
  const role = (r: string) => ROLE[r] ?? (r || "");
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}%`;

  const action = $derived(
    cs.currentAction
      ? cs.currentAction.isMine
        ? `Your turn to ${cs.currentAction.kind}`
        : `${cs.currentAction.isAlly ? "Ally" : "Enemy"} ${cs.currentAction.kind}`
      : cs.phase,
  );
</script>

{#snippet slotRow(p: SlotView, ally: boolean)}
  <li class:me={p.isMe} class:duo={p.isDuo} class:enemy={!ally}>
    <span class="role">{ally ? role(p.role) : ""}</span>
    {#if p.championId}
      <span class="champ">{champName(p.championId)}</span>
    {:else if p.hoverChampionId}
      <span class="champ hover">{champName(p.hoverChampionId)}</span>
    {:else}
      <span class="champ muted">…</span>
    {/if}
    {#if p.isMe}<span class="who">you</span>{:else if p.isDuo}<span class="who">duo</span>{/if}
  </li>
{/snippet}

<div class="bar">
  <span>{action}</span>
  {#if cs.myRole}<span class="n">you: {role(cs.myRole)}</span>{/if}
</div>

<div class="teams">
  <Panel title="Your team">
    <ul>
      {#each cs.myTeam as p (p.cellId)}{@render slotRow(p, true)}{/each}
    </ul>
    <div class="bans">
      <span class="n">bans</span>
      {#each cs.myBans as b (b)}<span class="ban">{champName(b)}</span>{/each}
      {#if cs.myBanHover}<span class="ban hover">{champName(cs.myBanHover)}</span>{/if}
    </div>
  </Panel>
  <Panel title="Enemy team">
    <ul>
      {#each cs.theirTeam as p (p.cellId)}{@render slotRow(p, false)}{/each}
    </ul>
    <div class="bans">
      <span class="n">bans</span>
      {#each cs.theirBans as b (b)}<span class="ban">{champName(b)}</span>{/each}
    </div>
  </Panel>
</div>

<Panel title="Pick suggestions" placeholder>
  {#if draft?.picks.length}
    <ol>
      {#each draft.picks as s (s.championId)}
        <li><span>{s.championName}</span> <b class="num">{pct(s.deltaWp)}</b> <span class="n">n={s.sampleSize}</span></li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestions.</div>
  {/if}
</Panel>

<Panel title="Ban suggestions" placeholder>
  {#if draft?.bans.length}
    <ol>
      {#each draft.bans as s (s.championId)}
        <li><span>{s.championName}</span> <b class="num">{pct(s.deltaWp)}</b> <span class="n">n={s.sampleSize}</span></li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestions.</div>
  {/if}
</Panel>

<Panel title="Loadout" placeholder>
  {#if draft?.loadout}
    {@const l = draft.loadout}
    <div><b>{champName(l.championId)}</b> <span class="n">WPA {pct(l.wpa)} · n={l.sampleSize}</span></div>
    <dl>
      <dt>Runes</dt><dd>{l.keystone} + {l.secondaryTree}</dd>
      <dt>Spells</dt><dd>{l.summoners.join(" + ")}</dd>
      <dt>Start</dt><dd>{l.startingItems.join(", ")}</dd>
      <dt>Core</dt><dd>{l.coreItems.join(" → ")}</dd>
      <dt>Skills</dt><dd>{l.skillOrder}</dd>
    </dl>
    <button disabled title="Comes with M2 loadout import (user-clicked, never automatic)">Import to client</button>
  {:else}
    <div class="muted">Hover or pick a champion.</div>
  {/if}
</Panel>

<style>
  .bar {
    display: flex;
    justify-content: space-between;
    margin-bottom: 8px;
    color: var(--gold);
  }
  .teams {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
  }
  ul,
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  ol {
    counter-reset: n;
  }
  ol li {
    counter-increment: n;
    padding: 2px 0;
  }
  ol li::before {
    content: counter(n) ".";
    color: var(--muted);
    margin-right: 4px;
  }
  ul li {
    display: flex;
    gap: 4px;
    align-items: baseline;
    padding: 2px 3px;
    border-radius: 3px;
    white-space: nowrap;
    overflow: hidden;
  }
  li.me {
    background: color-mix(in srgb, var(--me) 14%, transparent);
  }
  li.duo {
    background: color-mix(in srgb, var(--duo) 14%, transparent);
  }
  .role {
    width: 26px;
    flex: none;
    color: var(--muted);
    font-size: 11px;
  }
  .champ {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .hover {
    font-style: italic;
    opacity: 0.7;
  }
  .who {
    margin-left: auto;
    font-size: 10px;
    text-transform: uppercase;
  }
  li.me .who {
    color: var(--me);
  }
  li.duo .who {
    color: var(--duo);
  }
  .bans {
    display: flex;
    flex-wrap: wrap;
    gap: 3px;
    margin-top: 6px;
    align-items: baseline;
  }
  .ban {
    font-size: 11px;
    text-decoration: line-through;
    color: var(--muted);
  }
  b.num {
    color: var(--good);
    font-weight: 600;
  }
  dl {
    display: grid;
    grid-template-columns: 52px 1fr;
    gap: 2px 6px;
    margin: 6px 0;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
</style>
