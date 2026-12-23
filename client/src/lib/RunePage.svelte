<script lang="ts">
  // A rune page drawn the way the client lays it out: the primary tree (keystone row, then
  // three rows), the secondary tree's three rows, and the three stat-shard rows. Chosen runes
  // are lit, the rest of each row is dimmed, so the positions are easy to remember.
  import { runeIconUrl, store } from "./backend.svelte";
  let { option, label = "", size = 22 }: { option: string; label?: string; size?: number } = $props();

  // Stat shard rows (offense, flex, defense) as the client shows them.
  const SHARD_ROWS = [
    [5008, 5005, 5007],
    [5008, 5010, 5001],
    [5011, 5013, 5001],
  ];

  const page = $derived.by(() => {
    const [prim = "", sub = "", shards = ""] = option.split("|");
    const split = (x: string): [number, number[]] => {
      const [style, ids = ""] = x.includes(":") ? x.split(":") : ["0", x];
      return [Number(style), ids.split(",").map(Number).filter(Boolean)];
    };
    const [pStyle, pIds] = split(prim);
    const [sStyle, sIds] = split(sub);
    const shardIds = shards.split(",").map(Number).filter(Boolean);
    const trees = store.icons.runeTrees ?? [];
    const tree = (id: number) => trees.find((t) => t.id === id);
    return { pStyle, pIds, sStyle, sIds, shardIds, primary: tree(pStyle), secondary: tree(sStyle) };
  });
</script>

{#snippet rune(id: number, on: boolean, px: number)}
  {@const src = runeIconUrl(id)}
  <span class="r" class:on style="width:{px}px;height:{px}px">
    {#if src}<img {src} alt="" width={px} height={px} />{/if}
  </span>
{/snippet}

{#if page.primary}
  <div class="page" title={label} role="img" aria-label={label}>
    <div class="tree">
      <div class="head">{@render rune(page.pStyle, true, 16)}</div>
      {#each page.primary.slots as row, i (i)}
        <div class="line" class:key={i === 0}>
          {#each row as id (id)}{@render rune(id, page.pIds.includes(id), i === 0 ? size + 8 : size)}{/each}
        </div>
      {/each}
    </div>
    <div class="tree">
      {#if page.secondary}
        <div class="head">{@render rune(page.sStyle, true, 16)}</div>
        {#each page.secondary.slots.slice(1) as row, i (i)}
          <div class="line">
            {#each row as id (id)}{@render rune(id, page.sIds.includes(id), size - 2)}{/each}
          </div>
        {/each}
      {/if}
      <div class="shards">
        {#each SHARD_ROWS as row, i (i)}
          <div class="line">
            {#each row as id, j (j)}{@render rune(id, page.shardIds[i] === id, 14)}{/each}
          </div>
        {/each}
      </div>
    </div>
  </div>
{:else}
  <div class="flat" title={label}>
    {#each [...page.pIds, ...page.sIds, ...page.shardIds] as id, i (i)}{@render rune(id, true, size)}{/each}
  </div>
{/if}

<style>
  .page {
    display: flex;
    gap: var(--s4);
    align-items: flex-start;
  }
  .tree {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
  }
  .head {
    margin-bottom: 2px;
  }
  .line {
    display: flex;
    gap: 4px;
    justify-content: center;
  }
  .line.key {
    padding-bottom: 3px;
    margin-bottom: 1px;
    border-bottom: 1px solid var(--line);
  }
  .shards {
    display: flex;
    flex-direction: column;
    gap: 3px;
    margin-top: 4px;
    padding-top: 4px;
    border-top: 1px solid var(--line);
  }
  .flat {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .r {
    display: inline-flex;
    flex: none;
    border-radius: 50%;
    overflow: hidden;
    background: var(--panel-2);
    opacity: 0.28;
    filter: grayscale(1);
  }
  .r.on {
    opacity: 1;
    filter: none;
    box-shadow: 0 0 0 1.5px var(--gold);
  }
  .r img {
    display: block;
  }
</style>
