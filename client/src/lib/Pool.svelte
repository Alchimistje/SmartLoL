<script lang="ts">
  import type { OwnerPool } from "./types";
  import Panel from "./Panel.svelte";
  import ChampIcon from "./ChampIcon.svelte";

  let { pool }: { pool: OwnerPool[] } = $props();
  let owner = $state("me");
  const current = $derived(pool.find((p) => p.owner === owner) ?? pool[0]);
  const role = (r: string) => r.toLowerCase().replace("utility", "support").replace("middle", "mid").replace("bottom", "bot");
  const pts = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;
</script>

<Panel title="Champion pool">
  {#if pool.length === 0}
    <div class="muted">No pool yet (needs profile v2 from the plant).</div>
  {:else}
    {#if pool.length > 1}
      <div class="tabs">
        {#each pool as p (p.owner)}
          <button class:active={current?.owner === p.owner} onclick={() => (owner = p.owner)}>{p.owner === "me" ? "You" : "Duo"}</button>
        {/each}
      </div>
    {/if}
    {#each current?.roles ?? [] as r (r.role)}
      <h3>{role(r.role)}</h3>
      {#if r.picks.length}
        <ol>
          {#each r.picks as c (c.rank)}
            <li>
              <ChampIcon id={c.championId} />{c.championName}
              <b class="num" class:neg={c.gainWp < 0} title="win-probability points added to the pool">{pts(c.gainWp)}</b>
              {#if c.covers.length}<span class="n">covers {c.covers.join(", ")}</span>{/if}
            </li>
          {/each}
        </ol>
      {/if}
      {#each r.learn as c (c.rank)}
        <div class="learn">
          <span class="tag">Worth learning</span>
          <ChampIcon id={c.championId} />{c.championName}
          <b class="num" class:neg={c.gainWp < 0} title="win-probability points it would add to the pool">{pts(c.gainWp)}</b>
          {#if c.covers.length}<span class="n">covers {c.covers.join(", ")}</span>{/if}
        </div>
      {/each}
    {/each}
    <div class="n">gain = win-probability points each champion adds to the pool's matchup coverage</div>
  {/if}
</Panel>

<style>
  .tabs {
    display: flex;
    gap: 4px;
    margin-bottom: 4px;
  }
  .tabs button {
    padding: 1px 8px;
    font-size: 11px;
  }
  .tabs button.active {
    border-color: var(--gold);
    color: var(--gold);
  }
  h3 {
    margin: 6px 0 2px;
    font-size: 11px;
    text-transform: uppercase;
    color: var(--muted);
    font-weight: 600;
  }
  ol {
    margin: 0;
    padding-left: 18px;
  }
  .learn {
    margin: 2px 0 0 4px;
  }
  .tag {
    font-size: 10px;
    text-transform: uppercase;
    color: var(--duo);
    margin-right: 4px;
  }
  b.num {
    color: var(--good);
    font-weight: 600;
  }
  b.num.neg {
    color: var(--enemy);
  }
</style>
