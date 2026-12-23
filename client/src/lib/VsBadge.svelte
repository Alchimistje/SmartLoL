<script lang="ts">
  // The lane opponent's portrait on an option players pick clearly more against them.
  // Shows what players do in this matchup, not a better win rate. Sits in a positioned parent.
  import type { VsMark } from "./types";
  import ChampIcon from "./ChampIcon.svelte";

  let { vs, size = 17, corner = true }: { vs: VsMark; size?: number; corner?: boolean } = $props();
  const p = (v: number) => `${Math.round(100 * v)}%`;
  const tip = $derived(
    `Picked more against ${vs.championName}: ${p(vs.share)}, against others ${p(vs.usualShare)} (${vs.games.toLocaleString()} games)\nWhat players choose here, not a higher win rate`,
  );
</script>

<span class="vs-badge" class:corner role="img" aria-label="Picked more against {vs.championName}" title={tip}>
  <ChampIcon id={vs.championId} {size} />
</span>

<style>
  .vs-badge {
    display: inline-flex;
    border-radius: 50%;
    /* Red ring = enemy, as in the team strip; keeps dark portraits visible. */
    box-shadow: 0 0 0 1.5px var(--enemy), 0 0 0 3px var(--panel);
  }
  .vs-badge.corner {
    position: absolute;
    right: -5px;
    bottom: 1px;
  }
  .vs-badge :global(.champ-icon) {
    border-radius: 50%;
    box-shadow: none;
  }
</style>
