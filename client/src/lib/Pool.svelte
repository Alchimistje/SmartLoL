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
  const pts = (x: number) => `${x >= 0 ? "+" : ""}${x.toFixed(1)}`;
</script>

{#snippet pick(c: PoolPick, learn: boolean)}
  <li class="row" class:learn>
    <ChampIcon id={c.championId} />
    <div>
      <div class="name">{c.championName}{#if learn}<span class="chip duo">worth learning</span>{/if}</div>
      {#if c.covers.length}
        <div class="covers">
          <span class="n">covers</span>
          {#each c.covers as e (e)}<ChampIcon name={e} size={22} title={e} />{/each}
        </div>
      {/if}
    </div>
    <div class="end">
      <span class="val" class:neg={c.gainWp < 0} title="win-probability points added to the pool">{pts(c.gainWp)}</span>
      <span class="n">gain</span>
    </div>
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
    {#each current?.roles ?? [] as r (r.role)}
      <h3><RoleIcon role={r.role} size={18} /> {role(r.role)}</h3>
      <ul class="rows">
        {#each r.picks as c (c.rank)}{@render pick(c, false)}{/each}
        {#each r.learn as c (c.rank)}{@render pick(c, true)}{/each}
      </ul>
    {/each}
    <Info text="gain = win-probability points each champion adds to the pool's matchup coverage" />
  {/if}
</Panel>

<style>
  h3:first-of-type {
    margin-top: 0;
  }
  .covers {
    display: flex;
    align-items: center;
    gap: var(--s1);
    margin-top: 2px;
  }
  .covers .n {
    margin-right: 2px;
  }
  .learn {
    opacity: 0.9;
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
