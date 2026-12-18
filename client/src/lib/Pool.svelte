<script lang="ts">
  import Info from "./Info.svelte";
  import RoleIcon from "./RoleIcon.svelte";
  import type { OwnerPool, PoolPick } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";

  let { pool }: { pool: OwnerPool[] } = $props();
  let owner = $state("me");
  const current = $derived(pool.find((p) => p.owner === owner) ?? pool[0]);
  const role = (r: string) => r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");
  const pts = (x: number) => `${x > 0 ? "+" : x < 0 ? "−" : ""}${Math.abs(x).toFixed(1)}`;
  const tip = (c: PoolPick, learn: boolean) =>
    [
      `${c.championName}${learn ? " (worth learning)" : ""}`,
      `${pts(c.gainWp)} win-probability points to the pool`,
      c.covers.length ? `covers ${c.covers.join(", ")}` : "",
    ].filter(Boolean).join("\n");
</script>

<!-- One row per role: played champions in pick order, then the one worth learning (dashed). -->
{#snippet tile(c: PoolPick, learn: boolean)}
  <li class="tile" class:learn title={tip(c, learn)}>
    <ChampIcon id={c.championId} size={40} />
    <span class="val" class:neg={c.gainWp < 0}>{pts(c.gainWp)}</span>
  </li>
{/snippet}

{#snippet tabs()}
  {#if pool.length > 1}
    <div class="seg">
      {#each pool as p (p.owner)}
        <button class:active={current?.owner === p.owner} onclick={() => (owner = p.owner)}>{p.owner === "me" ? "You" : "Duo"}</button>
      {/each}
    </div>
  {/if}
{/snippet}

<Panel title="Champion pool" aside={tabs}>
  {#if pool.length === 0}
    <div class="muted">No pool yet (needs profile v2 from the plant).</div>
  {:else}
    <div class="grid">
      {#each current?.roles ?? [] as r (r.role)}
        <span class="role" title={role(r.role)}><RoleIcon role={r.role} size={18} /></span>
        <ul>
          {#each r.picks as c (c.rank)}{@render tile(c, false)}{/each}
          {#each r.learn as c (c.rank)}{@render tile(c, true)}{/each}
        </ul>
      {/each}
    </div>
    <Info text="Number = win-probability points each champion adds to the pool's matchup coverage. Dashed = worth learning. Hover for what it covers." />
  {/if}
</Panel>

<style>
  .grid {
    display: grid;
    grid-template-columns: 28px minmax(0, 1fr);
    gap: var(--s2) var(--s2);
    align-items: center;
    margin-bottom: var(--s2);
  }
  .role {
    color: var(--muted);
    display: flex;
    justify-content: center;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: var(--s2);
  }
  .tile {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    width: 46px;
    padding: 3px 0 1px;
    border-radius: 7px;
    border: 1px solid transparent;
  }
  .tile .val {
    font-size: var(--fs-xs);
  }
  .tile.learn {
    border: 1px dashed color-mix(in srgb, var(--gold) 70%, transparent);
  }
  .seg {
    display: flex;
    background: var(--panel-2);
    border-radius: 6px;
    padding: 2px;
  }
  .seg button {
    border: none;
    background: transparent;
    padding: 2px var(--s3);
    font-size: var(--fs-xs);
    color: var(--muted);
  }
  .seg button.active {
    background: var(--gold);
    color: #17120a;
  }
</style>
