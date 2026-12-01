<script lang="ts">
  import type { LiveAdvice, LiveGameView, LivePlayerView } from "./types";
  import Panel from "./Panel.svelte";
  import { store } from "./backend.svelte";

  let { game, advice }: { game: LiveGameView; advice: LiveAdvice | null } = $props();
  const isMock = $derived(store.snap.bundle?.isMock ?? true);

  const clock = (t: number) => {
    const m = Math.floor(t / 60);
    const s = Math.floor(t % 60);
    return `${m}:${String(s).padStart(2, "0")}`;
  };
  const pct = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}%`;
</script>

{#snippet team(players: LivePlayerView[], label: string)}
  <h2>{label}</h2>
  <table>
    <tbody>
      {#each players as p, i (i)}
        <tr class:me={p.isMe} class:duo={p.isDuo}>
          <td class="champ">{p.championName}{#if p.isMe}<span class="who">you</span>{:else if p.isDuo}<span class="who">duo</span>{/if}</td>
          <td class="num">{p.level}</td>
          <td class="num kda">{p.kills}/{p.deaths}/{p.assists}</td>
          <td class="num">{p.cs}</td>
          <td class="items" title={p.items.map((i) => i.displayName).join(", ")}>{p.items.length}</td>
        </tr>
      {/each}
    </tbody>
  </table>
{/snippet}

<div class="bar">
  <span>{game.gameMode} · {clock(game.gameTime)}</span>
  <span class="num">{Math.floor(game.myGold)} g</span>
</div>

<Panel title="Next items" placeholder={isMock} highlight={game.iAmDead}>
  {#if game.iAmDead}<div class="dead">You're dead: good time to plan the next buy.</div>{/if}
  {#if advice?.nextItems.length}
    <ol>
      {#each advice.nextItems as it, i (i)}
        <li>{it.itemName} <b class="num">{pct(it.wpa)}</b> <span class="n">n={it.sampleSize} · {it.reason}</span></li>
      {/each}
    </ol>
  {:else}
    <div class="muted">No suggestion yet.</div>
  {/if}
</Panel>

<Panel title="Focus">
  {#if advice?.focus.length}
    {#each advice.focus as f, i (i)}<p>{f}</p>{/each}
  {:else}
    <div class="muted">All good. Keep breathing.</div>
  {/if}
</Panel>

<Panel title="Scoreboard">
  {@render team(game.allies, "Allies")}
  {@render team(game.enemies, "Enemies")}
  <div class="n">level · K/D/A · CS · items</div>
</Panel>

<style>
  .bar {
    display: flex;
    justify-content: space-between;
    margin-bottom: 8px;
    color: var(--gold);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    margin-bottom: 6px;
  }
  td {
    padding: 2px 3px;
    white-space: nowrap;
  }
  td.num,
  td.items {
    text-align: right;
    width: 1%;
    color: var(--muted);
  }
  td.kda {
    color: var(--text);
  }
  tr.me {
    background: color-mix(in srgb, var(--me) 14%, transparent);
  }
  tr.duo {
    background: color-mix(in srgb, var(--duo) 14%, transparent);
  }
  .who {
    margin-left: 6px;
    font-size: 10px;
    text-transform: uppercase;
  }
  tr.me .who {
    color: var(--me);
  }
  tr.duo .who {
    color: var(--duo);
  }
  ol {
    margin: 0;
    padding-left: 18px;
  }
  b.num {
    color: var(--good);
    font-weight: 600;
  }
  .dead {
    color: var(--gold);
    margin-bottom: 4px;
  }
  p {
    margin: 0 0 4px;
  }
</style>
