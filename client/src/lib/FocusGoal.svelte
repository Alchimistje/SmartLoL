<script lang="ts">
  // One thing to work on, carried over several games and counted in wins and losses alike.
  import type { FormReport } from "./types";
  import { goal, setGoal } from "./goal.svelte";

  /** My report over all games. */
  let { rep }: { rep: FormReport | null } = $props();

  const SPAN = 8;
  const m = $derived(rep?.metrics.find((x) => x.key === goal.key));
  const since = $derived(m ? m.trend.filter((_, i) => (m.trendTs?.[i] ?? 0) >= goal.since) : []);
  const last = $derived(since.slice(-SPAN));
  const hits = $derived(last.filter((z) => z >= 0).length);
</script>

{#if goal.key && m}
  <div class="goal">
    <div class="top">
      <b>{m.label}</b>
      <button class="quiet" onclick={() => setGoal("")}>Drop</button>
    </div>
    {#if last.length}
      <div class="score">
        <span class="dots" aria-hidden="true">
          {#each Array.from({ length: SPAN }, (_, i) => last[i]) as z, i (i)}<i class:hit={z != null && z >= 0} class:miss={z != null && z < 0}></i>{/each}
        </span>
        <span class="num">{hits} of {last.length}</span>
        <span class="n">games on target</span>
      </div>
      {#if last.length >= SPAN}
        <p class="n">{hits >= 6 ? "This one sticks. Pick the next." : "Keep going: same focus for the next games."}</p>
      {/if}
    {:else}
      <p class="n">Counts from your next game, win or lose.</p>
    {/if}
  </div>
{/if}

<style>
  .goal {
    padding: var(--s3);
    margin-bottom: var(--s3);
    background: var(--panel-2);
    border-radius: 8px;
  }
  .top,
  .score {
    display: flex;
    align-items: center;
    gap: var(--s2);
  }
  .top {
    justify-content: space-between;
  }
  .score {
    margin-top: var(--s2);
  }
  .score .num {
    font-weight: 700;
  }
  .dots {
    display: flex;
    gap: 4px;
  }
  .dots i {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 1px solid var(--line);
  }
  .dots .hit {
    background: var(--good);
    border-color: var(--good);
  }
  .dots .miss {
    border-color: var(--enemy);
  }
  p {
    margin: var(--s2) 0 0;
  }
  .quiet {
    border: 0;
    background: transparent;
    color: var(--muted);
    padding: 0;
    font-weight: 400;
  }
  .quiet:hover {
    color: var(--text);
  }
</style>
